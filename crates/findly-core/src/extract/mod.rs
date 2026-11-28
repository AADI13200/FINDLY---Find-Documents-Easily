//! Modular content extraction.
//!
//! Every extractor implements [`Extractor`]. The [`Registry`] picks one by extension.
//! Adding a format = one new struct + one `register` call; the indexer never changes.
//!
//! Safety rules every extractor follows:
//! - Read-only: files are opened for reading only, never written, moved or executed.
//! - Bounded: byte/entry/cell limits guard against zip bombs and pathological files.
//! - Isolated: panics inside third-party parsers are caught and turned into errors.
//! - No scripts/macros are evaluated; only static text is read.

use crate::error::{FindlyError, Result};
use serde_json::{Map, Value};
use std::path::Path;
use std::sync::Arc;

pub mod image;
pub mod office;
pub mod pdf;
pub mod text;

/// Bump when extraction output changes so files get re-extracted on next scan.
pub const EXTRACTOR_VERSION: i64 = 1;

/// Max bytes of text kept per file (after extraction). ~8 MB of text is far beyond any useful search window.
pub const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
/// Max decompressed bytes read from any single archive member (DOCX/PPTX/XLSX are zips).
pub const MAX_ZIP_ENTRY_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentSource {
    Content,
    Ocr,
    Structure,
}

impl SegmentSource {
    pub fn as_str(self) -> &'static str {
        match self {
            SegmentSource::Content => "content",
            SegmentSource::Ocr => "ocr",
            SegmentSource::Structure => "structure",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Segment {
    pub source: SegmentSource,
    /// Human-readable position: "page 3", "slide 2: Title", "sheet Budget".
    pub locator: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct Extracted {
    pub segments: Vec<Segment>,
    pub metadata: Map<String, Value>,
    /// Non-fatal problems (e.g. "no text layer"). Shown to users; never contains file content.
    pub warnings: Vec<String>,
}

impl Extracted {
    pub fn push(
        &mut self,
        source: SegmentSource,
        locator: Option<String>,
        text: impl Into<String>,
    ) {
        let text = text.into();
        if !text.trim().is_empty() {
            self.segments.push(Segment {
                source,
                locator,
                text,
            });
        }
    }
    pub fn total_text_len(&self) -> usize {
        self.segments.iter().map(|s| s.text.len()).sum()
    }
}

pub struct ExtractContext<'a> {
    pub max_bytes: u64,
    pub ocr: Option<&'a dyn OcrEngine>,
}

pub trait Extractor: Send + Sync {
    fn name(&self) -> &'static str;
    fn extensions(&self) -> &'static [&'static str];
    fn extract(&self, path: &Path, ctx: &ExtractContext<'_>) -> Result<Extracted>;
}

/// OCR is a pluggable engine so we can swap Tesseract for an ONNX OCR model later.
pub trait OcrEngine: Send + Sync {
    fn name(&self) -> &str;
    fn available(&self) -> bool;
    fn recognize(&self, path: &Path) -> Result<String>;
}

#[derive(Clone)]
pub struct Registry {
    extractors: Vec<Arc<dyn Extractor>>,
}

impl Default for Registry {
    fn default() -> Self {
        let mut r = Registry { extractors: vec![] };
        r.register(Arc::new(text::PlainText));
        r.register(Arc::new(text::Rtf));
        r.register(Arc::new(text::Html));
        r.register(Arc::new(text::Json));
        r.register(Arc::new(text::Xml));
        r.register(Arc::new(text::Csv));
        r.register(Arc::new(office::Docx));
        r.register(Arc::new(office::Pptx));
        r.register(Arc::new(office::Xlsx));
        r.register(Arc::new(pdf::Pdf));
        r.register(Arc::new(image::Image));
        r
    }
}

impl Registry {
    pub fn register(&mut self, e: Arc<dyn Extractor>) {
        self.extractors.push(e);
    }
    pub fn for_extension(&self, ext: &str) -> Option<Arc<dyn Extractor>> {
        self.extractors
            .iter()
            .find(|e| e.extensions().contains(&ext))
            .cloned()
    }
    pub fn supported_extensions(&self) -> Vec<&'static str> {
        self.extractors
            .iter()
            .flat_map(|e| e.extensions().iter().copied())
            .collect()
    }

    /// Run the matching extractor with panic isolation.
    pub fn extract(
        &self,
        path: &Path,
        ext: &str,
        ctx: &ExtractContext<'_>,
    ) -> Option<Result<Extracted>> {
        let ex = self.for_extension(ext)?;
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ex.extract(path, ctx)));
        Some(match res {
            Ok(r) => r.map(|mut e| {
                truncate_total(&mut e);
                e
            }),
            Err(_) => Err(FindlyError::Extraction(format!(
                "{} parser crashed on this file (it may be corrupted)",
                ex.name()
            ))),
        })
    }
}

fn truncate_total(e: &mut Extracted) {
    let mut budget = MAX_TEXT_BYTES;
    let mut cut = false;
    e.segments.retain_mut(|s| {
        if budget == 0 {
            cut = true;
            return false;
        }
        if s.text.len() > budget {
            let mut i = budget;
            while !s.text.is_char_boundary(i) {
                i -= 1;
            }
            s.text.truncate(i);
            cut = true;
        }
        budget = budget.saturating_sub(s.text.len());
        true
    });
    if cut {
        e.warnings
            .push("Very large text content; only the first part was indexed.".into());
    }
}

/// Read at most `limit` bytes from a zip member.
pub(crate) fn read_zip_entry<R: std::io::Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<Option<String>> {
    use std::io::Read;
    let entry = match zip.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(FindlyError::Extraction(format!("invalid archive: {e}"))),
    };
    let mut buf = Vec::new();
    entry.take(MAX_ZIP_ENTRY_BYTES).read_to_end(&mut buf)?;
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

pub(crate) fn open_zip(path: &Path) -> Result<zip::ZipArchive<std::io::BufReader<std::fs::File>>> {
    let f = std::fs::File::open(path)?;
    zip::ZipArchive::new(std::io::BufReader::new(f))
        .map_err(|e| FindlyError::Extraction(format!("not a valid Office file: {e}")))
}
