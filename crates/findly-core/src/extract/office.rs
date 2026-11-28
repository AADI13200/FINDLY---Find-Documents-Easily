//! Office Open XML: DOCX, PPTX, XLSX. Macros (vbaProject.bin) are never read.

use super::text::xml_text;
use super::{open_zip, read_zip_entry, ExtractContext, Extracted, Extractor, SegmentSource};
use crate::error::{FindlyError, Result};
use std::path::Path;

fn core_props(
    zip: &mut zip::ZipArchive<std::io::BufReader<std::fs::File>>,
    e: &mut Extracted,
) -> Result<()> {
    if let Some(xml) = read_zip_entry(zip, "docProps/core.xml")? {
        for (tag, key) in [
            ("dc:title", "title"),
            ("dc:creator", "author"),
            ("dc:subject", "subject"),
            ("cp:keywords", "keywords"),
            ("dcterms:created", "created"),
        ] {
            if let Some(v) = simple_tag(&xml, tag) {
                if !v.trim().is_empty() {
                    e.metadata.insert(key.into(), v.trim().into());
                }
            }
        }
    }
    Ok(())
}

fn simple_tag(xml: &str, tag: &str) -> Option<String> {
    let open = xml.find(&format!("<{tag}"))?;
    let gt = open + xml[open..].find('>')?;
    if xml[..gt].ends_with('/') {
        return None;
    }
    let close = gt + xml[gt..].find(&format!("</{tag}>"))?;
    Some(super::text::decode_entities(&xml[gt + 1..close]))
}

pub struct Docx;
impl Extractor for Docx {
    fn name(&self) -> &'static str {
        "docx"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["docx", "docm", "dotx"]
    }
    fn extract(&self, path: &Path, _ctx: &ExtractContext<'_>) -> Result<Extracted> {
        let mut zip = open_zip(path)?;
        let mut e = Extracted::default();
        core_props(&mut zip, &mut e)?;
        let doc = read_zip_entry(&mut zip, "word/document.xml")?
            .ok_or_else(|| FindlyError::Extraction("missing word/document.xml".into()))?;
        if let Some(t) = e
            .metadata
            .get("title")
            .and_then(|v| v.as_str())
            .map(String::from)
        {
            e.push(SegmentSource::Structure, Some("title".into()), t);
        }
        e.push(SegmentSource::Content, None, xml_text(&doc, Some(b"w:p")));
        // Headers, footers, footnotes, comments.
        let names: Vec<String> = zip.file_names().map(String::from).collect();
        for n in names.iter().filter(|n| {
            n.starts_with("word/header")
                || n.starts_with("word/footer")
                || *n == "word/footnotes.xml"
                || *n == "word/comments.xml"
        }) {
            if let Some(x) = read_zip_entry(&mut zip, n)? {
                e.push(
                    SegmentSource::Content,
                    Some("notes".into()),
                    xml_text(&x, Some(b"w:p")),
                );
            }
        }
        Ok(e)
    }
}

pub struct Pptx;
impl Extractor for Pptx {
    fn name(&self) -> &'static str {
        "pptx"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["pptx", "pptm", "potx"]
    }
    fn extract(&self, path: &Path, _ctx: &ExtractContext<'_>) -> Result<Extracted> {
        let mut zip = open_zip(path)?;
        let mut e = Extracted::default();
        core_props(&mut zip, &mut e)?;
        let mut slides: Vec<(u32, String)> = zip
            .file_names()
            .filter_map(|n| {
                let num = n
                    .strip_prefix("ppt/slides/slide")?
                    .strip_suffix(".xml")?
                    .parse()
                    .ok()?;
                Some((num, n.to_string()))
            })
            .collect();
        slides.sort();
        let mut titles = vec![];
        for (num, name) in &slides {
            let Some(xml) = read_zip_entry(&mut zip, name)? else {
                continue;
            };
            let title = slide_title(&xml);
            let body = xml_text(&xml, Some(b"a:p"));
            let loc = match &title {
                Some(t) => {
                    titles.push(t.clone());
                    format!("slide {num}: {t}")
                }
                None => format!("slide {num}"),
            };
            e.push(SegmentSource::Content, Some(loc.clone()), body);
            let notes = format!("ppt/notesSlides/notesSlide{num}.xml");
            if let Some(nx) = read_zip_entry(&mut zip, &notes)? {
                e.push(
                    SegmentSource::Content,
                    Some(format!("{loc} (notes)")),
                    xml_text(&nx, Some(b"a:p")),
                );
            }
        }
        e.metadata.insert("slides".into(), slides.len().into());
        if !titles.is_empty() {
            e.push(
                SegmentSource::Structure,
                Some("slide titles".into()),
                titles.join("\n"),
            );
            e.metadata.insert(
                "slide_titles".into(),
                titles.into_iter().take(100).collect::<Vec<_>>().into(),
            );
        }
        Ok(e)
    }
}

/// The text of the shape whose placeholder type is title/ctrTitle.
fn slide_title(xml: &str) -> Option<String> {
    let mut search = 0;
    while let Some(p) = xml[search..]
        .find("<p:sp>")
        .or_else(|| xml[search..].find("<p:sp "))
    {
        let start = search + p;
        let end = start + xml[start..].find("</p:sp>")?;
        let shape = &xml[start..end];
        if shape.contains("type=\"title\"") || shape.contains("type=\"ctrTitle\"") {
            let t = xml_text(&format!("<r>{shape}</p:sp></r>"), Some(b"a:p"));
            let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
            return if t.is_empty() { None } else { Some(t) };
        }
        search = end;
    }
    None
}

pub struct Xlsx;
impl Extractor for Xlsx {
    fn name(&self) -> &'static str {
        "xlsx"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["xlsx", "xlsm", "xls", "ods"]
    }
    fn extract(&self, path: &Path, _ctx: &ExtractContext<'_>) -> Result<Extracted> {
        use calamine::{open_workbook_auto, Data, Reader};
        const MAX_CELLS: usize = 200_000;
        let mut wb = open_workbook_auto(path)
            .map_err(|e| FindlyError::Extraction(format!("spreadsheet: {e}")))?;
        let mut e = Extracted::default();
        let names = wb.sheet_names().to_vec();
        e.metadata.insert("sheets".into(), names.clone().into());
        e.push(
            SegmentSource::Structure,
            Some("sheets".into()),
            format!("Sheets: {}", names.join(", ")),
        );
        let mut cells = 0usize;
        for name in names {
            let Ok(range) = wb.worksheet_range(&name) else {
                e.warnings.push("A sheet could not be read.".into());
                continue;
            };
            let mut rows = range.rows();
            let mut text = String::new();
            if let Some(header) = rows.next() {
                let cols: Vec<String> = header
                    .iter()
                    .map(cell_str)
                    .filter(|s| !s.is_empty())
                    .collect();
                if !cols.is_empty() {
                    e.push(
                        SegmentSource::Structure,
                        Some(format!("sheet {name}")),
                        format!("Sheet {name} columns: {}", cols.join(", ")),
                    );
                    text.push_str(&cols.join(" | "));
                    text.push('\n');
                }
            }
            for row in rows {
                let vals: Vec<String> = row
                    .iter()
                    .filter(|c| !matches!(c, Data::Empty))
                    .map(cell_str)
                    .filter(|s| !s.is_empty())
                    .collect();
                cells += vals.len();
                if !vals.is_empty() {
                    text.push_str(&vals.join(" | "));
                    text.push('\n');
                }
                if cells > MAX_CELLS {
                    e.warnings.push(
                        "Spreadsheet is very large; only the first 200,000 cells were indexed."
                            .into(),
                    );
                    break;
                }
            }
            e.push(SegmentSource::Content, Some(format!("sheet {name}")), text);
            if cells > MAX_CELLS {
                break;
            }
        }
        Ok(e)
    }
}

fn cell_str(c: &calamine::Data) -> String {
    use calamine::Data;
    match c {
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{}", *f as i64)
            } else {
                format!("{f}")
            }
        }
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(d) => d
            .as_datetime()
            .map(|x| x.format("%Y-%m-%d").to_string())
            .unwrap_or_default(),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        _ => String::new(),
    }
}
