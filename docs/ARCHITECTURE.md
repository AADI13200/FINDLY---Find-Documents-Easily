# FINDLY architecture

## Goals that shape the design

1. **Local-first and private.** All processing happens on-device. The only network code is user-initiated model download (`download` feature) and the Tauri updater.
2. **Never touch user files.** Files are opened read-only, and nothing in a file is ever executed. The index is a disposable cache.
3. **Fast on ordinary laptops.** SQLite + FTS5, an int8 in-memory vector index, bounded memory per file, and background workers with throttling.
4. **Truthful results.** Ranking signals are explicit, and every explanation shown maps to a signal that actually fired.
5. **Replaceable parts.** Extractors, the OCR engine, the embedder and the vector index all sit behind traits.

## Components

```
┌──────────────────────── Desktop app (Tauri 2) ────────────────────────┐
│ React UI (main window, quick window)                                  │
│   │  IPC: findly_call(cmd, args) · open_file(id) · reveal_file(id)    │
│   ▼                                                                   │
│ src-tauri: commands, global shortcut, single instance, updater       │
└───────────────┬───────────────────────────────────────────────────────┘
                │ findly_core::api::dispatch (typed, deny_unknown_fields)
┌───────────────▼──────────────── findly-core ──────────────────────────┐
│ Engine ── scan thread ── worker pool (N by intensity) ── watcher      │
│   │            │                 │                                    │
│   │      Scanner ─► upsert ─► jobs table (persistent queue)           │
│   │                              │                                    │
│   │      Worker: hash ─► unchanged? ─► duplicate? ─► Registry.extract │
│   │              ─► clean ─► chunk ─► write chunks (+aux) in a tx     │
│   │      Worker 0 when idle: embed_pending (batches of 32)            │
│   │                                                                   │
│   └─ search(): query::parse ─► search::search ─► rank ─► explain      │
│                                                                       │
│ SQLite (WAL): folders, files, chunks, chunks_fts, names_fts (trigram),│
│               embeddings (by content hash), jobs, history, feedback   │
└───────────────────────────────────────────────────────────────────────┘
```

### Crate map (`crates/findly-core/src`)

| Module | Responsibility |
|---|---|
| `db/` | Connection setup (WAL, foreign keys, busy timeout), ordered migrations, integrity check with quarantine-and-rebuild recovery, typed repository functions |
| `paths.rs` | App data dir resolution (`FINDLY_DATA_DIR` → platform dir), folder validation (absolute, no NUL, not a drive root, canonicalised), containment checks |
| `classify.rs` | Extension → category |
| `extract/` | `Extractor` trait + `Registry`; text, RTF, HTML, JSON, XML, CSV, DOCX, PPTX, XLSX/XLS/ODS, PDF, images (EXIF + OCR). Panic isolation, zip-entry and total text limits |
| `chunk.rs` | Unicode cleaning, ~1,200-char chunks with ~150-char overlap on paragraph/sentence/word boundaries, identifier splitting (`ModuleNotFoundError` → module not found error) |
| `indexer.rs` | Scan, upsert, change detection, hashing, duplicate copy, processing, embedding backlog |
| `engine.rs` | Threads, pause/resume/cancel, watcher (debounced), progress events, search cache, model loading, admin operations |
| `query.rs` | Query normalisation, phrases, hedging, location, dates (timezone-aware), file types, intents, synonyms, light stemming |
| `search.rs` | Candidate retrieval (BM25, trigram filename, vector, metadata), filters, signals, explanations, snippets |
| `rank.rs` | `RankingConfig`, weighting, confidence, fuzzy filename scoring |
| `embed/` | Model catalogue, `Embedder` trait, ONNX implementation, download with SHA-256 verification, int8 `VectorIndex` |
| `api.rs` | Command surface shared by Tauri and the CLI dev bridge |

## Data model

The schema lives in `db/migrations/0001_init.sql`. Key decisions:

- **`files.canonical_path` is unique.** Folders cannot overlap: adding a parent merges child folders, and adding a child of an indexed folder is rejected.
- **`chunks.content_hash` keys `embeddings`.** Identical text, whether in unchanged files after a rename or in duplicate files, is embedded exactly once. Orphaned vectors are garbage-collected.
- **`chunks.aux`** holds split identifiers. It is indexed by FTS but never displayed.
- **`chunks_fts`** is an external-content FTS5 table (`unicode61 remove_diacritics 2`) kept in sync by triggers. **`chunks_vocab`** (fts5vocab) powers typo correction and document-frequency pruning.
- **`names_fts`** is a trigram FTS5 table over filename and relative path, used for substring and fuzzy filename retrieval.
- **`jobs`** is the persistent work queue. On startup, `running` jobs are reset to `pending`, so progress survives crashes and restarts.
- Migrations are append-only and run in a transaction guarded by `PRAGMA user_version`.

## Indexing lifecycle

1. **Add folder.** The path is validated and canonicalised, the folder is registered and watched, and a scan is queued.
2. **Scan.** A recursive walk that does not follow symlinks by default, skips hidden and default-excluded directories, user exclusions and Office lock/temp files. Each file is upserted in batches of 500 inside `IMMEDIATE` transactions. If size and mtime are unchanged and the file is settled, only `seen_generation` is bumped. Otherwise a job is queued, newest files first. Files not seen in a complete scan are deleted.
3. **Process (worker).** Steps in order:
   - Re-stat the file and enforce the size limit (over-limit files are indexed as metadata only).
   - Hash it with BLAKE3. If the hash and extractor version are unchanged, keep the existing chunks and vectors.
   - If an identical file is already indexed, copy its chunks.
   - Otherwise extract, clean, chunk and write in one transaction.
   - Classify errors: I/O and lock errors retry with exponential backoff (3 attempts); permission errors and corrupt files are recorded and not retried. Corrupt files remain findable by metadata.
4. **Embed.** When the queue is empty, worker 0 embeds distinct chunk texts that lack a vector for the active model, in batches of 32.
5. **Watch.** File-system events are debounced (1.5 s) and applied as single-file upserts or deletions. New directories trigger a folder rescan, which is cheap because unchanged files are skipped.

**Concurrency:** each thread has its own SQLite connection, writes use `BEGIN IMMEDIATE` so WAL snapshot conflicts cannot fail scans, and the busy timeout is 10 s. Worker count comes from the intensity setting (Low = 1 worker plus a pause between files; Balanced = half the cores, at most 4; High = cores − 1).

## Search pipeline

See [RANKING.md](RANKING.md) for the scoring design. In summary:

```
parse ─► spelling correction (fts5vocab, Damerau-Levenshtein ≤ 1–2)
      ─► candidates:
           BM25 over chunks (top-k inside FTS, then join + filters; near-universal terms pruned)
           trigram filename/path index (substring + fuzzy trigram overlap)
           vector index top-300 (if a model is active)
           metadata-only listing (queries with only constraints)
      ─► per-file signals ─► weighted score + confidence ─► reasons ─► snippets (top N only)
      ─► if strict constraints returned nothing: retry with constraints as soft boosts, and say so
```

The UI first runs a fast keyword pass, then a semantic pass that replaces the results when it completes. Results are cached per index version, and any index write invalidates the cache.

## Security model

- **Trust boundary: the webview is untrusted.** It can only call `findly_call`, whose arguments are validated by `serde(deny_unknown_fields)` structs, plus OS actions that take a **file id**, never a path. `authorized_path()` resolves the id, checks that the file lies inside its registered folder and re-canonicalises it before opening or revealing. The Tauri capability file grants no filesystem or shell permissions to the webview.
- **CSP** allows `script-src 'self'` only. Document content is rendered as text nodes (snippets are structured `{text, highlight}` parts), never as HTML.
- **Parsers:** read-only access; bounded reads (zip entries ≤ 64 MB, total text ≤ 8 MB, ≤ 200k spreadsheet cells, configurable file size limit); panics caught per file; XML entities are not expanded (no XXE or billion laughs); HTML `<script>`/`<style>` content is dropped; macros (`vbaProject.bin`) are never opened; OCR runs Tesseract with explicit arguments, no shell, a timeout and an output cap.
- **Logging** records error kinds and file ids, never file contents.

## Cross-platform

The core is plain Rust with no platform-specific code beyond Windows verbatim-path stripping, `CREATE_NO_WINDOW` for OCR, and Tesseract discovery paths. Tauri provides the shell on Windows, macOS and Linux, and the app has been run on Linux. Platform work for later releases: macOS notarisation and Linux packaging (AppImage/deb) in `release.yml`, plus Tesseract/onnxruntime bundling per platform.

## Future cloud architecture (not implemented)

Cloud features must never be required, and must never change the local engine's guarantees. The plan:

```
findly-core (unchanged, local)          findly-sync (new crate, optional, off by default)
   ▲  api::dispatch                        │  reads: folders, settings, collections (opt-in)
   │                                       │  never: file bytes unless user enables encrypted backup
Desktop app ── Account module (new) ──── findly-cloud service (separate repo)
               login, consent records       E2E-encrypted blobs, device registry, sharing
```

- **Separation:** cloud code lives in separate crates and services and talks to the engine only through `api.rs`. The engine never imports network code.
- **End-to-end encryption:** index sync and backup would encrypt on-device with keys derived from a user secret (e.g. XChaCha20-Poly1305 + Argon2id). The server stores opaque blobs.
- **Consent:** every feature that sends data off-device needs its own explicit, revocable consent, with records stored locally. `PrivacyConfig` already has the shape for this (`llm_assist_enabled`, `llm_assist_consented_at`).
- **Teams/enterprise:** a server-side indexer would reuse `findly-core` with a different storage backend. `repo.rs` and `VectorIndex` are the seams.
- **Mobile companion:** read-only search over a synced, encrypted index, using the same core compiled for iOS/Android through Tauri mobile.
- **Hooks for later features already in place:** chunk-level storage with locators (for summarisation and question answering over a file), content hashes (duplicate cleanup), vectors (related files, image similarity once an image encoder is added), and search history and feedback (smart collections, learning to rank).
