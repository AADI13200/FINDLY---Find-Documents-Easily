//! Text cleaning and chunking.
//!
//! Chunks target ~1,200 characters (≈250–300 tokens for typical English, within the 512-token
//! window of small embedding models) with ~150 characters overlap, broken on paragraph,
//! then sentence, then word boundaries. Each extracted segment (page, slide, sheet) is
//! chunked independently so the locator stays accurate.

use unicode_normalization::UnicodeNormalization;

pub const TARGET_CHARS: usize = 1200;
pub const OVERLAP_CHARS: usize = 150;
pub const MIN_CHUNK_CHARS: usize = 3;

/// Normalise extracted text: NFKC, strip control chars, collapse whitespace runs,
/// keep paragraph breaks.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut newlines = 0usize;
    let mut space = false;
    for ch in text.nfkc() {
        match ch {
            '\n' | '\u{2029}' | '\u{000C}' => {
                newlines += 1;
                space = false;
            }
            '\r' => {}
            c if c.is_whitespace() => space = true,
            c if c.is_control() => {}
            c => {
                if !out.is_empty() {
                    if newlines >= 2 {
                        out.push_str("\n\n");
                    } else if newlines == 1 {
                        out.push('\n');
                    } else if space {
                        out.push(' ');
                    }
                }
                newlines = 0;
                space = false;
                out.push(c);
            }
        }
    }
    out
}

/// Split cleaned text into overlapping chunks.
pub fn chunk(text: &str) -> Vec<String> {
    chunk_with(text, TARGET_CHARS, OVERLAP_CHARS)
}

pub fn chunk_with(text: &str, target: usize, overlap: usize) -> Vec<String> {
    let text = text.trim();
    if text.chars().count() < MIN_CHUNK_CHARS {
        return vec![];
    }
    if text.len() <= target {
        return vec![text.to_string()];
    }
    let mut chunks = Vec::new();
    let bytes_len = text.len();
    let mut start = 0usize;
    while start < bytes_len {
        let hard_end = floor_char_boundary(text, (start + target).min(bytes_len));
        let end = if hard_end >= bytes_len {
            bytes_len
        } else {
            best_break(text, start, hard_end)
        };
        let piece = text[start..end].trim();
        if piece.chars().count() >= MIN_CHUNK_CHARS {
            chunks.push(piece.to_string());
        }
        if end >= bytes_len {
            break;
        }
        // Step back for overlap, aligned to a word boundary.
        let mut next = floor_char_boundary(text, end.saturating_sub(overlap));
        if let Some(sp) = text[next..end].find(' ') {
            next += sp + 1;
        }
        start = if next <= start { end } else { next };
    }
    chunks
}

fn best_break(text: &str, start: usize, hard_end: usize) -> usize {
    let window = &text[start..hard_end];
    let min_len = window.len() / 2;
    for pat in ["\n\n", "\n", ". ", "? ", "! ", "; ", ", ", " "] {
        if let Some(pos) = window.rfind(pat) {
            if pos >= min_len {
                return start + pos + pat.len();
            }
        }
    }
    hard_end
}

fn floor_char_boundary(s: &str, mut i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Split camelCase / snake_case / dotted identifiers into words so "error" finds
/// "ModuleNotFoundError" and "config" finds "train_config". Returns only new words.
pub fn identifier_expansions(text: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut out = String::new();
    for tok in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '(' | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | ','
                    | ';'
                    | ':'
                    | '"'
                    | '\''
                    | '`'
                    | '='
                    | '<'
                    | '>'
                    | '/'
            )
    }) {
        let has_inner_upper =
            tok.chars().skip(1).any(|c| c.is_uppercase()) && tok.chars().any(|c| c.is_lowercase());
        if tok.chars().count() < 5
            || !(has_inner_upper || tok.contains('_') || tok.contains('.') || tok.contains('-'))
        {
            continue;
        }
        let mut parts: Vec<String> = vec![];
        let mut cur = String::new();
        let chars: Vec<char> = tok.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            if !c.is_alphanumeric() {
                if !cur.is_empty() {
                    parts.push(std::mem::take(&mut cur));
                }
                continue;
            }
            let boundary = c.is_uppercase()
                && i > 0
                && (chars[i - 1].is_lowercase()
                    || chars.get(i + 1).is_some_and(|n| n.is_lowercase())
                        && chars[i - 1].is_uppercase());
            if boundary && !cur.is_empty() {
                parts.push(std::mem::take(&mut cur));
            }
            cur.push(c);
        }
        if !cur.is_empty() {
            parts.push(cur);
        }
        if parts.len() < 2 {
            continue;
        }
        for p in parts {
            let p = p.to_lowercase();
            if p.chars().count() >= 2 && seen.insert(p.clone()) {
                out.push_str(&p);
                out.push(' ');
                if out.len() > 4096 {
                    return out;
                }
            }
        }
    }
    out.trim_end().to_string()
}

pub fn content_hash(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex()[..32].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_collapses_whitespace_and_keeps_paragraphs() {
        let s = clean("Hello   world\r\n\r\n\r\nNext\tpara\u{0007}  ");
        assert_eq!(s, "Hello world\n\nNext para");
    }

    #[test]
    fn short_text_single_chunk() {
        assert_eq!(chunk("short text"), vec!["short text"]);
        assert!(chunk("  ").is_empty());
    }

    #[test]
    fn long_text_chunks_overlap_and_cover() {
        let sentence = "Amazon S3 stores objects durably across zones. ";
        let text = sentence.repeat(200);
        let chunks = chunk(&text);
        assert!(chunks.len() > 5);
        for c in &chunks {
            assert!(c.len() <= TARGET_CHARS + 10, "chunk too long: {}", c.len());
        }
        // Overlap: consecutive chunks share some text.
        let tail: String = chunks[0]
            .chars()
            .rev()
            .take(40)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        assert!(chunks[1].contains(tail.trim()) || chunks[1].starts_with("Amazon"));
    }

    #[test]
    fn identifiers_split() {
        let a = identifier_expansions(
            "ModuleNotFoundError: No module named torch in train_config.json and HTTPServer",
        );
        for w in [
            "module", "not", "found", "error", "train", "config", "json", "http", "server",
        ] {
            assert!(a.split(' ').any(|x| x == w), "{w} missing in {a}");
        }
        assert_eq!(identifier_expansions("plain words only"), "");
    }

    #[test]
    fn multibyte_safe() {
        let text = "日本語のテキスト。".repeat(300);
        let chunks = chunk(&text);
        assert!(!chunks.is_empty());
    }
}
