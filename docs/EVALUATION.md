# Evaluation & benchmarks

Every number here was **measured** with the commands shown, on a 2-vCPU Intel Xeon @ 2.10 GHz Linux VM with SSD storage. Nothing is extrapolated. Raw reports are in `eval/results_*.json`.

## Retrieval quality

**Setup.** `eval/generate_corpus.py` builds 37 realistic files: PDF, DOCX, PPTX, XLSX, CSV, Markdown, TXT, RTF, HTML, JSON, XML, plus PNG/JPG images (3 screenshots with text, 3 photos without). It deliberately includes hard negatives: a full-time resume next to the internship resume, an Azure note next to the AWS PDF, a car-insurance document next to a car photo, and a script tag containing a word that must not be indexed. File ages come from `manifest.json`, so date queries are reproducible on any day. `eval/queries.json` has 40 labelled queries across 12 kinds, plus 2 negative queries.

```bash
python3 eval/generate_corpus.py
findly eval --report eval/results_lexical.json
```

**Results: keyword mode** (no embedding model; BM25 + coverage + filename + metadata + OCR):

| Metric | Value |
|---|---|
| MRR | **0.988** |
| Hit@1 | 0.975 (39/40) |
| Hit@5 / Recall@10 | 1.00 / 1.00 |
| Precision@5 | 0.245 (most queries have 1 relevant file, so the maximum is ~0.2–0.3) |
| Negative queries returning nothing | 2/2 |
| Query latency p50 / p95 | 0.94 ms / 1.89 ms |
| Index build (37 files incl. OCR) | 1.5 s |

| Kind | n | MRR | Hit@1 |
|---|---|---|---|
| content | 14 | 1.00 | 1.00 |
| type + content | 5 | 1.00 | 1.00 |
| visual (OCR) | 4 | 1.00 | 1.00 |
| paraphrase | 4 | 1.00 | 1.00 |
| topic | 3 | 0.83 | 0.67 |
| typo | 2 | 1.00 | 1.00 |
| location | 2 | 1.00 | 1.00 |
| type + date | 2 | 1.00 | 1.00 |
| phrase, filename, hedged, date + topic | 1 each | 1.00 | 1.00 |

The one miss is *"churn prediction"*: the internship resume ranks first because it really does contain "churn prediction model". The three ML-project files follow at ranks 2–4.

### Read these numbers with care

- **The benchmark and engine were developed together.** Failures found during development (a substring bug that matched "car" in "card", "notes" wrongly treated as a file type, missing stemming, a noise floor that let "xylophone" match "python") were fixed in the engine, and the queries were not edited afterwards. Still, expect lower scores on real user data. Grow the query set from real (consented, content-free) failure reports.
- **The corpus is small (37 files).** Ranking is easier with few distractors. The scale benchmark below measures speed, not quality, at larger sizes.
- **The "needs_semantic" queries turned out to be solvable lexically** (each still shares a word with its target). The benchmark therefore cannot yet show what semantic search adds. **Add true lexical-gap queries** (e.g. "money I spent on food" → a groceries sheet) before tuning semantic weights.

## Semantic path

The ONNX embedding pipeline was exercised end to end with a stand-in model: a 384-dimension bag-of-words encoder with the same `input_ids`/`attention_mask` → `last_hidden_state` signature as E5, and a real `tokenizers` JSON, on onnxruntime 1.29.

- All 59 chunk texts were embedded in batches and stored by content hash.
- The int8 vector index loaded, query vectors were produced, semantic signals entered the score, and explanations such as *"Similar in meaning to your search — cosine 0.45 (page 1)"* appeared.
- Keyword-level metrics were unchanged with the semantic pass on.

**Not yet measured:** quality and latency with the real `multilingual-e5-small` model, which could not be downloaded in the build environment. Before release, run:

```bash
findly --data <dir-with-installed-model> eval --model multilingual-e5-small@1 --report eval/results_semantic.json
```

then calibrate `semantic_floor`/`semantic_ceil` from the observed cosine distribution of relevant vs. irrelevant chunks.

## Scale & performance

```bash
findly bench-scale --files 20000 --queries 200 --report eval/results_scale_20k.json
```

Synthetic corpus: 20,000 text/markdown/CSV/JSON files of 80–900 words each (Zipf-like vocabulary), 90,769 chunks. Balanced intensity on this 2-core machine means **1 worker**.

| Metric | Value |
|---|---|
| Initial indexing | 322 s → **62 files/s** (1 worker) |
| Re-scan with nothing changed (20k files) | **0.62 s** |
| Query latency, distinctive terms: p50 / p95 | **12.4 ms / 22.3 ms** |
| Query latency, worst case (terms present in ~99% of files): p50 / p95 | 14.6 ms / 48.1 ms |
| Constraint-only query (e.g. "csv files from the past month"), max | 10.8 ms |
| Database size | 170 MB (~8.5 KB per file, including FTS and trigram indexes) |

Notes:
- Before optimisation, worst-case p95 was 272 ms. Three changes brought it to 48 ms: document-frequency pruning, ranking inside FTS before joining, and deferring snippet construction to the final top-N.
- Real documents (PDF, DOCX) cost more to extract than plain text, and OCR is about 0.3–1 s per image. Expect lower files/s on real data, especially with many screenshots.
- These numbers are for keyword mode. Semantic mode adds query embedding (one forward pass) plus a scan over the int8 vectors. At 100k chunks × 384 dimensions that is ~38 MB of memory. Measure with the real model.
- The scale test also caught a real concurrency bug: deferred SQLite transactions failed with `SQLITE_BUSY_SNAPSHOT` under concurrent writes, which aborted the scan after 500 files. All write transactions are now `IMMEDIATE`.

## Test suite

```bash
cargo test -p findly-core
```

Unit tests cover chunking, cleaning, identifier splitting, hashing, classification, migrations, corrupt-database recovery, path validation and traversal, every query-parser feature (dates in multiple timezones, hedging, locations, phrases, typos), ranking math, fuzzy filename scoring, FTS expression quoting (injection), snippet highlighting, RTF/HTML/XML/UTF-16 parsing, XXE resistance and quantised vector search.

Integration tests use real files on disk with the full engine. They cover end-to-end search across formats, explanations reflecting real signals, incremental modify/delete/unchanged detection, duplicates, corrupt/oversized/lock/hidden/`node_modules` files, symlinks not followed, folder removal leaving originals untouched, rejected bad folders (relative, missing, drive root, nested, oversized query), the persistent queue surviving a simulated crash, feedback re-ranking, and OCR on a real screenshot.
