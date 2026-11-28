//! Ranking: combine retrieval signals into one score and a truthful explanation.
//!
//! # Design
//!
//! Each candidate file gets a vector of signals, every one normalised to `[0, 1]`:
//!
//! | signal     | definition                                                                  |
//! |------------|-----------------------------------------------------------------------------|
//! | `semantic` | max cosine(query, chunk) over the file's chunks, rescaled from the model's   |
//! |            | typical `[floor, ceil]` band (cosines of small models cluster high)          |
//! | `bm25`     | best chunk BM25, divided by the best BM25 in this result set (min-max)       |
//! | `coverage` | fraction of query terms found in the file (content ∪ filename)               |
//! | `phrase`   | 1 if every quoted phrase occurs in the content                               |
//! | `filename` | mean over terms of best fuzzy (Jaro-Winkler / substring) match in the name   |
//! | `location` | fraction of terms / location hints matching the folder path                  |
//! | `type`     | 1 if a *soft* type hint matches (hard type constraints are filters instead)  |
//! | `date`     | 1 if a *soft* date hint matches                                              |
//! | `recency`  | exp(−age_days / half_life) – a weak tie-breaker                              |
//! | `feedback` | tanh(Σ feedback for this normalised query)                                   |
//!
//! `score = Σ wᵢ·mᵢ·sᵢ` where `wᵢ` are configured weights and `mᵢ` intent multipliers
//! (e.g. filename-intent doubles the filename weight). `confidence = score / Σ wᵢ·mᵢ`
//! over the signals that were *available* for this query (semantic is excluded from the
//! denominator when no model is loaded) so confidence stays comparable.
//!
//! Lexical BM25 and coverage are complementary: BM25 rewards rare-term density, coverage
//! rewards matching *all* the things the user remembered. Weights are tuned with the
//! evaluation harness (`findly eval`), never by hand-waving; see docs/RANKING.md.

use crate::query::{Intent, ParsedQuery};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RankingConfig {
    pub w_semantic: f32,
    pub w_bm25: f32,
    pub w_coverage: f32,
    pub w_phrase: f32,
    pub w_filename: f32,
    pub w_location: f32,
    pub w_type: f32,
    pub w_date: f32,
    pub w_recency: f32,
    pub w_feedback: f32,
    /// Cosine below `floor` ⇒ 0, above `ceil` ⇒ 1. Model-dependent.
    pub semantic_floor: f32,
    pub semantic_ceil: f32,
    pub recency_half_life_days: f32,
    /// Multiplier on filename weight when the query looks like a filename.
    pub filename_intent_boost: f32,
    /// Multiplier on bm25/coverage when the user asked for exact content.
    pub content_intent_boost: f32,
    /// Results below this confidence are dropped (unless nothing else matched).
    pub min_confidence: f32,
}

impl Default for RankingConfig {
    fn default() -> Self {
        Self {
            w_semantic: 0.30,
            w_bm25: 0.20,
            w_coverage: 0.20,
            w_phrase: 0.10,
            w_filename: 0.18,
            w_location: 0.04,
            w_type: 0.06,
            w_date: 0.06,
            w_recency: 0.02,
            w_feedback: 0.08,
            semantic_floor: 0.76,
            semantic_ceil: 0.90,
            recency_half_life_days: 180.0,
            filename_intent_boost: 2.0,
            content_intent_boost: 1.4,
            min_confidence: 0.06,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Signals {
    pub semantic: Option<f32>,
    pub semantic_raw: Option<f32>,
    pub bm25: f32,
    pub coverage: f32,
    pub phrase: f32,
    pub filename: f32,
    pub location: f32,
    pub type_match: f32,
    pub date_match: f32,
    pub recency: f32,
    pub feedback: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasonKind {
    Semantic,
    Content,
    Ocr,
    Phrase,
    Filename,
    Location,
    FileType,
    Date,
    Feedback,
    Recency,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reason {
    pub kind: ReasonKind,
    pub text: String,
    /// Contribution to the final score (for ordering and optional display).
    pub contribution: f32,
}

pub struct Weights {
    pub semantic: f32,
    pub bm25: f32,
    pub coverage: f32,
    pub phrase: f32,
    pub filename: f32,
    pub location: f32,
    pub type_: f32,
    pub date: f32,
    pub recency: f32,
    pub feedback: f32,
}

impl Weights {
    pub fn total(&self) -> f32 {
        self.semantic
            + self.bm25
            + self.coverage
            + self.phrase
            + self.filename
            + self.location
            + self.type_
            + self.date
            + self.recency
            + self.feedback
    }
}

/// Effective weights for this query (intent multipliers applied, unavailable signals zeroed).
pub fn effective_weights(
    cfg: &RankingConfig,
    q: &ParsedQuery,
    semantic_available: bool,
) -> Weights {
    let fname = if q.intents.contains(&Intent::Filename) {
        cfg.filename_intent_boost
    } else {
        1.0
    };
    let content = if q.intents.contains(&Intent::Content) {
        cfg.content_intent_boost
    } else {
        1.0
    };
    let has_text = q.has_content();
    Weights {
        semantic: if semantic_available && has_text {
            cfg.w_semantic
        } else {
            0.0
        },
        bm25: if has_text { cfg.w_bm25 * content } else { 0.0 },
        coverage: if has_text {
            cfg.w_coverage * content
        } else {
            0.0
        },
        phrase: if q.phrases.is_empty() {
            0.0
        } else {
            cfg.w_phrase
        },
        filename: if has_text {
            cfg.w_filename * fname
        } else {
            0.0
        },
        location: if has_text || !q.location.is_empty() {
            cfg.w_location
        } else {
            0.0
        },
        type_: if q.file_type.is_some() && !q.strict {
            cfg.w_type
        } else {
            0.0
        },
        date: if q.date.is_some() && !q.strict {
            cfg.w_date
        } else {
            0.0
        },
        recency: cfg.w_recency,
        feedback: cfg.w_feedback,
    }
}

pub fn semantic_rescale(cfg: &RankingConfig, cos: f32) -> f32 {
    ((cos - cfg.semantic_floor) / (cfg.semantic_ceil - cfg.semantic_floor).max(1e-3))
        .clamp(0.0, 1.0)
}

/// Returns (score, confidence in [0,1]).
pub fn score(w: &Weights, s: &Signals) -> (f32, f32) {
    let total = s.semantic.unwrap_or(0.0) * w.semantic
        + s.bm25 * w.bm25
        + s.coverage * w.coverage
        + s.phrase * w.phrase
        + s.filename * w.filename
        + s.location * w.location
        + s.type_match * w.type_
        + s.date_match * w.date
        + s.recency * w.recency
        + s.feedback.max(0.0) * w.feedback
        + s.feedback.min(0.0) * w.feedback * 2.0; // negative feedback demotes harder
                                                  // Recency & feedback are bonuses, not evidence: exclude from the confidence denominator.
    let denom = (w.total() - w.recency - w.feedback).max(1e-3);
    let evidence = total - s.recency * w.recency - s.feedback * w.feedback;
    (total, (evidence / denom).clamp(0.0, 1.0))
}

pub fn confidence_label(c: f32) -> &'static str {
    if c >= 0.55 {
        "high"
    } else if c >= 0.28 {
        "medium"
    } else {
        "low"
    }
}

/// Jaro-Winkler / substring based fuzzy match of a term against filename tokens.
pub fn filename_term_score(term: &str, filename_lower: &str) -> f32 {
    // Identifier-style terms ("img_2041", "q3-report") are compared with separators unified.
    if term.contains(['_', '-', '.']) {
        let unified = term.replace(['_', '-', '.'], " ");
        let fl = filename_lower.replace(['_', '-', '.'], " ");
        if fl.contains(unified.trim()) {
            return 1.0;
        }
    }
    // Substring anywhere only for longer terms ("architecture" in "awsarchitecture");
    // short ones must start a token so "car" doesn't match "card".
    if term.chars().count() >= 5 && filename_lower.contains(term) {
        return 1.0;
    }
    let mut best = 0f32;
    for tok in filename_lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
    {
        if tok == term {
            return 1.0;
        }
        // Prefix match: "arch" ⇒ "architecture"
        if term.chars().count() >= 4 && tok.starts_with(term) {
            best = best.max(0.85);
            continue;
        }
        let stem = crate::query::light_stem(term);
        if stem != term && tok.starts_with(&stem) {
            best = best.max(0.8);
            continue;
        }
        if term.len() >= 4 && tok.len() >= 4 {
            let jw = strsim::jaro_winkler(term, tok) as f32;
            if jw >= 0.90 {
                best = best.max((jw - 0.90) / 0.10 * 0.3 + 0.6);
            }
        }
    }
    // camelCase / concatenated names: "awsarchitecture" contains term handled above; split camel in caller.
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_filename() {
        assert_eq!(
            filename_term_score("architecture", "aws_cloud_architecture.pdf"),
            1.0
        );
        assert!(filename_term_score("architecure", "aws_cloud_architecture.pdf") >= 0.6);
        assert!(filename_term_score("arch", "aws_cloud_architecture.pdf") >= 0.85);
        assert_eq!(
            filename_term_score("banana", "aws_cloud_architecture.pdf"),
            0.0
        );
        assert_eq!(
            filename_term_score("car", "screenshot contact card png"),
            0.0
        );
        assert_eq!(filename_term_score("car", "red sports car jpg"), 1.0);
        assert_eq!(filename_term_score("img_2041", "img 2041 jpg"), 1.0);
    }

    #[test]
    fn confidence_bounded_and_monotonic() {
        let cfg = RankingConfig::default();
        let q = crate::query::parse(
            "aws architecture",
            chrono::Utc::now(),
            chrono::FixedOffset::east_opt(0).unwrap(),
        );
        let w = effective_weights(&cfg, &q, false);
        let weak = Signals {
            bm25: 0.2,
            coverage: 0.5,
            ..Default::default()
        };
        let strong = Signals {
            bm25: 1.0,
            coverage: 1.0,
            filename: 1.0,
            ..Default::default()
        };
        let (s1, c1) = score(&w, &weak);
        let (s2, c2) = score(&w, &strong);
        assert!(s2 > s1 && c2 > c1);
        assert!(c2 <= 1.0 && c1 >= 0.0);
        assert_eq!(w.semantic, 0.0, "semantic must not count when unavailable");
    }
}
