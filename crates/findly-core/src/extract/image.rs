//! Images: dimensions, EXIF metadata and OCR text.

use super::{ExtractContext, Extracted, Extractor, OcrEngine, SegmentSource};
use crate::error::{FindlyError, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Images above this many pixels are not OCR'd (memory / time guard).
const MAX_OCR_PIXELS: u64 = 40_000_000;

pub struct Image;

impl Extractor for Image {
    fn name(&self) -> &'static str {
        "image"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["jpg", "jpeg", "png", "webp", "bmp", "gif", "tif", "tiff"]
    }
    fn extract(&self, path: &Path, ctx: &ExtractContext<'_>) -> Result<Extracted> {
        let mut e = Extracted::default();
        let size = imagesize::size(path)
            .map_err(|err| FindlyError::Extraction(format!("not a readable image ({err})")))?;
        e.metadata.insert("width".into(), size.width.into());
        e.metadata.insert("height".into(), size.height.into());
        read_exif(path, &mut e);

        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if name.contains("screenshot") || name.contains("screen shot") || name.starts_with("scr_") {
            e.metadata.insert("kind".into(), "screenshot".into());
        }

        let pixels = size.width as u64 * size.height as u64;
        match ctx.ocr {
            Some(ocr)
                if ocr.available()
                    && pixels <= MAX_OCR_PIXELS
                    && size.width >= 16
                    && size.height >= 16 =>
            {
                match ocr.recognize(path) {
                    Ok(text) => {
                        let words = text
                            .split_whitespace()
                            .filter(|w| w.chars().any(char::is_alphanumeric))
                            .count();
                        e.metadata.insert("ocr_words".into(), words.into());
                        if words > 0 {
                            e.push(SegmentSource::Ocr, Some("image text (OCR)".into()), text);
                        }
                    }
                    Err(err) => e
                        .warnings
                        .push(format!("OCR failed: {}", err.user_message())),
                }
            }
            Some(ocr) if !ocr.available() => e
                .warnings
                .push("OCR engine not installed; image text not indexed.".into()),
            Some(_) => e.warnings.push("Image too large or small for OCR.".into()),
            None => {}
        }
        Ok(e)
    }
}

fn read_exif(path: &Path, e: &mut Extracted) {
    let Ok(file) = std::fs::File::open(path) else {
        return;
    };
    let mut r = std::io::BufReader::new(file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut r) else {
        return;
    };
    for (tag, key) in [
        (exif::Tag::DateTimeOriginal, "taken_at"),
        (exif::Tag::Model, "camera"),
        (exif::Tag::Software, "software"),
    ] {
        if let Some(f) = exif.get_field(tag, exif::In::PRIMARY) {
            let v = f
                .display_value()
                .to_string()
                .trim_matches('"')
                .trim()
                .to_string();
            if !v.is_empty() {
                e.metadata.insert(key.into(), v.into());
            }
        }
    }
    // GPS is deliberately not stored: it is sensitive and not needed for retrieval.
}

/// Tesseract via its CLI. Arguments are passed directly (no shell), with a timeout.
pub struct TesseractCli {
    binary: Option<PathBuf>,
    languages: String,
    timeout: Duration,
}

impl TesseractCli {
    pub fn new(explicit: Option<&str>, languages: &str) -> Self {
        let binary = explicit
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(find_tesseract);
        let languages: String = languages
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '_')
            .collect();
        Self {
            binary,
            languages: if languages.is_empty() {
                "eng".into()
            } else {
                languages
            },
            timeout: Duration::from_secs(60),
        }
    }
    pub fn binary(&self) -> Option<&Path> {
        self.binary.as_deref()
    }
}

fn find_tesseract() -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        "tesseract.exe"
    } else {
        "tesseract"
    };
    // 1. Bundled next to the application executable (Windows installer ships it here).
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            for cand in [dir.join("tesseract").join(exe), dir.join(exe)] {
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    // 2. Common install locations.
    #[cfg(windows)]
    for p in [
        r"C:\Program Files\Tesseract-OCR\tesseract.exe",
        r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe",
    ] {
        if Path::new(p).is_file() {
            return Some(PathBuf::from(p));
        }
    }
    // 3. PATH.
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(exe))
        .find(|p| p.is_file())
}

impl OcrEngine for TesseractCli {
    fn name(&self) -> &str {
        "tesseract"
    }
    fn available(&self) -> bool {
        self.binary.is_some()
    }
    fn recognize(&self, path: &Path) -> Result<String> {
        let bin = self
            .binary
            .as_ref()
            .ok_or_else(|| FindlyError::Extraction("OCR engine not installed".into()))?;
        let mut cmd = Command::new(bin);
        // Bundled builds keep language data next to the binary.
        if let Some(td) = bin
            .parent()
            .map(|d| d.join("tessdata"))
            .filter(|d| d.is_dir())
        {
            cmd.env("TESSDATA_PREFIX", td);
        }
        cmd.arg(path)
            .arg("stdout")
            .arg("-l")
            .arg(&self.languages)
            .arg("--psm")
            .arg("3")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn()?;
        let mut stdout = child.stdout.take().expect("piped");
        let reader = std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = Vec::new();
            let _ = (&mut stdout).take(4 * 1024 * 1024).read_to_end(&mut buf);
            buf
        });
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                let out = reader.join().unwrap_or_default();
                if !status.success() {
                    return Err(FindlyError::Extraction(
                        "OCR engine could not read this image".into(),
                    ));
                }
                return Ok(String::from_utf8_lossy(&out).into_owned());
            }
            if start.elapsed() > self.timeout {
                let _ = child.kill();
                let _ = child.wait();
                return Err(FindlyError::Extraction("OCR timed out".into()));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}
