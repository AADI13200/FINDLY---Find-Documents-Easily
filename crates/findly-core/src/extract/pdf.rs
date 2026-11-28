//! PDF text extraction (text layer). Scanned PDFs without a text layer are reported as such.
//! JavaScript, forms actions and embedded files are never evaluated.

use super::{ExtractContext, Extracted, Extractor, SegmentSource};
use crate::error::{FindlyError, Result};
use std::path::Path;

pub struct Pdf;

impl Extractor for Pdf {
    fn name(&self) -> &'static str {
        "pdf"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["pdf"]
    }
    fn extract(&self, path: &Path, ctx: &ExtractContext<'_>) -> Result<Extracted> {
        let meta = std::fs::metadata(path)?;
        if meta.len() > ctx.max_bytes {
            return Err(FindlyError::Extraction(
                "PDF exceeds the configured size limit".into(),
            ));
        }
        let bytes = std::fs::read(path)?;
        if !bytes.starts_with(b"%PDF")
            && !bytes[..bytes.len().min(1024)]
                .windows(4)
                .any(|w| w == b"%PDF")
        {
            return Err(FindlyError::Extraction("not a valid PDF".into()));
        }
        let pages = pdf_extract::extract_text_from_mem_by_pages(&bytes).map_err(|e| {
            FindlyError::Extraction(format!(
                "PDF could not be parsed ({})",
                short(&e.to_string())
            ))
        })?;
        let mut e = Extracted::default();
        e.metadata.insert("pages".into(), pages.len().into());
        for (i, p) in pages.into_iter().enumerate() {
            e.push(SegmentSource::Content, Some(format!("page {}", i + 1)), p);
        }
        if e.total_text_len() < 20 {
            e.warnings.push("This PDF has no text layer (it may be scanned). Only its name and details are searchable.".into());
        }
        Ok(e)
    }
}

fn short(s: &str) -> String {
    s.chars().take(80).collect()
}
