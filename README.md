# FINDLY

**Find anything. Remember nothing.**

FINDLY is a local-first, privacy-focused desktop app that finds files by what you *remember* about them: what was inside, what kind of file it was, roughly when, or where you saved it. Indexing, OCR and search all run on your computer. Nothing is uploaded.

```
"Find the screenshot of the Python error"            → screenshot_python_error.png   (OCR text: "ModuleNotFoundError")
"PDF containing my AWS architecture diagram"         → AWS_Cloud_Architecture.pdf    (PDF filter + content on page 1)
"spreadsheets from the past month"                   → Monthly_Expenses_2026.xlsx    (type + date filters)
"kubernets notes"                                    → kubernetes_notes.html         (typo corrected from your own vocabulary)
"I think it was a PDF about the hosting invoice"     → invoice_hosting_october.pdf   ("I think" → PDF is a soft preference)
```

![FINDLY search results with explanations](docs/screenshots/search-ocr.png)

## Status

Version **0.1.0**, pre-release. Here is what has and hasn't been verified, so nobody is surprised:

| Area | State |
|---|---|
| Rust engine: scanning, incremental indexing, extraction (PDF, DOCX, PPTX, XLSX/XLS/ODS, CSV, TXT/MD, RTF, HTML, JSON, XML, code), OCR, chunking, SQLite + FTS5, hybrid ranking, explanations | Implemented. **48 automated tests pass** (37 unit + 11 integration) on Linux. |
| Retrieval quality | Measured on a 40-query benchmark: MRR **0.99**, Recall@10 **1.00** (keyword mode). See [docs/EVALUATION.md](docs/EVALUATION.md) for caveats. |
| Scale | Measured at 20,000 files on a 2-core VM: query p50 **12 ms**, p95 **22 ms**; unchanged rescan **0.6 s**. |
| Semantic search (ONNX, multilingual-e5-small) | Implemented and **exercised end to end with a stand-in ONNX model**. The real model could not be downloaded in the build environment, so its quality and similarity calibration are **not yet validated**. See [Release checklist](docs/RELEASE.md). |
| Desktop app (Tauri 2 + React) | Builds and runs (tested on Linux under Xvfb: search, preview, settings, dark mode, global shortcut + quick window). **Not yet built or run on Windows.** CI is set up to do that. |
| Windows installer, updater, code signing | Configured (NSIS/MSI, updater plugin, release workflow). Needs signing certificates, an updater key, and a first CI run. |
| Website | Static site in `apps/web`, ready for Cloudflare Pages or Vercel. |

## Repository layout

```
crates/findly-core      Rust engine: database, indexer, extractors, OCR, embeddings, query parser, ranking, search
crates/findly-cli       `findly` CLI: index, search, status, eval, bench-scale, serve (dev bridge)
apps/desktop            Tauri 2 desktop app (src-tauri/ = Rust shell, src/ = React + TypeScript + Tailwind + shadcn/ui)
apps/web                Product website (static HTML/CSS)
eval/                   Benchmark corpus generator, 40 labelled queries, measured results
docs/                   Architecture, ranking design, evaluation, privacy, security, release process, screenshots
.github/workflows       CI (tests, lint, build, benchmark) and release (Windows installers)
```

## Quick start (development)

Prerequisites: Rust stable (1.80+), Node 20+, and for the desktop app the [Tauri prerequisites](https://tauri.app/start/prerequisites/) (WebView2 on Windows). Tesseract is optional, for OCR.

```bash
# Engine tests
cargo test -p findly-core

# Try the engine from the command line
cargo run --release -p findly-cli -- --data ./.findly index ~/Documents
cargo run --release -p findly-cli -- --data ./.findly search "pdf about machine learning" --why

# Desktop app
cd apps/desktop
npm install
npm run tauri dev
```

**UI development in a browser, against the real engine:**

```bash
FINDLY_DEV_TOKEN=dev123 cargo run -p findly-cli -- --data ./.findly serve   # localhost-only bridge on :7357
cd apps/desktop && FINDLY_DEV_TOKEN=dev123 npm run dev                       # http://localhost:5173
```

**Semantic search (optional):** build with the default `semantic` feature (the desktop app does this). Make the ONNX Runtime library available, either next to the executable (`onnxruntime.dll`) or via `ORT_DYLIB_PATH`. Then install the model from *Settings → AI models*.

## Evaluate ranking changes

```bash
python3 eval/generate_corpus.py                 # needs python-docx python-pptx openpyxl reportlab pillow
cargo run --release -p findly-cli -- eval --report eval/results_lexical.json
cargo run --release -p findly-cli -- bench-scale --files 20000
```

Every ranking change should be justified by these numbers. See [docs/RANKING.md](docs/RANKING.md).

## Documentation

- [Architecture](docs/ARCHITECTURE.md), including how future cloud features fit without touching the local core
- [Ranking design](docs/RANKING.md)
- [Evaluation & benchmarks](docs/EVALUATION.md)
- [Install guide](docs/INSTALL.md)
- [Release checklist](docs/RELEASE.md)
- [Privacy](docs/PRIVACY.md) · [Security policy](SECURITY.md) · [Changelog](CHANGELOG.md)

## License

Apache-2.0. See [LICENSE](LICENSE).
