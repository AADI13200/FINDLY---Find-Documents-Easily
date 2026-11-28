//! Hybrid search: candidate retrieval from several indexes, merge, rank, explain.
//!
//! ```text
//! query → parse (query.rs) → spelling correction (fts5vocab)
//!       → candidates: BM25 over chunks ∪ trigram filename index ∪ vector index ∪ metadata
//!       → per-file signals → weighted score (rank.rs) → reasons → results
//! ```
//! Hard constraints (type/date/location/UI filters) are applied in SQL so every candidate
//! source respects them. If strict constraints yield nothing, they are relaxed to soft
//! boosts and the response says so.

use crate::db::repo::{self, FileRecord};
use crate::embed::vector::VectorIndex;
use crate::embed::{EmbedKind, Embedder};
use crate::error::Result;
use crate::query::{light_stem, normalize, DateField, ParsedQuery};
use crate::rank::{self, RankingConfig, Reason, ReasonKind, Signals};
use chrono::{FixedOffset, TimeZone};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UiFilters {
    pub categories: Vec<String>,
    pub extensions: Vec<String>,
    pub folder_ids: Vec<i64>,
    pub modified_from: Option<i64>,
    pub modified_to: Option<i64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    Relevance,
    Modified,
    Name,
    Size,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchOptions {
    pub limit: usize,
    pub filters: UiFilters,
    pub sort: SortBy,
    /// When false, skip the embedding step (used for instant first results while typing).
    pub semantic: bool,
    pub record_history: bool,
    /// Skip the result cache (benchmarks).
    pub bypass_cache: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            limit: 50,
            filters: UiFilters::default(),
            sort: SortBy::Relevance,
            semantic: true,
            record_history: false,
            bypass_cache: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnippetPart {
    pub text: String,
    pub highlight: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snippet {
    pub parts: Vec<SnippetPart>,
    pub locator: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub file: FileRecord,
    pub score: f32,
    pub confidence: f32,
    pub confidence_label: String,
    pub snippet: Option<Snippet>,
    pub matched_terms: Vec<String>,
    pub reasons: Vec<Reason>,
    pub signals: Signals,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Correction {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query: String,
    pub parsed: ParsedQuery,
    pub results: Vec<SearchResult>,
    pub total_candidates: usize,
    pub took_ms: u64,
    pub semantic_used: bool,
    pub corrections: Vec<Correction>,
    /// Set when strict constraints matched nothing and were relaxed.
    pub relaxed_notice: Option<String>,
    pub history_id: Option<i64>,
}

pub struct SearchContext<'a> {
    pub ranking: &'a RankingConfig,
    pub embedder: Option<&'a dyn Embedder>,
    pub vectors: Option<&'a VectorIndex>,
    pub now: i64,
    pub offset: FixedOffset,
}

#[derive(Default)]
struct Cand {
    bm25: f32,
    best_text: Option<String>,
    best_locator: Option<String>,
    best_source: String,
    content_terms: HashSet<String>,
    ocr_terms: HashSet<String>,
    phrase_hits: HashSet<String>,
    semantic_raw: Option<f32>,
    sem_text: Option<String>,
    sem_locator: Option<String>,
    sem_source: Option<String>,
}

const FTS_LIMIT: i64 = 400;
const NAME_LIMIT: i64 = 300;
const VEC_K: usize = 300;

pub fn search(
    conn: &Connection,
    q: &ParsedQuery,
    opts: &SearchOptions,
    ctx: &SearchContext<'_>,
) -> Result<SearchResponse> {
    let started = Instant::now();
    let mut resp = run(conn, q, opts, ctx)?;
    if resp.results.is_empty() && q.strict && q.has_constraints() && q.has_content() {
        let mut soft = q.clone();
        soft.strict = false;
        let mut r2 = run(conn, &soft, opts, ctx)?;
        if !r2.results.is_empty() {
            let what: Vec<String> = [
                q.file_type.as_ref().map(|t| t.label.clone()),
                q.date.as_ref().map(|d| format!("“{}”", d.label)),
                (!q.location.is_empty()).then(|| format!("in {}", q.location.join(", "))),
            ]
            .into_iter()
            .flatten()
            .collect();
            r2.relaxed_notice = Some(format!(
                "Nothing matched {} exactly, so these are the closest matches.",
                what.join(" + ")
            ));
            resp = r2;
        }
    }
    resp.took_ms = started.elapsed().as_millis() as u64;
    if opts.record_history && !q.raw.trim().is_empty() {
        resp.history_id = Some(repo::record_search(
            conn,
            &q.raw,
            &q.normalized,
            resp.results.len(),
        )?);
    }
    Ok(resp)
}

fn run(
    conn: &Connection,
    q: &ParsedQuery,
    opts: &SearchOptions,
    ctx: &SearchContext<'_>,
) -> Result<SearchResponse> {
    let prof = std::env::var_os("FINDLY_PROFILE").is_some();
    let t_start = Instant::now();
    let mark = |label: &str| {
        if prof {
            eprintln!(
                "[profile] {label}: {:.1} ms",
                t_start.elapsed().as_secs_f64() * 1000.0
            );
        }
    };
    let filter = build_filter(q, &opts.filters);
    let corrections = if q.has_content() {
        correct_terms(conn, &q.terms)?
    } else {
        vec![]
    };
    let mut search_terms: Vec<String> = q.terms.clone();
    for c in &corrections {
        if !search_terms.contains(&c.to) {
            search_terms.push(c.to.clone());
        }
    }
    let mut cands: HashMap<i64, Cand> = HashMap::new();
    mark("corrections");

    // ---- 1. Full-text (BM25) over chunks
    if q.has_content() {
        // Near-universal terms (in >50% of chunks) carry no ranking signal but make BM25 score
        // almost every chunk. Drop them from the match when rarer terms exist; they still count
        // for coverage, filename and highlighting.
        let fts_terms = prune_common_terms(conn, &search_terms)?;
        if let Some(expr) = fts_expression(&fts_terms, &q.expansions, &q.phrases) {
            // Rank inside FTS first (cheap top-k), then join and filter. With hard filters the
            // inner window is widened so selective filters still find their matches.
            let inner = if filter.args.is_empty() {
                FTS_LIMIT
            } else {
                FTS_LIMIT * 8
            };
            let sql = format!(
                "SELECT c.file_id, -m.b AS s, c.locator, c.source, c.text, c.aux
                 FROM (SELECT rowid AS id, bm25(chunks_fts, 1.0, 0.6) AS b FROM chunks_fts
                       WHERE chunks_fts MATCH ?1 ORDER BY b LIMIT {inner}) m
                 JOIN chunks c ON c.id = m.id JOIN files f ON f.id = c.file_id
                 WHERE 1=1 {} ORDER BY m.b LIMIT {FTS_LIMIT}",
                filter.sql
            );
            let mut args: Vec<Value> = vec![expr.into()];
            args.extend(filter.args.iter().cloned());
            let mut st = conn.prepare_cached(&sql)?;
            let mut rows = st.query(rusqlite::params_from_iter(args))?;
            while let Some(r) = rows.next()? {
                let fid: i64 = r.get(0)?;
                let s: f64 = r.get(1)?;
                let locator: Option<String> = r.get(2)?;
                let source: String = r.get(3)?;
                let text: String = r.get(4)?;
                let aux: String = r.get(5)?;
                let norm = format!("{} \n {}", fast_norm(&text), aux);
                let c = cands.entry(fid).or_default();
                for t in &search_terms {
                    if term_in(&norm, t) {
                        if source == "ocr" {
                            c.ocr_terms.insert(t.clone());
                        } else {
                            c.content_terms.insert(t.clone());
                        }
                    }
                }
                for p in &q.phrases {
                    if norm.contains(p.as_str()) {
                        c.phrase_hits.insert(p.clone());
                    }
                }
                if (s as f32) > c.bm25 {
                    c.bm25 = s as f32;
                    c.best_text = Some(text);
                    c.best_locator = locator;
                    c.best_source = source;
                }
            }
        }
    }

    mark("fts");
    // ---- 2. Filename / path (trigram index: substring + fuzzy trigram overlap)
    if q.has_content() {
        if let Some(expr) = name_expression(&search_terms) {
            let sql = format!(
                "SELECT f.id FROM names_fts JOIN files f ON f.id = names_fts.rowid
                 WHERE names_fts MATCH ?1 {} ORDER BY bm25(names_fts) LIMIT {NAME_LIMIT}",
                filter.sql
            );
            let mut args: Vec<Value> = vec![expr.into()];
            args.extend(filter.args.iter().cloned());
            let mut st = conn.prepare_cached(&sql)?;
            let ids: Vec<i64> = st
                .query_map(rusqlite::params_from_iter(args), |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in ids {
                cands.entry(id).or_default();
            }
        }
    }

    mark("names");
    // ---- 3. Semantic (vector index)
    let mut semantic_used = false;
    if opts.semantic && q.has_content() {
        if let (Some(emb), Some(vi)) = (ctx.embedder, ctx.vectors) {
            if !vi.is_empty() {
                let qv = emb.embed(&[q.semantic_text.as_str()], EmbedKind::Query)?;
                if let Some(qv) = qv.first() {
                    semantic_used = true;
                    let hits = vi.search(qv, VEC_K);
                    let score_by_hash: HashMap<&str, f32> = hits
                        .iter()
                        .map(|h| (h.content_hash.as_str(), h.score))
                        .collect();
                    if !hits.is_empty() {
                        let ph = vec!["?"; hits.len()].join(",");
                        let sql = format!(
                            "SELECT c.file_id, c.content_hash, c.locator, c.source, c.text FROM chunks c JOIN files f ON f.id = c.file_id
                             WHERE c.content_hash IN ({ph}) {}",
                            filter.sql
                        );
                        let mut args: Vec<Value> = hits
                            .iter()
                            .map(|h| Value::from(h.content_hash.clone()))
                            .collect();
                        args.extend(filter.args.iter().cloned());
                        let mut st = conn.prepare(&sql)?;
                        let mut rows = st.query(rusqlite::params_from_iter(args))?;
                        while let Some(r) = rows.next()? {
                            let fid: i64 = r.get(0)?;
                            let h: String = r.get(1)?;
                            let s = *score_by_hash.get(h.as_str()).unwrap_or(&0.0);
                            if rank::semantic_rescale(ctx.ranking, s) <= 0.0 {
                                continue;
                            }
                            let c = cands.entry(fid).or_default();
                            if c.semantic_raw.is_none_or(|x| s > x) {
                                c.semantic_raw = Some(s);
                                c.sem_locator = r.get(2)?;
                                c.sem_source = Some(r.get(3)?);
                                c.sem_text = Some(r.get(4)?);
                            }
                        }
                    }
                }
            }
        }
    }

    // ---- 4. Metadata-only queries ("excel files from october")
    if !q.has_content() {
        let order = match opts.sort {
            SortBy::Name => "f.filename COLLATE NOCASE",
            SortBy::Size => "f.size DESC",
            _ => "COALESCE(f.modified_time, f.created_time, 0) DESC",
        };
        let sql = format!(
            "SELECT f.id FROM files f WHERE 1=1 {} ORDER BY {order} LIMIT ?",
            filter.sql
        );
        let mut args = filter.args.clone();
        args.push((opts.limit.max(1) as i64 * 4).into());
        let mut st = conn.prepare_cached(&sql)?;
        let ids: Vec<i64> = st
            .query_map(rusqlite::params_from_iter(args), |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in ids {
            cands.entry(id).or_default();
        }
    }

    mark("semantic+meta");
    let total_candidates = cands.len();
    let ids: Vec<i64> = cands.keys().copied().collect();
    let files = repo::get_files(conn, &ids)?;
    let feedback = feedback_for(conn, &q.normalized)?;

    // ---- 5. Signals, scoring, explanations
    let w = rank::effective_weights(ctx.ranking, q, semantic_used);
    let max_bm25 = cands
        .values()
        .map(|c| c.bm25)
        .fold(0f32, f32::max)
        .max(1e-6);
    let mut results = Vec::with_capacity(files.len());
    let mut snippet_inputs: HashMap<i64, Option<(String, Option<String>, String)>> = HashMap::new();
    for file in files {
        let Some(c) = cands.remove(&file.id) else {
            continue;
        };
        let fname_l = split_camel(&normalize(&file.filename));
        let dir_l =
            normalize(&file.rel_path[..file.rel_path.len().saturating_sub(file.filename.len())]);

        let mut s = Signals {
            bm25: c.bm25 / max_bm25,
            ..Default::default()
        };
        if let Some(raw) = c.semantic_raw {
            s.semantic_raw = Some(raw);
            s.semantic = Some(rank::semantic_rescale(ctx.ranking, raw));
        }
        // Filename and coverage are measured on the user's terms; a corrected spelling
        // counts for the term it corrects.
        let mut fname_terms = vec![];
        let mut fn_sum = 0f32;
        let mut covered = 0usize;
        for t in &q.terms {
            let alt = corrections
                .iter()
                .find(|x| &x.from == t)
                .map(|x| x.to.as_str());
            let fs = rank::filename_term_score(t, &fname_l)
                .max(alt.map_or(0.0, |a| rank::filename_term_score(a, &fname_l)));
            if fs >= 0.6 {
                fname_terms.push(t.clone());
            }
            fn_sum += fs;
            let in_content = c.content_terms.contains(t)
                || c.ocr_terms.contains(t)
                || alt.is_some_and(|a| c.content_terms.contains(a) || c.ocr_terms.contains(a));
            if in_content || fs >= 0.6 {
                covered += 2;
            } else if t.chars().count() >= 4 && dir_l.contains(t.as_str()) {
                covered += 1; // folder name only: weaker evidence
            }
        }
        if !q.terms.is_empty() {
            s.filename = fn_sum / q.terms.len() as f32;
            s.coverage = covered as f32 / (2 * q.terms.len()) as f32;
        }
        if !q.phrases.is_empty() {
            s.phrase = c.phrase_hits.len() as f32 / q.phrases.len() as f32;
        }
        let norm_path = normalize(&file.path);
        let loc_hit = q.location.iter().any(|l| path_has_segment(&norm_path, l));
        let hint_hit = q
            .location_hints
            .iter()
            .any(|l| path_has_segment(&norm_path, l));
        s.location = if !q.location.is_empty() {
            loc_hit as i32 as f32
        } else if hint_hit {
            1.0
        } else if !q.terms.is_empty() {
            q.terms
                .iter()
                .filter(|t| t.len() >= 3 && dir_l.contains(t.as_str()))
                .count() as f32
                / q.terms.len() as f32
        } else {
            0.0
        };
        let type_ok = q
            .file_type
            .as_ref()
            .map(|t| t.matches(&file.category, &file.extension));
        s.type_match = type_ok.unwrap_or(false) as i32 as f32;
        let ts = date_for(
            &file,
            q.date
                .as_ref()
                .map(|d| d.field)
                .unwrap_or(DateField::Modified),
        );
        let date_ok = q.date.as_ref().map(|d| ts.is_some_and(|t| d.contains(t)));
        s.date_match = date_ok.unwrap_or(false) as i32 as f32;
        if let Some(m) = file.modified_time {
            let age_days = ((ctx.now - m).max(0) as f32) / 86400.0;
            s.recency = (-age_days / ctx.ranking.recency_half_life_days).exp();
        }
        if q.visual && file.category == "image" && !c.ocr_terms.is_empty() {
            // OCR evidence is exactly what visual queries ask for.
            s.coverage = (s.coverage + 0.15).min(1.0);
        }
        s.feedback = feedback
            .get(&file.id)
            .map(|v| (*v as f32).tanh())
            .unwrap_or(0.0);

        let (score, mut confidence) = rank::score(&w, &s);
        if !q.has_content() && q.strict && q.has_constraints() {
            // Pure constraint queries ("excel files from october"): every result passed the
            // deterministic filters, so each is an exact match for what was asked.
            confidence = 1.0;
        }

        // Reasons — each one maps 1:1 to a signal that actually fired.
        let mut reasons: Vec<Reason> = vec![];
        if !fname_terms.is_empty() {
            reasons.push(Reason {
                kind: ReasonKind::Filename,
                text: format!("Filename matches {}", quote_list(&fname_terms)),
                contribution: s.filename * w.filename,
            });
        }
        let mut content_terms: Vec<String> = q
            .terms
            .iter()
            .filter(|t| {
                c.content_terms.contains(*t)
                    && !corrections
                        .iter()
                        .any(|x| &x.from == *t && c.content_terms.contains(&x.to))
            })
            .cloned()
            .collect();
        content_terms.extend(
            corrections
                .iter()
                .filter(|x| c.content_terms.contains(&x.to))
                .map(|x| x.to.clone()),
        );
        let expansion_hits: Vec<String> = q
            .expansions
            .iter()
            .filter(|e| {
                c.best_text
                    .as_ref()
                    .is_some_and(|t| term_in(&fast_norm(t), e))
            })
            .cloned()
            .collect();
        if !content_terms.is_empty() {
            let at = c
                .best_locator
                .as_ref()
                .filter(|_| c.best_source != "ocr")
                .map(|l| format!(" ({l})"))
                .unwrap_or_default();
            reasons.push(Reason {
                kind: ReasonKind::Content,
                text: format!("Content mentions {}{at}", quote_list(&content_terms)),
                contribution: (s.bm25 * w.bm25 + s.coverage * w.coverage) * 0.7,
            });
        } else if !expansion_hits.is_empty() && s.bm25 > 0.0 {
            reasons.push(Reason {
                kind: ReasonKind::Content,
                text: format!(
                    "Content mentions related term {}",
                    quote_list(&expansion_hits)
                ),
                contribution: s.bm25 * w.bm25 * 0.3,
            });
        }
        let ocr_terms: Vec<String> = search_terms
            .iter()
            .filter(|t| {
                c.ocr_terms.contains(*t)
                    && !corrections
                        .iter()
                        .any(|x| &x.from == *t && c.ocr_terms.contains(&x.to))
            })
            .cloned()
            .collect();
        if !ocr_terms.is_empty() {
            let boost = if q.visual { 1.2 } else { 0.6 };
            reasons.push(Reason {
                kind: ReasonKind::Ocr,
                text: format!(
                    "Text recognised in the image contains {}",
                    quote_list(&ocr_terms)
                ),
                contribution: s.coverage * w.coverage * boost,
            });
        }
        if s.phrase > 0.0 {
            let ph: Vec<String> = c.phrase_hits.iter().cloned().collect();
            reasons.push(Reason {
                kind: ReasonKind::Phrase,
                text: format!("Contains the exact phrase {}", quote_list(&ph)),
                contribution: s.phrase * w.phrase,
            });
        }
        if let (Some(sem), Some(raw)) = (s.semantic, s.semantic_raw) {
            if sem >= 0.15 {
                let strength = if sem >= 0.66 {
                    "Very similar"
                } else if sem >= 0.33 {
                    "Similar"
                } else {
                    "Loosely related"
                };
                let at = c
                    .sem_locator
                    .as_ref()
                    .map(|l| format!(" ({l})"))
                    .unwrap_or_default();
                reasons.push(Reason {
                    kind: ReasonKind::Semantic,
                    text: format!("{strength} in meaning to your search — cosine {raw:.2}{at}"),
                    contribution: sem * w.semantic,
                });
            }
        }
        if let (Some(true), Some(t)) = (type_ok, &q.file_type) {
            let how = if q.strict {
                "as requested"
            } else {
                "as you thought"
            };
            reasons.push(Reason {
                kind: ReasonKind::FileType,
                text: format!("Is a {} file, {how}", t.label),
                contribution: s.type_match * w.type_,
            });
        }
        if let (Some(true), Some(d), Some(t)) = (date_ok, &q.date, ts) {
            let verb = match d.field {
                DateField::Created => "Created",
                _ => "Modified",
            };
            let when = ctx
                .offset
                .timestamp_opt(t, 0)
                .single()
                .map(|x| x.format("%Y-%m-%d").to_string())
                .unwrap_or_default();
            reasons.push(Reason {
                kind: ReasonKind::Date,
                text: format!("{verb} {when}, matching “{}”", d.label),
                contribution: s.date_match * w.date,
            });
        }
        let dir_terms: Vec<String> = q
            .terms
            .iter()
            .filter(|t| t.chars().count() >= 4 && dir_l.contains(t.as_str()))
            .cloned()
            .collect();
        if q.location.is_empty() && !dir_terms.is_empty() {
            reasons.push(Reason {
                kind: ReasonKind::Location,
                text: format!("Folder path contains {}", quote_list(&dir_terms)),
                contribution: s.location * w.location,
            });
        }
        if loc_hit {
            reasons.push(Reason {
                kind: ReasonKind::Location,
                text: format!("Located in {}", quote_list(&q.location)),
                contribution: s.location * w.location,
            });
        } else if hint_hit {
            let h: Vec<String> = q
                .location_hints
                .iter()
                .filter(|l| path_has_segment(&norm_path, l))
                .cloned()
                .collect();
            reasons.push(Reason {
                kind: ReasonKind::Location,
                text: format!("In your {} folder", quote_list(&h)),
                contribution: s.location * w.location,
            });
        }
        if s.feedback > 0.0 {
            reasons.push(Reason {
                kind: ReasonKind::Feedback,
                text: "You chose this file for the same search before".into(),
                contribution: s.feedback * w.feedback,
            });
        }
        reasons.sort_by(|a, b| {
            b.contribution
                .partial_cmp(&a.contribution)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        // Snippet inputs are kept and rendered only for the results that survive truncation.
        let snippet_src = if let Some(t) = c.best_text {
            Some((t, c.best_locator, c.best_source))
        } else if let Some(t) = c.sem_text {
            Some((
                t,
                c.sem_locator,
                c.sem_source.unwrap_or_else(|| "content".into()),
            ))
        } else {
            None
        };
        snippet_inputs.insert(file.id, snippet_src);

        let mut matched: Vec<String> = fname_terms.clone();
        for t in content_terms.iter().chain(ocr_terms.iter()) {
            if !matched.contains(t) {
                matched.push(t.clone());
            }
        }
        results.push(SearchResult {
            file,
            score,
            confidence,
            confidence_label: rank::confidence_label(confidence).into(),
            snippet: None,
            matched_terms: matched,
            reasons,
            signals: s,
        });
    }

    mark("scoring");
    // ---- 6. Prune & order
    if q.has_content() {
        let best = results.iter().map(|r| r.confidence).fold(0f32, f32::max);
        // Absolute floor removes noise (e.g. trigram-only overlaps); relative floor trims the long tail.
        let floor = ctx.ranking.min_confidence.max(best * 0.15);
        results.retain(|r| {
            r.confidence >= floor && r.signals.feedback > -0.5 && !r.reasons.is_empty()
        });
    }
    match opts.sort {
        SortBy::Relevance => results.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.file.modified_time.cmp(&a.file.modified_time))
        }),
        SortBy::Modified => results.sort_by_key(|r| std::cmp::Reverse(r.file.modified_time)),
        SortBy::Name => results.sort_by_cached_key(|r| r.file.filename.to_lowercase()),
        SortBy::Size => results.sort_by_key(|r| std::cmp::Reverse(r.file.size)),
    }
    results.truncate(opts.limit.clamp(1, 500));
    let mut hl_terms: Vec<String> = search_terms.clone();
    hl_terms.extend(q.expansions.iter().cloned());
    hl_terms.extend(q.phrases.iter().cloned());
    for r in results.iter_mut() {
        r.snippet = match snippet_inputs.remove(&r.file.id).flatten() {
            Some((text, loc, src)) => Some(make_snippet(&text, &hl_terms, loc, &src)),
            None => first_chunk_snippet(conn, r.file.id, &hl_terms)?,
        };
    }
    mark("snippets");

    Ok(SearchResponse {
        query: q.raw.clone(),
        parsed: q.clone(),
        results,
        total_candidates,
        took_ms: 0,
        semantic_used,
        corrections,
        relaxed_notice: None,
        history_id: None,
    })
}

// ------------------------------------------------------------------ helpers

struct Filter {
    sql: String,
    args: Vec<Value>,
}

fn build_filter(q: &ParsedQuery, ui: &UiFilters) -> Filter {
    let mut sql = String::new();
    let mut args: Vec<Value> = vec![];
    // Only files whose folder is enabled.
    sql.push_str(" AND f.folder_id IN (SELECT id FROM folders WHERE enabled = 1)");
    if q.strict {
        if let Some(t) = &q.file_type {
            let mut parts = vec![];
            if !t.categories.is_empty() {
                parts.push(format!(
                    "f.category IN ({})",
                    vec!["?"; t.categories.len()].join(",")
                ));
                args.extend(
                    t.categories
                        .iter()
                        .map(|c| Value::from(c.as_str().to_string())),
                );
            }
            if !t.extensions.is_empty() {
                parts.push(format!(
                    "f.extension IN ({})",
                    vec!["?"; t.extensions.len()].join(",")
                ));
                args.extend(t.extensions.iter().map(|e| Value::from(e.clone())));
            }
            sql.push_str(&format!(" AND ({})", parts.join(" OR ")));
        }
        if let Some(d) = &q.date {
            let cols: &[&str] = match d.field {
                DateField::Created => &["COALESCE(f.created_time, f.modified_time)"],
                DateField::Modified | DateField::Any => {
                    &["COALESCE(f.modified_time, f.created_time)"]
                }
            };
            let mut ors = vec![];
            for col in cols {
                let mut conds = vec![];
                if let Some(from) = d.from {
                    conds.push(format!("{col} >= ?"));
                    args.push(from.into());
                }
                if let Some(to) = d.to {
                    conds.push(format!("{col} < ?"));
                    args.push(to.into());
                }
                ors.push(format!("({})", conds.join(" AND ")));
            }
            sql.push_str(&format!(" AND ({})", ors.join(" OR ")));
        }
        if !q.location.is_empty() {
            let mut ors = vec![];
            for l in &q.location {
                let esc = like_escape(l);
                ors.push(
                    "(f.canonical_path LIKE ? ESCAPE '\\' OR f.canonical_path LIKE ? ESCAPE '\\')"
                        .to_string(),
                );
                args.push(format!("%/{esc}/%").into());
                args.push(format!("%\\\\{esc}\\\\%").into());
            }
            sql.push_str(&format!(" AND ({})", ors.join(" OR ")));
        }
    }
    if !ui.categories.is_empty() {
        sql.push_str(&format!(
            " AND f.category IN ({})",
            vec!["?"; ui.categories.len()].join(",")
        ));
        args.extend(ui.categories.iter().map(|c| Value::from(c.clone())));
    }
    if !ui.extensions.is_empty() {
        sql.push_str(&format!(
            " AND f.extension IN ({})",
            vec!["?"; ui.extensions.len()].join(",")
        ));
        args.extend(
            ui.extensions
                .iter()
                .map(|c| Value::from(c.trim_start_matches('.').to_lowercase())),
        );
    }
    if !ui.folder_ids.is_empty() {
        sql.push_str(&format!(
            " AND f.folder_id IN ({})",
            vec!["?"; ui.folder_ids.len()].join(",")
        ));
        args.extend(ui.folder_ids.iter().map(|c| Value::from(*c)));
    }
    if let Some(from) = ui.modified_from {
        sql.push_str(" AND f.modified_time >= ?");
        args.push(from.into());
    }
    if let Some(to) = ui.modified_to {
        sql.push_str(" AND f.modified_time < ?");
        args.push(to.into());
    }
    Filter { sql, args }
}

fn like_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn fts_quote(t: &str) -> String {
    format!("\"{}\"", t.replace('"', "\"\""))
}

/// OR of terms (prefix-matched when ≥4 chars), expansions and phrases.
fn fts_expression(terms: &[String], expansions: &[String], phrases: &[String]) -> Option<String> {
    let mut parts: Vec<String> = vec![];
    for t in terms {
        // FTS tokens are alphanumeric runs; split "aws_cloud" or "c++" into tokens.
        let toks: Vec<&str> = t
            .split(|c: char| !c.is_alphanumeric())
            .filter(|x| !x.is_empty())
            .collect();
        if toks.is_empty() {
            continue;
        }
        if toks.len() > 1 {
            parts.push(fts_quote(&toks.join(" ")));
        } else if toks[0].chars().count() >= 4 {
            parts.push(format!("{}*", fts_quote(&light_stem(toks[0]))));
        } else {
            parts.push(fts_quote(toks[0]));
        }
    }
    for e in expansions.iter().chain(phrases.iter()) {
        let toks: Vec<&str> = e
            .split(|c: char| !c.is_alphanumeric())
            .filter(|x| !x.is_empty())
            .collect();
        if !toks.is_empty() {
            parts.push(fts_quote(&toks.join(" ")));
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" OR "))
    }
}

/// Trigram expression: substrings for each term, plus trigram overlap for typo tolerance.
fn name_expression(terms: &[String]) -> Option<String> {
    let mut parts: Vec<String> = vec![];
    for t in terms {
        let chars: Vec<char> = t.chars().collect();
        if chars.len() < 3 {
            continue;
        }
        parts.push(fts_quote(t));
        if chars.len() >= 5 {
            // Every trigram: a misspelling still shares most of them with the real name.
            let tris: Vec<String> = chars
                .windows(3)
                .map(|w| w.iter().collect::<String>())
                .filter(|g| g.chars().all(char::is_alphanumeric))
                .collect();
            // OR of trigrams; the fuzzy filename score in ranking discards weak overlaps.
            if tris.len() >= 3 {
                parts.extend(tris.iter().map(|g| fts_quote(g)));
            }
        }
    }
    if parts.is_empty() {
        return None;
    }
    let path_terms: Vec<String> = terms
        .iter()
        .filter(|t| t.chars().count() >= 4)
        .map(|t| fts_quote(t))
        .collect();
    if path_terms.is_empty() {
        Some(format!("filename : ({})", parts.join(" OR ")))
    } else {
        Some(format!(
            "filename : ({}) OR rel_path : ({})",
            parts.join(" OR "),
            path_terms.join(" OR ")
        ))
    }
}

/// For each term (≥4 chars) absent from the vocabulary, find the closest indexed word.
fn correct_terms(conn: &Connection, terms: &[String]) -> Result<Vec<Correction>> {
    let mut out = vec![];
    let mut exists = conn.prepare_cached("SELECT 1 FROM chunks_vocab WHERE term = ?1")?;
    let mut name_exists =
        conn.prepare_cached("SELECT 1 FROM files WHERE filename LIKE ?1 ESCAPE '\\' LIMIT 1")?;
    let mut cands = conn.prepare_cached(
        "SELECT term, doc FROM chunks_vocab WHERE term >= ?1 AND term < ?2 AND length(term) BETWEEN ?3 AND ?4 LIMIT 5000",
    )?;
    for t in terms {
        let n = t.chars().count();
        if n < 4 || !t.chars().all(char::is_alphabetic) {
            continue;
        }
        if exists.exists([t])? || name_exists.exists([format!("%{}%", like_escape(t))])? {
            continue;
        }
        let prefix: String = t.chars().take(1).collect();
        let upper = format!("{prefix}\u{10FFFF}");
        let max_d = if n <= 5 { 1 } else { 2 };
        let mut best: Option<(usize, i64, String)> = None;
        let mut rows = cands.query(rusqlite::params![
            prefix,
            upper,
            (n - max_d) as i64,
            (n + max_d) as i64
        ])?;
        while let Some(r) = rows.next()? {
            let term: String = r.get(0)?;
            let doc: i64 = r.get(1)?;
            let d = strsim::damerau_levenshtein(t, &term);
            if d <= max_d
                && best
                    .as_ref()
                    .is_none_or(|(bd, bdoc, _)| d < *bd || (d == *bd && doc > *bdoc))
            {
                best = Some((d, doc, term));
            }
        }
        if let Some((_, _, term)) = best {
            out.push(Correction {
                from: t.clone(),
                to: term,
            });
        }
    }
    Ok(out)
}

fn prune_common_terms(conn: &Connection, terms: &[String]) -> Result<Vec<String>> {
    if terms.len() < 2 {
        return Ok(terms.to_vec());
    }
    let total: i64 = conn.query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0))?;
    if total < 2000 {
        return Ok(terms.to_vec()); // small indexes: always score every term
    }
    let mut st = conn.prepare_cached("SELECT doc FROM chunks_vocab WHERE term = ?1")?;
    let mut keep = vec![];
    let mut common = vec![];
    for t in terms {
        let df: i64 = st.query_row([t], |r| r.get(0)).optional()?.unwrap_or(0);
        if df * 2 > total {
            common.push(t.clone());
        } else {
            keep.push(t.clone());
        }
    }
    Ok(if keep.is_empty() { common } else { keep })
}

fn feedback_for(conn: &Connection, normalized: &str) -> Result<HashMap<i64, i64>> {
    let mut st = conn.prepare_cached("SELECT file_id, SUM(relevance_feedback) FROM feedback WHERE normalized_query = ?1 GROUP BY file_id")?;
    let rows = st.query_map([normalized], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn date_for(f: &FileRecord, field: DateField) -> Option<i64> {
    match field {
        DateField::Created => f.created_time.or(f.modified_time),
        _ => f.modified_time.or(f.created_time),
    }
}

/// `normalize` with an ASCII fast path (most document text): lowercase only.
fn fast_norm(s: &str) -> String {
    if s.is_ascii() {
        s.to_ascii_lowercase()
    } else {
        normalize(s)
    }
}

/// Word-prefix match on normalised text. Short terms (≤3) need a whole word.
pub fn term_in(norm_text: &str, term: &str) -> bool {
    if term_in_exact(norm_text, term) {
        return true;
    }
    let st = light_stem(term);
    st != term && term_in_exact(norm_text, &st)
}

fn term_in_exact(norm_text: &str, term: &str) -> bool {
    if term.contains(' ') {
        return norm_text.contains(term);
    }
    let short = term.chars().count() <= 3;
    let mut start = 0;
    while let Some(p) = norm_text[start..].find(term) {
        let i = start + p;
        let before_ok = norm_text[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after = norm_text[i + term.len()..].chars().next();
        let after_ok = !short || after.is_none_or(|c| !c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = i + term.len().max(1);
        if start >= norm_text.len() {
            break;
        }
    }
    false
}

fn path_has_segment(norm_path: &str, seg: &str) -> bool {
    norm_path.split(['/', '\\']).any(|s| s == seg)
}

fn split_camel(s: &str) -> String {
    // normalize() already lowercased; camel splitting must use the original — callers pass normalised
    // filenames, so we only split on separators here and rely on substring matching for concatenations.
    s.replace(['_', '-', '.'], " ")
}

fn quote_list(items: &[String]) -> String {
    let shown: Vec<String> = items.iter().take(4).map(|t| format!("“{t}”")).collect();
    let more = items.len().saturating_sub(4);
    if more > 0 {
        format!("{} +{more}", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

const SNIPPET_CHARS: usize = 240;

/// Build a highlighted excerpt around the first match. Returns structured parts so the UI
/// never has to render HTML from document content.
pub fn make_snippet(
    text: &str,
    terms: &[String],
    locator: Option<String>,
    source: &str,
) -> Snippet {
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = normalize(text).chars().collect();
    // Normalisation can change length (rare: ligatures); fall back to no-highlight.
    let aligned = lower.len() == chars.len();
    let mut first: Option<usize> = None;
    let mut marks = vec![false; chars.len()];
    if aligned {
        let lower_s: String = lower.iter().collect();
        for t in terms.iter().filter(|t| t.chars().count() >= 2) {
            let tl: Vec<char> = t.chars().collect();
            let mut i = 0;
            while i + tl.len() <= lower.len() {
                if lower[i..i + tl.len()] == tl[..] {
                    // Word start, or a camelCase boundary ("Error" in "ModuleNotFoundError").
                    let before_ok = i == 0
                        || !lower[i - 1].is_alphanumeric()
                        || (tl.len() >= 4
                            && chars[i].is_uppercase()
                            && chars[i - 1].is_lowercase());
                    if before_ok {
                        // Extend highlight to end of word (prefix matches).
                        let mut j = i + tl.len();
                        while j < lower.len() && lower[j].is_alphanumeric() && tl.len() >= 4 {
                            j += 1;
                        }
                        for m in marks.iter_mut().take(j).skip(i) {
                            *m = true;
                        }
                        first = Some(first.map_or(i, |f| f.min(i)));
                    }
                    i += tl.len();
                } else {
                    i += 1;
                }
            }
        }
        let _ = lower_s;
    }
    let start = first.map(|f| f.saturating_sub(60)).unwrap_or(0);
    // Snap to a word boundary.
    let start = if start > 0 {
        (start..chars.len().min(start + 20))
            .find(|&i| chars[i].is_whitespace())
            .map(|i| i + 1)
            .unwrap_or(start)
    } else {
        0
    };
    let end = (start + SNIPPET_CHARS).min(chars.len());
    let mut parts: Vec<SnippetPart> = vec![];
    if start > 0 {
        parts.push(SnippetPart {
            text: "…".into(),
            highlight: false,
        });
    }
    let mut cur = String::new();
    let mut cur_hl = false;
    for i in start..end {
        let ch = if chars[i].is_whitespace() {
            ' '
        } else {
            chars[i]
        };
        if marks[i] != cur_hl && !cur.is_empty() {
            parts.push(SnippetPart {
                text: std::mem::take(&mut cur),
                highlight: cur_hl,
            });
        }
        cur_hl = marks[i];
        if ch == ' ' && cur.ends_with(' ') {
            continue;
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        parts.push(SnippetPart {
            text: cur,
            highlight: cur_hl,
        });
    }
    if end < chars.len() {
        parts.push(SnippetPart {
            text: "…".into(),
            highlight: false,
        });
    }
    Snippet {
        parts,
        locator,
        source: source.to_string(),
    }
}

fn first_chunk_snippet(
    conn: &Connection,
    file_id: i64,
    terms: &[String],
) -> Result<Option<Snippet>> {
    let mut st = conn.prepare_cached(
        "SELECT text, locator, source FROM chunks WHERE file_id = ?1 ORDER BY chunk_index LIMIT 1",
    )?;
    let mut rows = st.query([file_id])?;
    if let Some(r) = rows.next()? {
        let text: String = r.get(0)?;
        let source: String = r.get(2)?;
        return Ok(Some(make_snippet(&text, terms, r.get(1)?, &source)));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts_expr_quotes_and_prefixes() {
        let e = fts_expression(
            &["architecture".into(), "s3".into(), "aws_cloud".into()],
            &["amazon web services".into()],
            &[],
        )
        .unwrap();
        assert_eq!(
            e,
            "\"architecture\"* OR \"s3\" OR \"aws cloud\" OR \"amazon web services\""
        );
        // Injection attempt is neutralised by quoting.
        let e = fts_expression(&["a\" OR x:".into()], &[], &[]).unwrap();
        assert!(e.starts_with('"'));
    }

    #[test]
    fn term_matching() {
        assert!(term_in("amazon s3 and cloudfront", "s3"));
        assert!(!term_in("as3x", "s3"));
        assert!(term_in("architectures", "architect"));
        assert!(!term_in("rearchitect", "architect"));
    }

    #[test]
    fn snippet_highlights() {
        let s = make_snippet(
            "We use Amazon S3 and CloudFront for delivery.",
            &["s3".into(), "cloudfront".into()],
            None,
            "content",
        );
        let hl: Vec<&str> = s
            .parts
            .iter()
            .filter(|p| p.highlight)
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(hl, vec!["S3", "CloudFront"]);
        let s = make_snippet(
            "ModuleNotFoundError: no module",
            &["error".into()],
            None,
            "ocr",
        );
        let hl: Vec<&str> = s
            .parts
            .iter()
            .filter(|p| p.highlight)
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(hl, vec!["Error"]);
    }
}
