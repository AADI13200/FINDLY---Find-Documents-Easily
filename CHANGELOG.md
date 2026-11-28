# Changelog

## 0.1.0 (unreleased): first preview

**Search**
- Hybrid ranking: BM25, term coverage, fuzzy filename/path matching, file type, dates, location, recency and feedback, plus optional on-device semantic similarity (multilingual-e5-small, ONNX).
- Deterministic query understanding: file types, natural-language dates (timezone-aware), folders ("in Downloads"), exact phrases, hedged constraints ("I think it was a PDF"), synonyms, light stemming, and typo correction from your own files' vocabulary.
- "Why this file was found" explanations built from real signals, with highlighted snippets and page/slide/sheet locations.
- When strict filters return nothing, they are relaxed automatically, with a notice.

**Indexing**
- Supports PDF, DOCX, PPTX, XLSX/XLS/ODS, CSV, TXT, Markdown, RTF, HTML, JSON, XML and code files; image OCR (Tesseract) and EXIF; metadata-only indexing for every other file.
- Incremental: content hashing, change detection, live folder watching, deleted-file removal, duplicate detection, a persistent queue that survives restarts, retries with backoff, and pause/resume/cancel.
- Exclusions by extension, name or path; size limit; Low/Balanced/High intensity.

**App**
- Desktop app (Tauri 2) with a keyboard-first UI, light/dark/system themes, preview panel, starred files, categories, indexing dashboard, settings and privacy screen.
- Global shortcut and quick-search window.

**Known limitations**
- Scanned PDFs without a text layer are not OCR'd yet.
- The semantic model's quality and calibration are not yet validated in the benchmark.
- Windows is the first target. macOS and Linux builds are possible from source but not distributed.
