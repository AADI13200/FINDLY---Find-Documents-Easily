//! Query understanding: normalisation, constraint extraction (type, date, location),
//! intent classification and query expansion. Fully deterministic and local.
//!
//! The parser removes words that express *constraints* ("pdf", "last week", "in Downloads")
//! from the content terms and turns them into filters, so "Excel files from October"
//! becomes `category = spreadsheet AND modified ∈ October` with no content terms at all.

use crate::classify::Category;
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    Content,
    Filename,
    FileType,
    Date,
    Location,
    Topic,
    Visual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateField {
    Modified,
    Created,
    /// No explicit word: treated as modified time (what file managers show).
    Any,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DateRange {
    /// Inclusive unix seconds.
    pub from: Option<i64>,
    /// Exclusive unix seconds.
    pub to: Option<i64>,
    pub field: DateField,
    /// The words the user typed, for explanations ("last week").
    pub label: String,
}

impl DateRange {
    pub fn contains(&self, t: i64) -> bool {
        self.from.is_none_or(|f| t >= f) && self.to.is_none_or(|x| t < x)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TypeConstraint {
    pub categories: Vec<Category>,
    pub extensions: Vec<String>,
    /// Human label ("PDF", "spreadsheet").
    pub label: String,
}

impl TypeConstraint {
    pub fn is_empty(&self) -> bool {
        self.categories.is_empty() && self.extensions.is_empty()
    }
    pub fn matches(&self, category: &str, ext: &str) -> bool {
        self.extensions.iter().any(|e| e == ext)
            || self.categories.iter().any(|c| c.as_str() == category)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParsedQuery {
    pub raw: String,
    pub normalized: String,
    /// Content terms (lowercased, stopwords and constraint words removed).
    pub terms: Vec<String>,
    /// Exact phrases from "quotes".
    pub phrases: Vec<String>,
    /// Extra terms from synonyms, searched with lower weight.
    pub expansions: Vec<String>,
    pub file_type: Option<TypeConstraint>,
    pub date: Option<DateRange>,
    pub location: Vec<String>,
    /// Soft location hints, e.g. "I downloaded" → downloads folder. Boost only, never filter.
    pub location_hints: Vec<String>,
    /// Constraints are hard filters unless the user hedged ("I think it was a PDF").
    pub strict: bool,
    pub intents: Vec<Intent>,
    /// The user wants an image/screenshot showing something; OCR text is weighted up.
    pub visual: bool,
    /// Text to embed for semantic search (constraint words removed).
    pub semantic_text: String,
}

impl ParsedQuery {
    pub fn has_content(&self) -> bool {
        !self.terms.is_empty() || !self.phrases.is_empty()
    }
    pub fn has_constraints(&self) -> bool {
        self.file_type.is_some() || self.date.is_some() || !self.location.is_empty()
    }
}

/// Light, language-agnostic suffix stripping for recall ("prediction" → "predict",
/// "policies" → "polic"). Used as a *prefix*, so it only widens matches.
pub fn light_stem(t: &str) -> String {
    let n = t.chars().count();
    if n < 6 || !t.chars().all(char::is_alphabetic) {
        return t.to_string();
    }
    for suf in [
        "ations", "ation", "ments", "ment", "ings", "ing", "ions", "ion", "ers", "ies", "es", "ed",
        "er", "s", "ly",
    ] {
        if let Some(root) = t.strip_suffix(suf) {
            if root.chars().count() >= 4 {
                return root.to_string();
            }
        }
    }
    t.to_string()
}

/// Lowercase, NFKC, strip diacritics (matches the FTS tokenizer's `remove_diacritics`).
pub fn normalize(s: &str) -> String {
    let lowered: String = s.nfkc().collect::<String>().to_lowercase();
    lowered
        .nfd()
        .filter(|c| !is_combining(*c))
        .collect::<String>()
        .nfc()
        .collect()
}

fn is_combining(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

const STOPWORDS: &[&str] = &[
    "a",
    "an",
    "the",
    "find",
    "show",
    "me",
    "my",
    "mine",
    "i",
    "it",
    "its",
    "was",
    "were",
    "is",
    "are",
    "be",
    "been",
    "that",
    "this",
    "these",
    "those",
    "which",
    "where",
    "what",
    "when",
    "who",
    "with",
    "without",
    "containing",
    "contains",
    "contain",
    "about",
    "related",
    "relating",
    "regarding",
    "to",
    "of",
    "for",
    "on",
    "at",
    "by",
    "and",
    "or",
    "file",
    "files",
    "document",
    "documents",
    "doc",
    "docs",
    "thing",
    "something",
    "some",
    "any",
    "all",
    "please",
    "search",
    "look",
    "looking",
    "get",
    "open",
    "did",
    "do",
    "does",
    "put",
    "had",
    "have",
    "has",
    "used",
    "use",
    "using",
    "think",
    "maybe",
    "probably",
    "perhaps",
    "might",
    "guess",
    "remember",
    "can",
    "you",
    "could",
    "would",
    "there",
    "one",
    "where's",
    "whats",
    "in",
    "from",
    "during",
    "named",
    "called",
    "mentioned",
    "mention",
    "mentions",
    "words",
    "word",
    "explaining",
    "explains",
    "explain",
    "showing",
    "shows",
    "show",
    "has",
    "having",
    "encountered",
    "got",
    "saw",
    "seen",
    "made",
    "wrote",
    "written",
    "kept",
    "tracked",
    "track",
    "tracking",
    "same",
    "like",
    "kind",
    "sort",
    "type",
    "version",
    "copy",
    "s",
    "re",
    "im",
    "i'm",
    "ive",
    "i've",
    "downloaded",
    "saved",
    "created",
    "modified",
    "edited",
    "changed",
    "updated",
    "opened",
    "last",
    "ago",
    "recent",
    "recently",
];

/// Words that, when present, mean the user is unsure: constraints become soft boosts.
const HEDGES: &[&str] = &[
    "think",
    "maybe",
    "probably",
    "perhaps",
    "might",
    "guess",
    "possibly",
    "or so",
    "not sure",
    "i believe",
];

/// (phrase, label, categories, extensions). Longest phrases are matched first.
fn type_vocab() -> Vec<(&'static str, &'static str, Vec<Category>, Vec<&'static str>)> {
    use Category::*;
    vec![
        ("slide deck", "presentation", vec![Presentation], vec![]),
        ("powerpoint", "presentation", vec![Presentation], vec![]),
        ("presentations", "presentation", vec![Presentation], vec![]),
        ("presentation", "presentation", vec![Presentation], vec![]),
        ("slides", "presentation", vec![Presentation], vec![]),
        ("deck", "presentation", vec![Presentation], vec![]),
        ("pptx", "PPTX", vec![], vec!["pptx", "ppt"]),
        ("ppt", "PPT", vec![], vec!["pptx", "ppt"]),
        ("spreadsheets", "spreadsheet", vec![Spreadsheet], vec![]),
        ("spreadsheet", "spreadsheet", vec![Spreadsheet], vec![]),
        (
            "excel",
            "spreadsheet",
            vec![],
            vec!["xlsx", "xlsm", "xls", "csv"],
        ),
        ("workbook", "spreadsheet", vec![Spreadsheet], vec![]),
        ("sheet", "spreadsheet", vec![Spreadsheet], vec![]),
        ("xlsx", "XLSX", vec![], vec!["xlsx", "xlsm", "xls"]),
        ("csv", "CSV", vec![], vec!["csv", "tsv"]),
        ("pdfs", "PDF", vec![], vec!["pdf"]),
        ("pdf", "PDF", vec![], vec!["pdf"]),
        (
            "word document",
            "Word document",
            vec![],
            vec!["docx", "doc"],
        ),
        ("word doc", "Word document", vec![], vec!["docx", "doc"]),
        ("docx", "Word document", vec![], vec!["docx", "doc"]),
        ("screenshots", "screenshot", vec![Image], vec![]),
        ("screenshot", "screenshot", vec![Image], vec![]),
        ("screen shot", "screenshot", vec![Image], vec![]),
        ("images", "image", vec![Image], vec![]),
        ("image", "image", vec![Image], vec![]),
        ("photos", "image", vec![Image], vec![]),
        ("photo", "image", vec![Image], vec![]),
        ("pictures", "image", vec![Image], vec![]),
        ("picture", "image", vec![Image], vec![]),
        ("pic", "image", vec![Image], vec![]),
        ("png", "PNG", vec![], vec!["png"]),
        ("jpg", "JPEG", vec![], vec!["jpg", "jpeg"]),
        ("jpeg", "JPEG", vec![], vec!["jpg", "jpeg"]),
        ("text file", "text file", vec![], vec!["txt", "md"]),
        ("txt", "text file", vec![], vec!["txt"]),
        ("markdown", "Markdown", vec![], vec!["md", "markdown"]),
        ("json", "JSON", vec![], vec!["json"]),
        ("xml", "XML", vec![], vec!["xml"]),
        ("html", "HTML", vec![], vec!["html", "htm"]),
        ("rtf", "RTF", vec![], vec!["rtf"]),
    ]
}

/// Words that are type-ish but also normal content ("notes", "deck", "sheet") only count as a
/// type constraint when they are not the only meaningful word.
const WEAK_TYPE_WORDS: &[&str] = &["deck", "sheet", "picture", "pic"];

const KNOWN_FOLDERS: &[&str] = &[
    "downloads",
    "download",
    "desktop",
    "documents",
    "pictures",
    "photos",
    "music",
    "videos",
    "onedrive",
    "dropbox",
    "google drive",
    "icloud",
    "screenshots",
];

fn synonyms() -> &'static [(&'static str, &'static [&'static str])] {
    &[
        ("resume", &["cv", "curriculum vitae"]),
        ("cv", &["resume"]),
        ("ml", &["machine learning"]),
        ("ai", &["artificial intelligence"]),
        ("nlp", &["natural language processing"]),
        ("aws", &["amazon web services", "amazon"]),
        ("gcp", &["google cloud"]),
        ("expenses", &["expense", "spending", "budget"]),
        ("expense", &["expenses", "spending"]),
        ("budget", &["expenses"]),
        ("invoice", &["bill", "receipt"]),
        ("receipt", &["invoice"]),
        ("error", &["exception", "traceback"]),
        ("exception", &["error", "traceback"]),
        ("bug", &["error", "issue"]),
        ("install", &["installation", "setup"]),
        ("installation", &["install", "setup"]),
        ("diagram", &["architecture", "chart"]),
        ("neural", &["deep learning"]),
        ("internship", &["intern"]),
        ("cybersecurity", &["security"]),
        ("encryption", &["cipher", "cryptography"]),
        ("photo", &["image"]),
        ("car", &["vehicle", "automobile"]),
        ("contract", &["agreement"]),
    ]
}

/// Parse `raw` relative to `now` in the user's local UTC offset.
pub fn parse(raw: &str, now: DateTime<Utc>, offset: FixedOffset) -> ParsedQuery {
    let mut q = ParsedQuery {
        raw: raw.to_string(),
        strict: true,
        ..Default::default()
    };
    let mut text = normalize(raw.trim());

    // 1. Quoted phrases.
    let mut phrases = vec![];
    let mut rest = String::new();
    let mut in_q = false;
    let mut cur = String::new();
    for ch in text.chars() {
        if ch == '"' || ch == '“' || ch == '”' {
            if in_q && !cur.trim().is_empty() {
                phrases.push(cur.trim().to_string());
            }
            cur.clear();
            in_q = !in_q;
            rest.push(' ');
        } else if in_q {
            cur.push(ch);
        } else {
            rest.push(ch);
        }
    }
    if in_q && !cur.trim().is_empty() {
        rest.push_str(&cur);
    }
    q.phrases = phrases;
    text = format!(
        " {} ",
        rest.split_whitespace().collect::<Vec<_>>().join(" ")
    );

    // 2. Hedging.
    if HEDGES.iter().any(|h| text.contains(&format!(" {h} "))) {
        q.strict = false;
    }

    // 3. Location ("in downloads", "saved in my desktop folder", "in the projects folder").
    for prep in ["saved in", "stored in", "inside", "in", "from", "under"] {
        loop {
            let pat = format!(" {prep} ");
            let Some(pos) = text.find(&pat) else { break };
            let after = &text[pos + pat.len()..];
            let mut words: Vec<&str> = after.split_whitespace().collect();
            let mut consumed = 0;
            while matches!(words.first(), Some(&"my") | Some(&"the") | Some(&"a")) {
                words.remove(0);
                consumed += 1;
            }
            let mut found = None;
            // "<name> folder" / "<name> directory"
            if words.len() >= 2 && matches!(words[1], "folder" | "directory" | "dir") {
                found = Some((words[0].to_string(), 2));
            } else if words.len() >= 2
                && KNOWN_FOLDERS.contains(&format!("{} {}", words[0], words[1]).as_str())
            {
                found = Some((format!("{} {}", words[0], words[1]), 2));
            } else if let Some(w) = words.first() {
                if KNOWN_FOLDERS.contains(w) {
                    let n = if words
                        .get(1)
                        .is_some_and(|x| matches!(*x, "folder" | "directory"))
                    {
                        2
                    } else {
                        1
                    };
                    found = Some((w.to_string(), n));
                }
            }
            match found {
                Some((name, n)) => {
                    q.location.push(name);
                    let taken: Vec<&str> = after.split_whitespace().take(consumed + n).collect();
                    let remove = format!("{pat}{} ", taken.join(" "));
                    text = text.replacen(&remove, " ", 1);
                }
                None => {
                    // Not a location; protect this occurrence and continue scanning after it.
                    let protected = format!(" {}\u{1} ", prep.replace(' ', "\u{1}"));
                    text = text.replacen(&pat, &protected, 1);
                }
            }
        }
    }
    text = text.replace('\u{1}', " ");
    text = format!(
        " {} ",
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    );

    if q.location.is_empty() && (text.contains(" downloaded ") || text.contains(" download ")) {
        q.location_hints.push("downloads".into());
    }
    if q.location.is_empty() && (text.contains(" screenshot ") || text.contains(" screenshots ")) {
        q.location_hints.push("screenshots".into());
    }

    // 4. Dates.
    let (date, t2) = extract_date(&text, now, offset);
    q.date = date;
    text = t2;

    // 5. File types (longest phrases first).
    let mut vocab = type_vocab();
    vocab.sort_by_key(|(p, ..)| std::cmp::Reverse(p.len()));
    let meaningful = text
        .split_whitespace()
        .filter(|w| !STOPWORDS.contains(w))
        .count();
    let mut tc = TypeConstraint::default();
    for (phrase, label, cats, exts) in vocab {
        let pat = format!(" {phrase} ");
        if text.contains(&pat) {
            if WEAK_TYPE_WORDS.contains(&phrase) && meaningful <= 1 {
                continue;
            }
            if phrase.starts_with("screen") {
                q.visual = true;
            }
            for c in cats {
                if !tc.categories.contains(&c) {
                    tc.categories.push(c);
                }
            }
            for e in exts {
                if !tc.extensions.iter().any(|x| x == e) {
                    tc.extensions.push(e.to_string());
                }
            }
            if tc.label.is_empty() {
                tc.label = label.to_string();
            }
            text = text.replace(&pat, " ");
        }
    }
    if !tc.is_empty() {
        q.file_type = Some(tc);
    }
    // "image containing a phone number", "screenshot showing an error" → visual/OCR intent
    if q.file_type
        .as_ref()
        .is_some_and(|t| t.categories.contains(&Category::Image))
    {
        q.visual = true;
    }

    // 6. Terms.
    let mut terms: Vec<String> = vec![];
    for w in text.split(|c: char| {
        c.is_whitespace()
            || (c.is_ascii_punctuation()
                && c != '_'
                && c != '-'
                && c != '.'
                && c != '+'
                && c != '#')
    }) {
        let w = w.trim_matches(|c: char| c == '.' || c == '-' || c == '\'');
        if w.is_empty() || STOPWORDS.contains(&w) {
            continue;
        }
        if w.chars().count() == 1 && !w.chars().all(|c| c.is_alphanumeric() && !c.is_ascii()) {
            continue;
        }
        if !terms.iter().any(|t| t == w) {
            terms.push(w.to_string());
        }
    }
    q.terms = terms;

    // 7. Expansion.
    let syn = synonyms();
    for t in &q.terms {
        if let Some((_, alts)) = syn.iter().find(|(k, _)| k == t) {
            for a in alts.iter() {
                if !q.terms.iter().any(|x| x == a) && !q.expansions.iter().any(|x| x == a) {
                    q.expansions.push(a.to_string());
                }
            }
        }
    }

    // 8. Intents.
    let raw_l = normalize(raw);
    let _ = &q.location_hints;
    if q.file_type.is_some() {
        q.intents.push(Intent::FileType);
    }
    if q.date.is_some() {
        q.intents.push(Intent::Date);
    }
    if !q.location.is_empty() {
        q.intents.push(Intent::Location);
    }
    if q.visual {
        q.intents.push(Intent::Visual);
    }
    let filenameish = q
        .terms
        .iter()
        .any(|t| t.contains('_') || (t.contains('.') && t.len() > 4) || has_camel(raw, t))
        || raw_l.contains("named")
        || raw_l.contains("called")
        || raw_l.contains("filename");
    if filenameish {
        q.intents.push(Intent::Filename);
    }
    if !q.phrases.is_empty()
        || raw_l.contains("contain")
        || raw_l.contains("mention")
        || raw_l.contains("words")
    {
        q.intents.push(Intent::Content);
    }
    if q.has_content() && !filenameish && !q.intents.contains(&Intent::Content) {
        q.intents.push(Intent::Topic);
    }

    let mut sem: Vec<String> = q.phrases.clone();
    sem.extend(q.terms.iter().cloned());
    q.semantic_text = sem.join(" ");
    q.normalized = {
        let mut parts = q.terms.clone();
        parts.extend(q.phrases.iter().map(|p| format!("\"{p}\"")));
        if let Some(t) = &q.file_type {
            parts.push(format!("type:{}", t.label));
        }
        if let Some(d) = &q.date {
            parts.push(format!("date:{}", d.label));
        }
        for l in &q.location {
            parts.push(format!("in:{l}"));
        }
        parts.join(" ")
    };
    q
}

fn has_camel(raw: &str, term: &str) -> bool {
    raw.split_whitespace().any(|w| {
        normalize(w) == term
            && w.chars().skip(1).any(|c| c.is_uppercase())
            && w.chars().any(|c| c.is_lowercase())
    })
}

const MONTHS: &[(&str, u32)] = &[
    ("january", 1),
    ("jan", 1),
    ("february", 2),
    ("feb", 2),
    ("march", 3),
    ("mar", 3),
    ("april", 4),
    ("apr", 4),
    ("may", 5),
    ("june", 6),
    ("jun", 6),
    ("july", 7),
    ("jul", 7),
    ("august", 8),
    ("aug", 8),
    ("september", 9),
    ("sept", 9),
    ("sep", 9),
    ("october", 10),
    ("oct", 10),
    ("november", 11),
    ("nov", 11),
    ("december", 12),
    ("dec", 12),
];

fn local_midnight(d: NaiveDate, offset: FixedOffset) -> i64 {
    offset
        .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .map(|x| x.timestamp())
        .unwrap_or(0)
}

fn month_start(y: i32, m: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, 1).unwrap()
}
fn next_month(y: i32, m: u32) -> NaiveDate {
    if m == 12 {
        month_start(y + 1, 1)
    } else {
        month_start(y, m + 1)
    }
}

/// Extract a date range; returns the range and the text with date words removed.
fn extract_date(
    text: &str,
    now: DateTime<Utc>,
    offset: FixedOffset,
) -> (Option<DateRange>, String) {
    let local = now.with_timezone(&offset);
    let today = local.date_naive();
    let mut field = DateField::Any;
    for (w, f) in [
        ("modified", DateField::Modified),
        ("edited", DateField::Modified),
        ("changed", DateField::Modified),
        ("updated", DateField::Modified),
        ("created", DateField::Created),
        ("made", DateField::Created),
        ("downloaded", DateField::Created),
        ("taken", DateField::Created),
    ] {
        if text.contains(&format!(" {w} ")) {
            field = f;
            break;
        }
    }
    let day = |d: NaiveDate| local_midnight(d, offset);
    let mk = |from: Option<NaiveDate>, to: Option<NaiveDate>, label: &str| DateRange {
        from: from.map(day),
        to: to.map(day),
        field,
        label: label.to_string(),
    };

    let mut t = text.to_string();
    let take = |t: &mut String, phrase: &str| -> bool {
        let pat = format!(" {phrase} ");
        if t.contains(&pat) {
            *t = t.replacen(&pat, " ", 1);
            true
        } else {
            false
        }
    };

    // Fixed phrases.
    let weekday = today.weekday().num_days_from_monday() as i64;
    let week_start = today - Duration::days(weekday);
    let fixed: Vec<(&str, DateRange)> = vec![
        (
            "today",
            mk(Some(today), Some(today + Duration::days(1)), "today"),
        ),
        (
            "yesterday",
            mk(Some(today - Duration::days(1)), Some(today), "yesterday"),
        ),
        (
            "this week",
            mk(
                Some(week_start),
                Some(today + Duration::days(1)),
                "this week",
            ),
        ),
        (
            "last week",
            mk(
                Some(week_start - Duration::days(7)),
                Some(week_start),
                "last week",
            ),
        ),
        (
            "past week",
            mk(
                Some(today - Duration::days(7)),
                Some(today + Duration::days(1)),
                "past week",
            ),
        ),
        (
            "this month",
            mk(
                Some(month_start(today.year(), today.month())),
                Some(today + Duration::days(1)),
                "this month",
            ),
        ),
        ("last month", {
            let (y, m) = if today.month() == 1 {
                (today.year() - 1, 12)
            } else {
                (today.year(), today.month() - 1)
            };
            mk(
                Some(month_start(y, m)),
                Some(month_start(today.year(), today.month())),
                "last month",
            )
        }),
        (
            "past month",
            mk(
                Some(today - Duration::days(30)),
                Some(today + Duration::days(1)),
                "past month",
            ),
        ),
        (
            "this year",
            mk(
                Some(month_start(today.year(), 1)),
                Some(today + Duration::days(1)),
                "this year",
            ),
        ),
        (
            "last year",
            mk(
                Some(month_start(today.year() - 1, 1)),
                Some(month_start(today.year(), 1)),
                "last year",
            ),
        ),
        (
            "recently",
            mk(Some(today - Duration::days(30)), None, "recently"),
        ),
        (
            "recent",
            mk(Some(today - Duration::days(30)), None, "recent"),
        ),
    ];
    for (phrase, range) in fixed {
        for prefix in ["from ", "in ", "during ", "since ", ""] {
            if take(&mut t, &format!("{prefix}{phrase}")) {
                return (Some(range), t);
            }
        }
    }

    // "last N days|weeks|months", "N days ago", "past N days".
    let words: Vec<String> = t.split_whitespace().map(String::from).collect();
    for i in 0..words.len() {
        let w = words[i].as_str();
        let num = |s: &str| -> Option<i64> {
            s.parse().ok().or_else(|| {
                [
                    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
                    "eleven", "twelve",
                ]
                .iter()
                .position(|x| *x == s)
                .map(|p| p as i64 + 1)
            })
        };
        let unit_days = |u: &str| -> Option<i64> {
            match u.trim_end_matches('s') {
                "day" => Some(1),
                "week" => Some(7),
                "month" => Some(30),
                "year" => Some(365),
                _ => None,
            }
        };
        if (w == "last" || w == "past") && i + 2 < words.len() + 1 {
            if let (Some(n), Some(u)) = (
                words.get(i + 1).and_then(|s| num(s)),
                words.get(i + 2).and_then(|s| unit_days(s)),
            ) {
                let label = format!("{} {} {}", w, words[i + 1], words[i + 2]);
                let range = mk(
                    Some(today - Duration::days(n * u)),
                    Some(today + Duration::days(1)),
                    &label,
                );
                let mut rest = words.clone();
                rest.drain(i..i + 3);
                return (Some(range), format!(" {} ", rest.join(" ")));
            }
        }
        if let (Some(n), Some(u)) = (num(w), words.get(i + 1).and_then(|s| unit_days(s))) {
            if words.get(i + 2).map(|s| s == "ago").unwrap_or(false) {
                let label = format!("{} {} ago", w, words[i + 1]);
                let center = today - Duration::days(n * u);
                let slack = (n * u / 4).max(1);
                let range = mk(
                    Some(center - Duration::days(slack)),
                    Some(center + Duration::days(slack + 1)),
                    &label,
                );
                let mut rest = words.clone();
                rest.drain(i..i + 3);
                return (Some(range), format!(" {} ", rest.join(" ")));
            }
        }
    }

    // Month names, optional year: "in october", "october 2025", "from oct".
    for i in 0..words.len() {
        let Some(&(_, m)) = MONTHS.iter().find(|(n, _)| *n == words[i]) else {
            continue;
        };
        let prev = if i > 0 { words[i - 1].as_str() } else { "" };
        let year = words
            .get(i + 1)
            .and_then(|y| y.parse::<i32>().ok())
            .filter(|y| (1970..=2100).contains(y));
        // Ambiguous short words ("may", "mar") need a preposition or a year.
        let ambiguous = matches!(
            words[i].as_str(),
            "may"
                | "mar"
                | "jun"
                | "jul"
                | "dec"
                | "oct"
                | "sep"
                | "aug"
                | "jan"
                | "feb"
                | "apr"
                | "nov"
        );
        let has_prep = matches!(
            prev,
            "in" | "from" | "during" | "since" | "of" | "before" | "after"
        );
        if ambiguous && !has_prep && year.is_none() {
            continue;
        }
        let y = year.unwrap_or_else(|| {
            if m > today.month() {
                today.year() - 1
            } else {
                today.year()
            }
        });
        let label = match year {
            Some(y) => format!("{} {y}", words[i]),
            None => words[i].clone(),
        };
        let (from, to) = match prev {
            "since" | "after" => (Some(month_start(y, m)), None),
            "before" => (None, Some(month_start(y, m))),
            _ => (Some(month_start(y, m)), Some(next_month(y, m))),
        };
        let mut rest = words.clone();
        let end = if year.is_some() { i + 2 } else { i + 1 };
        let start = if has_prep { i - 1 } else { i };
        rest.drain(start..end);
        return (Some(mk(from, to, &label)), format!(" {} ", rest.join(" ")));
    }

    // Years only with a preposition: "from 2024", "in 2023", "since 2022", "before 2020".
    for i in 1..words.len() {
        let Ok(y) = words[i].parse::<i32>() else {
            continue;
        };
        if !(1970..=2100).contains(&y) {
            continue;
        }
        let prev = words[i - 1].as_str();
        let (from, to) = match prev {
            "in" | "from" | "during" | "of" => {
                (Some(month_start(y, 1)), Some(month_start(y + 1, 1)))
            }
            "since" | "after" => (Some(month_start(y, 1)), None),
            "before" => (None, Some(month_start(y, 1))),
            _ => continue,
        };
        let mut rest = words.clone();
        rest.drain(i - 1..=i);
        return (
            Some(mk(from, to, &format!("{prev} {y}"))),
            format!(" {} ", rest.join(" ")),
        );
    }

    (None, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        // Saturday 2026-11-28 12:00 UTC
        Utc.with_ymd_and_hms(2026, 11, 28, 12, 0, 0).unwrap()
    }
    fn p(s: &str) -> ParsedQuery {
        parse(s, now(), FixedOffset::east_opt(0).unwrap())
    }
    fn ymd(y: i32, m: u32, d: u32) -> i64 {
        Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).unwrap().timestamp()
    }

    #[test]
    fn pdf_about_ml() {
        let q = p("PDF about machine learning");
        assert_eq!(q.terms, vec!["machine", "learning"]);
        assert_eq!(q.file_type.unwrap().extensions, vec!["pdf"]);
        assert!(q.strict);
    }

    #[test]
    fn excel_from_october() {
        let q = p("Excel files from October");
        assert!(q.terms.is_empty(), "{:?}", q.terms);
        let d = q.date.unwrap();
        assert_eq!(d.from, Some(ymd(2026, 10, 1)));
        assert_eq!(d.to, Some(ymd(2026, 11, 1)));
        assert!(q
            .file_type
            .unwrap()
            .extensions
            .contains(&"xlsx".to_string()));
    }

    #[test]
    fn month_in_future_means_last_year() {
        let q = p("budget from december");
        assert_eq!(q.date.unwrap().from, Some(ymd(2025, 12, 1)));
        assert_eq!(q.terms, vec!["budget"]);
    }

    #[test]
    fn location_downloads() {
        let q = p("Files about AWS saved in Downloads");
        assert_eq!(q.location, vec!["downloads"]);
        assert_eq!(q.terms, vec!["aws"]);
        assert!(q.expansions.contains(&"amazon".to_string()));
    }

    #[test]
    fn last_week_and_modified() {
        let q = p("Documents modified last week");
        let d = q.date.unwrap();
        assert_eq!(d.field, DateField::Modified);
        // Week of Mon 2026-11-23 → last week starts Mon 2026-11-16
        assert_eq!(d.from, Some(ymd(2026, 11, 16)));
        assert_eq!(d.to, Some(ymd(2026, 11, 23)));
        assert!(q.terms.is_empty());
    }

    #[test]
    fn hedged_type_is_soft() {
        let q = p("I think it was a PDF about invoices");
        assert!(!q.strict);
        assert_eq!(q.terms, vec!["invoices"]);
    }

    #[test]
    fn screenshot_python_error() {
        let q = p("Find the screenshot of the Python error I encountered last week");
        assert!(q.visual);
        assert_eq!(q.terms, vec!["python", "error"]);
        assert!(q.date.is_some());
    }

    #[test]
    fn quoted_phrase() {
        let q = p("file containing \"quarterly revenue forecast\"");
        assert_eq!(q.phrases, vec!["quarterly revenue forecast"]);
        assert!(q.intents.contains(&Intent::Content));
    }

    #[test]
    fn filename_intent() {
        let q = p("AWS_Cloud_Architecture");
        assert!(q.intents.contains(&Intent::Filename));
    }

    #[test]
    fn last_n_days_and_ago() {
        let q = p("notes from last 3 days");
        assert_eq!(q.date.as_ref().unwrap().from, Some(ymd(2026, 11, 25)));
        let q = p("contract 2 weeks ago");
        assert!(q.date.is_some());
        assert_eq!(q.terms, vec!["contract"]);
    }

    #[test]
    fn may_is_not_a_month_without_context() {
        let q = p("may the force be with you");
        assert!(q.date.is_none());
        let q = p("photos from may");
        assert!(q.date.is_some());
    }

    #[test]
    fn year_with_preposition_only() {
        assert!(p("budget 2024").date.is_none());
        assert_eq!(
            p("taxes from 2024").date.unwrap().from,
            Some(ymd(2024, 1, 1))
        );
    }

    #[test]
    fn stems() {
        assert_eq!(light_stem("prediction"), "predict");
        assert_eq!(light_stem("installation"), "install");
        assert_eq!(light_stem("notes"), "notes");
        assert_eq!(light_stem("policies"), "polic");
    }

    #[test]
    fn notes_is_content_not_type() {
        let q = p("kubernets notes");
        assert!(q.file_type.is_none());
        assert_eq!(q.terms, vec!["kubernets", "notes"]);
    }

    #[test]
    fn diacritics_normalized() {
        assert_eq!(normalize("Résumé CAFÉ"), "resume cafe");
    }

    #[test]
    fn timezone_shifts_day_boundaries() {
        let ist = FixedOffset::east_opt(5 * 3600 + 1800).unwrap();
        let q = parse("today", now(), ist);
        let d = q.date.unwrap();
        // Midnight 2026-11-28 IST == 2026-11-27T18:30Z
        assert_eq!(d.from, Some(ymd(2026, 11, 27) + 18 * 3600 + 1800));
    }
}
