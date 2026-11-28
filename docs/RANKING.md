# Ranking design

FINDLY ranks with a **transparent weighted sum of normalised signals**, not a single vector score. Every signal is explainable, which is what makes "Why this file was found" truthful. Implementation: `crates/findly-core/src/rank.rs` and `search.rs`.

## 1. Query understanding (deterministic)

`query::parse` turns text into a structured query without an LLM:

| Step | Example | Result |
|---|---|---|
| Normalise | `Résumé` | `resume` (NFKC, lowercase, diacritics removed; matches the FTS tokenizer) |
| Phrases | `"rotate access keys"` | exact-phrase requirement |
| Hedging | `I think it was a PDF` | constraints become **soft** boosts instead of filters |
| Location | `saved in Downloads`, `in the projects folder` | path-segment filter |
| Location hint | `I downloaded` | soft boost for a `downloads` folder |
| Dates | `last week`, `past month`, `in October`, `from 2024`, `3 days ago`, `since march` | `[from, to)` in the user's timezone; ambiguous words (`may`) need a preposition or a year |
| Date field | `created`/`downloaded` vs default | created vs modified time |
| Types | `pdf`, `excel`, `slides`, `screenshot`, … | category / extension filter; weak words (`deck`, `sheet`) only count alongside other words |
| Terms | the rest, minus stopwords | content terms |
| Expansion | `resume` → `cv`, `aws` → `amazon web services` | extra OR terms in BM25 only |
| Intents | filename-like (`IMG_2041`, `camelCase`), content, visual, topic | adjust weights |

## 2. Candidate retrieval

Each source respects the same SQL filters (type, date, location, UI filters, enabled folders):

1. **BM25 over chunks** (FTS5). Terms of 4+ characters are light-stemmed and prefix-matched (`prediction` → `predict*`). Terms found in over 50% of chunks are dropped when rarer terms exist: they carry almost no ranking information and dominate cost. Ranking happens inside FTS (top 400, widened ×8 when filters apply), then rows are joined.
2. **Trigram filename/path index.** Substrings of each term, plus every trigram of terms with 5+ characters (catches typos such as `architechture`).
3. **Vector index** (when a model is active): exact cosine over int8-quantised vectors, top 300 chunks.
4. **Metadata listing** for constraint-only queries ("excel files from october").

Spelling correction: query terms (4+ letters) missing from both the content vocabulary and filenames are mapped to the closest vocabulary word (Damerau-Levenshtein ≤ 1 for ≤ 5 letters, ≤ 2 otherwise, ties broken by document frequency). The corrected term is searched in addition to the original, and the UI says so.

## 3. Signals (all in `[0, 1]`)

| Signal | Definition | Why |
|---|---|---|
| `semantic` | max cosine(query, chunk), rescaled from `[floor, ceil]` (default 0.76–0.90 for E5) | E5-family cosines cluster high; rescaling spreads them |
| `bm25` | best-chunk BM25 ÷ best BM25 in the result set | rewards dense, rare-term matches |
| `coverage` | share of query terms found in content/OCR/filename (folder name = half credit) | rewards matching *everything* the user remembered; BM25 alone can over-reward one rare word |
| `phrase` | share of quoted phrases found verbatim | exact recall |
| `filename` | mean per-term fuzzy match (exact/substring = 1, token prefix 0.85, stem prefix 0.8, Jaro-Winkler ≥ 0.9 → 0.6–0.9) | people half-remember names |
| `location` | location constraint/hint matched, or share of terms in the folder path | "it was in my Projects folder" |
| `type`, `date` | 1 if a **soft** (hedged) constraint matches | hard constraints are filters, not scores |
| `recency` | exp(−age_days / 180) | weak tie-breaker |
| `feedback` | tanh(Σ feedback for the same normalised query) | opening a result = +1, "not what I wanted" = −1 (counts double) |

## 4. Score and confidence

```
score      = Σ wᵢ · mᵢ · sᵢ
confidence = (score − recency − feedback contributions) / Σ wᵢ·mᵢ over *available* evidence signals
```

`mᵢ` are intent multipliers: filename intent ×2 on `filename`, content intent ×1.4 on `bm25` and `coverage`. Signals that cannot fire for a query are zeroed and excluded from the denominator: `semantic` when no model is loaded, `phrase` without quotes, `type`/`date` when they are hard filters. This keeps confidence comparable across query types and avoids claiming semantic evidence that doesn't exist. Constraint-only queries get confidence 1.0, since every result satisfied the deterministic filters.

Labels: high ≥ 0.55, medium ≥ 0.28, otherwise low.

**Pruning:** results below `max(min_confidence 0.06, 0.15 × best)`, results with no reasons, and results with net negative feedback are dropped. This is what removes accidental trigram overlaps ("xylophone" vs "python").

**Relaxation:** when strict constraints plus content return nothing, the search reruns with constraints as soft boosts, and the UI shows *"Nothing matched PDF + 'last week' exactly, so these are the closest matches."*

## 5. Default weights

```
semantic 0.30  bm25 0.20  coverage 0.20  filename 0.18  phrase 0.10
type 0.06  date 0.06  location 0.04  feedback 0.08  recency 0.02
```

Rationale: semantic and lexical evidence (bm25 + coverage = 0.40) are balanced, so neither can dominate alone. Filename is strong because names are often the most specific thing remembered. Soft type/date/location are nudges. Recency only breaks ties. The weights are stored in settings (`RankingConfig`) and editable under Settings → Search → Ranking weights.

## 6. Explanations

Each reason is generated from a signal value or the matched evidence, and reasons are sorted by their contribution to the score:

- *Filename matches “aws”, “architecture”* ← `filename` ≥ 0.6 per term
- *Content mentions “s3”, “cloudfront” (page 3)* ← terms found in matched chunks, with the chunk locator
- *Text recognised in the image contains “error”* ← match in an OCR chunk
- *Very similar in meaning to your search: cosine 0.84 (slide 2)* ← semantic signal ≥ 0.15
- *Is a PDF file, as requested* / *Modified 2026-11-06, matching “past month”* / *Located in “downloads”* / *You chose this file for the same search before*

## 7. Improving ranking safely

1. Add labelled queries to `eval/queries.json`, including failures reported by users (with their permission and without file contents).
2. Run `findly eval` before and after the change and compare MRR, Hit@1, Recall@10 overall and per `kind`.
3. Run `findly bench-scale` to check latency.
4. Commit the JSON reports with the change. CI runs the evaluation on every PR and uploads the report.

**Known gaps:**
- The benchmark has too few true lexical-gap queries (see EVALUATION.md).
- Semantic floor/ceil must be calibrated with the real model.
- Learning-to-rank from feedback (e.g. logistic regression over these signals) is the natural next step once enough local feedback exists. It would stay on-device.
