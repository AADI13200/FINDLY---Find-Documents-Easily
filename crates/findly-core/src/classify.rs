//! File classification by extension.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Document,
    Spreadsheet,
    Presentation,
    Image,
    Code,
    Data,
    Archive,
    Audio,
    Video,
    Other,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Document => "document",
            Category::Spreadsheet => "spreadsheet",
            Category::Presentation => "presentation",
            Category::Image => "image",
            Category::Code => "code",
            Category::Data => "data",
            Category::Archive => "archive",
            Category::Audio => "audio",
            Category::Video => "video",
            Category::Other => "other",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "document" => Category::Document,
            "spreadsheet" => Category::Spreadsheet,
            "presentation" => Category::Presentation,
            "image" => Category::Image,
            "code" => Category::Code,
            "data" => Category::Data,
            "archive" => Category::Archive,
            "audio" => Category::Audio,
            "video" => Category::Video,
            "other" => Category::Other,
            _ => return None,
        })
    }
}

pub fn categorize(ext: &str) -> Category {
    match ext {
        "pdf" | "docx" | "doc" | "txt" | "md" | "markdown" | "rtf" | "odt" | "pages" | "tex" => {
            Category::Document
        }
        "xlsx" | "xlsm" | "xls" | "csv" | "tsv" | "ods" | "numbers" => Category::Spreadsheet,
        "pptx" | "ppt" | "odp" | "key" => Category::Presentation,
        "jpg" | "jpeg" | "png" | "webp" | "bmp" | "gif" | "tif" | "tiff" | "heic" | "svg" => {
            Category::Image
        }
        "json" | "xml" | "yaml" | "yml" | "toml" | "ini" | "sql" => Category::Data,
        "html" | "htm" | "css" | "js" | "ts" | "tsx" | "jsx" | "py" | "rs" | "java" | "c"
        | "cpp" | "h" | "cs" | "go" | "rb" | "php" | "sh" | "ps1" | "ipynb" | "kt" | "swift" => {
            Category::Code
        }
        "zip" | "rar" | "7z" | "tar" | "gz" => Category::Archive,
        "mp3" | "wav" | "flac" | "m4a" | "ogg" => Category::Audio,
        "mp4" | "mov" | "mkv" | "avi" | "webm" => Category::Video,
        _ => Category::Other,
    }
}

pub fn extension_of(filename: &str) -> String {
    std::path::Path::new(filename)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifies() {
        assert_eq!(categorize("pdf"), Category::Document);
        assert_eq!(categorize("xlsx"), Category::Spreadsheet);
        assert_eq!(categorize("pptx"), Category::Presentation);
        assert_eq!(categorize("png"), Category::Image);
        assert_eq!(categorize("weird"), Category::Other);
        assert_eq!(extension_of("Report.Final.PDF"), "pdf");
        assert_eq!(extension_of("Makefile"), "");
    }
}
