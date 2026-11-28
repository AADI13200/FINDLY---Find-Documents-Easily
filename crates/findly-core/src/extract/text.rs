//! Plain-text-like formats: TXT/MD/code, RTF, HTML, JSON, XML, CSV.

use super::{ExtractContext, Extracted, Extractor, SegmentSource};
use crate::error::{FindlyError, Result};
use quick_xml::events::Event;
use std::io::Read;
use std::path::Path;

/// Read up to `max` bytes and decode (UTF-8 / UTF-16 BOM aware, lossy).
pub fn read_text(path: &Path, max: u64) -> Result<String> {
    let f = std::fs::File::open(path)?;
    let mut buf = Vec::new();
    f.take(max).read_to_end(&mut buf)?;
    Ok(decode(&buf))
}

pub fn decode(buf: &[u8]) -> String {
    if buf.starts_with(&[0xFF, 0xFE]) || buf.starts_with(&[0xFE, 0xFF]) {
        let le = buf[0] == 0xFF;
        let units: Vec<u16> = buf[2..]
            .chunks_exact(2)
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let b = buf.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(buf);
    String::from_utf8_lossy(b).into_owned()
}

fn looks_binary(s: &str) -> bool {
    let sample: Vec<char> = s.chars().take(4096).collect();
    if sample.is_empty() {
        return false;
    }
    let bad = sample
        .iter()
        .filter(|c| **c == '\u{FFFD}' || (c.is_control() && !c.is_whitespace()))
        .count();
    bad * 10 > sample.len()
}

pub struct PlainText;
impl Extractor for PlainText {
    fn name(&self) -> &'static str {
        "text"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &[
            "txt", "md", "markdown", "log", "tex", "py", "rs", "js", "ts", "tsx", "jsx", "java",
            "c", "cpp", "h", "cs", "go", "rb", "php", "sh", "ps1", "css", "yaml", "yml", "toml",
            "ini", "sql", "kt", "swift",
        ]
    }
    fn extract(&self, path: &Path, ctx: &ExtractContext<'_>) -> Result<Extracted> {
        let s = read_text(path, ctx.max_bytes)?;
        if looks_binary(&s) {
            return Err(FindlyError::Extraction(
                "file looks binary, not text".into(),
            ));
        }
        let mut e = Extracted::default();
        // Markdown: the first heading is a useful title.
        if let Some(h) = s.lines().find(|l| l.starts_with("# ")) {
            e.metadata
                .insert("title".into(), h.trim_start_matches("# ").trim().into());
        }
        e.push(SegmentSource::Content, None, s);
        Ok(e)
    }
}

pub struct Rtf;
impl Extractor for Rtf {
    fn name(&self) -> &'static str {
        "rtf"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["rtf"]
    }
    fn extract(&self, path: &Path, ctx: &ExtractContext<'_>) -> Result<Extracted> {
        let raw = read_text(path, ctx.max_bytes)?;
        if !raw.trim_start().starts_with("{\\rtf") {
            return Err(FindlyError::Extraction("not an RTF file".into()));
        }
        let mut e = Extracted::default();
        e.push(SegmentSource::Content, None, strip_rtf(&raw));
        Ok(e)
    }
}

/// Minimal RTF to text: drops control words and destination groups (fonts, colors, pictures).
pub fn strip_rtf(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    // Stack of "skip" flags per group.
    let mut skip_stack: Vec<bool> = vec![false];
    let skip_destinations = [
        "fonttbl",
        "colortbl",
        "stylesheet",
        "info",
        "pict",
        "object",
        "header",
        "footer",
        "listtable",
        "listoverridetable",
        "rsidtbl",
        "generator",
        "themedata",
        "datastore",
    ];
    while i < chars.len() {
        let skipping = *skip_stack.last().unwrap_or(&false);
        match chars[i] {
            '{' => {
                skip_stack.push(skipping);
                i += 1;
                // "{\*\dest" ignorable destinations.
                if i + 1 < chars.len() && chars[i] == '\\' && chars[i + 1] == '*' {
                    *skip_stack.last_mut().unwrap() = true;
                }
            }
            '}' => {
                if skip_stack.len() > 1 {
                    skip_stack.pop();
                }
                i += 1;
            }
            '\\' => {
                i += 1;
                if i >= chars.len() {
                    break;
                }
                let c = chars[i];
                if c == '\\' || c == '{' || c == '}' {
                    if !skipping {
                        out.push(c);
                    }
                    i += 1;
                } else if c == '\'' {
                    // \'hh hex escape (Windows-1252 assumed)
                    let hex: String = chars.iter().skip(i + 1).take(2).collect();
                    if let Ok(b) = u8::from_str_radix(&hex, 16) {
                        if !skipping {
                            out.push(b as char);
                        }
                    }
                    i += 3;
                } else if c.is_ascii_alphabetic() {
                    let start = i;
                    while i < chars.len() && chars[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word: String = chars[start..i].iter().collect();
                    let nstart = i;
                    if i < chars.len() && (chars[i] == '-' || chars[i].is_ascii_digit()) {
                        i += 1;
                        while i < chars.len() && chars[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let num: String = chars[nstart..i].iter().collect();
                    if i < chars.len() && chars[i] == ' ' {
                        i += 1;
                    }
                    if skip_destinations.contains(&word.as_str()) {
                        *skip_stack.last_mut().unwrap() = true;
                    } else if !skipping {
                        match word.as_str() {
                            "par" | "line" | "sect" | "page" => out.push('\n'),
                            "tab" | "cell" => out.push('\t'),
                            "row" => out.push('\n'),
                            "u" => {
                                if let Ok(n) = num.parse::<i32>() {
                                    let cp = if n < 0 { n + 65536 } else { n } as u32;
                                    if let Some(ch) = char::from_u32(cp) {
                                        out.push(ch);
                                    }
                                    // skip the fallback char
                                    if i < chars.len()
                                        && chars[i] != '\\'
                                        && chars[i] != '{'
                                        && chars[i] != '}'
                                    {
                                        i += 1;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                } else {
                    i += 1; // control symbol like \~ or \-
                }
            }
            '\r' | '\n' => i += 1,
            c => {
                if !skipping {
                    out.push(c);
                }
                i += 1;
            }
        }
    }
    out
}

pub struct Html;
impl Extractor for Html {
    fn name(&self) -> &'static str {
        "html"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["html", "htm", "xhtml"]
    }
    fn extract(&self, path: &Path, ctx: &ExtractContext<'_>) -> Result<Extracted> {
        let raw = read_text(path, ctx.max_bytes)?;
        let (title, body) = html_to_text(&raw);
        let mut e = Extracted::default();
        if let Some(t) = title {
            e.metadata.insert("title".into(), t.clone().into());
            e.push(SegmentSource::Structure, Some("title".into()), t);
        }
        e.push(SegmentSource::Content, None, body);
        Ok(e)
    }
}

/// Tolerant HTML → text. Script/style/noscript/template contents are dropped (never executed).
pub fn html_to_text(html: &str) -> (Option<String>, String) {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() / 2);
    let mut title = None;
    let bytes = html.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let rest = &lower[i..];
            let mut skipped = false;
            for tag in ["script", "style", "noscript", "template", "svg"] {
                if rest.starts_with(&format!("<{tag}")) {
                    let close = format!("</{tag}");
                    i = match lower[i..].find(&close) {
                        Some(p) => i + p + close.len(),
                        None => bytes.len(),
                    };
                    skipped = true;
                    break;
                }
            }
            if skipped {
                continue;
            }
            if rest.starts_with("<title") {
                if let (Some(s), Some(eidx)) = (rest.find('>'), rest.find("</title")) {
                    if s < eidx {
                        title = Some(decode_entities(html[i + s + 1..i + eidx].trim()));
                    }
                }
            }
            let block = [
                "<p", "<br", "<div", "<li", "<tr", "<h1", "<h2", "<h3", "<h4", "<td", "</p",
                "</div", "<section", "<article",
            ]
            .iter()
            .any(|t| rest.starts_with(t));
            match lower[i..].find('>') {
                Some(p) => i += p + 1,
                None => break,
            }
            out.push(if block { '\n' } else { ' ' });
        } else {
            let next = lower[i..].find('<').map(|p| i + p).unwrap_or(bytes.len());
            out.push_str(&decode_entities(&html[i..next]));
            i = next;
        }
    }
    (title, out)
}

pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        if let Some(end) = rest[..rest.len().min(12)].find(';') {
            let ent = &rest[1..end];
            let rep = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16)
                    .ok()
                    .and_then(char::from_u32),
                e if e.starts_with('#') => e[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(c) = rep {
                out.push(c);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

pub struct Json;
impl Extractor for Json {
    fn name(&self) -> &'static str {
        "json"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["json", "ipynb", "geojson"]
    }
    fn extract(&self, path: &Path, ctx: &ExtractContext<'_>) -> Result<Extracted> {
        let raw = read_text(path, ctx.max_bytes)?;
        let mut e = Extracted::default();
        match serde_json::from_str::<serde_json::Value>(&raw) {
            Ok(v) => {
                let mut keys = std::collections::BTreeSet::new();
                let mut text = String::new();
                flatten_json(&v, &mut keys, &mut text, 0);
                if !keys.is_empty() {
                    let k: Vec<_> = keys.into_iter().take(200).collect();
                    e.push(
                        SegmentSource::Structure,
                        Some("keys".into()),
                        format!("Keys: {}", k.join(", ")),
                    );
                }
                e.push(SegmentSource::Content, None, text);
            }
            Err(_) => {
                e.warnings
                    .push("Invalid JSON; indexed as plain text.".into());
                e.push(SegmentSource::Content, None, raw);
            }
        }
        Ok(e)
    }
}

fn flatten_json(
    v: &serde_json::Value,
    keys: &mut std::collections::BTreeSet<String>,
    out: &mut String,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    match v {
        serde_json::Value::Object(m) => {
            for (k, val) in m {
                if keys.len() < 1000 {
                    keys.insert(k.clone());
                }
                flatten_json(val, keys, out, depth + 1);
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| flatten_json(x, keys, out, depth + 1)),
        serde_json::Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        serde_json::Value::Number(n) => {
            out.push_str(&n.to_string());
            out.push(' ');
        }
        _ => {}
    }
}

pub struct Xml;
impl Extractor for Xml {
    fn name(&self) -> &'static str {
        "xml"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["xml", "svg", "plist", "rss", "atom"]
    }
    fn extract(&self, path: &Path, ctx: &ExtractContext<'_>) -> Result<Extracted> {
        let raw = read_text(path, ctx.max_bytes)?;
        let mut e = Extracted::default();
        e.push(SegmentSource::Content, None, xml_text(&raw, None));
        Ok(e)
    }
}

/// Collect text nodes from XML. If `para_tag` is given (e.g. "w:p"), a newline is emitted after each.
/// DTDs/entities are not expanded (no XXE / billion-laughs).
pub fn xml_text(xml: &str, para_tag: Option<&[u8]>) -> String {
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut out = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Text(t)) => {
                if let Ok(s) = t.decode() {
                    out.push_str(&decode_entities(&s));
                }
            }
            Ok(Event::CData(t)) => out.push_str(&String::from_utf8_lossy(&t)),
            Ok(Event::GeneralRef(r)) => {
                let name = String::from_utf8_lossy(&r);
                out.push_str(&decode_entities(&format!("&{name};")));
            }
            Ok(Event::End(end)) => {
                let n = end.name();
                if para_tag.map(|p| n.as_ref() == p).unwrap_or(true) {
                    out.push('\n');
                }
            }
            Ok(Event::Empty(el)) => {
                let n = el.name();
                if n.as_ref() == b"w:tab" || n.as_ref() == b"a:tab" {
                    out.push('\t');
                } else if n.as_ref() == b"w:br" || n.as_ref() == b"a:br" {
                    out.push('\n');
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

pub struct Csv;
impl Extractor for Csv {
    fn name(&self) -> &'static str {
        "csv"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["csv", "tsv"]
    }
    fn extract(&self, path: &Path, ctx: &ExtractContext<'_>) -> Result<Extracted> {
        let raw = read_text(path, ctx.max_bytes)?;
        let first = raw.lines().next().unwrap_or("");
        let delim = b",;\t|"
            .iter()
            .copied()
            .max_by_key(|d| first.bytes().filter(|b| b == d).count())
            .unwrap_or(b',');
        let mut rdr = csv::ReaderBuilder::new()
            .delimiter(delim)
            .flexible(true)
            .has_headers(true)
            .from_reader(raw.as_bytes());
        let mut e = Extracted::default();
        let headers: Vec<String> = rdr
            .headers()
            .map(|h| h.iter().map(|s| s.trim().to_string()).collect())
            .unwrap_or_default();
        if !headers.is_empty() {
            e.push(
                SegmentSource::Structure,
                Some("columns".into()),
                format!("Columns: {}", headers.join(", ")),
            );
        }
        let mut body = String::new();
        let mut rows = 0usize;
        for rec in rdr.records().flatten() {
            rows += 1;
            if rows <= 50_000 {
                body.push_str(
                    &rec.iter()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" | "),
                );
                body.push('\n');
            }
        }
        e.metadata.insert("columns".into(), headers.into());
        e.metadata.insert("rows".into(), rows.into());
        e.push(SegmentSource::Content, None, body);
        Ok(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtf_basic() {
        let rtf = r"{\rtf1\ansi{\fonttbl{\f0 Arial;}}\f0\fs24 Hello \b AES\b0  vs RSA\par Caf\'e9 \u8364?}";
        let t = strip_rtf(rtf);
        assert!(t.contains("Hello AES vs RSA"), "{t}");
        assert!(t.contains("Café"));
        assert!(t.contains("€"), "{t:?}");
        assert!(!t.contains("Arial"));
    }

    #[test]
    fn html_drops_scripts() {
        let (title, body) = html_to_text("<html><head><title>Cloud &amp; Security</title><script>alert('x')</script></head><body><p>Hello&nbsp;world</p><style>p{}</style></body></html>");
        assert_eq!(title.as_deref(), Some("Cloud & Security"));
        assert!(body.contains("Hello world"));
        assert!(!body.contains("alert"));
        assert!(!body.contains("p{}"));
    }

    #[test]
    fn xml_does_not_expand_external_entities() {
        let xml = r#"<?xml version="1.0"?><!DOCTYPE x [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><x>&xxe; safe</x>"#;
        let t = xml_text(xml, None);
        assert!(!t.contains("root:"));
        assert!(t.contains("safe"));
    }

    #[test]
    fn utf16_decode() {
        let mut b = vec![0xFF, 0xFE];
        for u in "héllo".encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode(&b), "héllo");
    }
}
