//! Indexing pipeline stages (pure functions over a connection; threading lives in `engine`).
//!
//! ```text
//! Scanner ─► Classifier ─► Metadata ─► (job queue, persistent)
//!   Worker: Hash ─► [unchanged? skip] ─► [duplicate? copy] ─► Extractor/OCR ─► Cleaner ─► Chunker ─► Index writer
//!   Embedder (batched, keyed by content hash; only text without a vector is embedded)
//! ```
//! Original files are opened read-only and never modified, moved or executed.

use crate::chunk;
use crate::classify::{categorize, extension_of};
use crate::config::IndexerConfig;
use crate::db::{now, repo};
use crate::embed::{EmbedKind, Embedder};
use crate::error::{FindlyError, Result};
use crate::extract::{ExtractContext, OcrEngine, Registry, EXTRACTOR_VERSION};
use rusqlite::{params, Connection, OptionalExtension};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

#[derive(Default)]
pub struct Control {
    pub paused: AtomicBool,
    pub cancel_scan: AtomicBool,
    pub shutdown: AtomicBool,
    /// Bumped on every index write; used to invalidate search caches.
    pub index_version: AtomicU64,
}

impl Control {
    pub fn bump(&self) {
        self.index_version.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct ScanSummary {
    pub seen: u64,
    pub queued: u64,
    pub removed: u64,
    pub unreadable: u64,
    pub cancelled: bool,
}

pub struct Exclusions {
    paths: Vec<String>,
    extensions: Vec<String>,
    names: Vec<String>,
}

impl Exclusions {
    pub fn load(conn: &Connection, folder_id: Option<i64>, cfg: &IndexerConfig) -> Result<Self> {
        let all = repo::list_exclusions(conn)?;
        let mut ex = Exclusions {
            paths: vec![],
            extensions: vec![],
            names: cfg
                .default_excluded_dirs
                .iter()
                .map(|s| s.to_lowercase())
                .collect(),
        };
        for e in all
            .into_iter()
            .filter(|e| e.folder_id.is_none() || e.folder_id == folder_id)
        {
            match e.kind.as_str() {
                "path" => ex.paths.push(e.value.to_lowercase()),
                "extension" => ex.extensions.push(e.value.to_lowercase()),
                "name" => ex.names.push(e.value.to_lowercase()),
                _ => {}
            }
        }
        Ok(ex)
    }
    fn excludes_dir(&self, path: &Path) -> bool {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if self.names.contains(&name) {
            return true;
        }
        let p = path.to_string_lossy().to_lowercase();
        self.paths
            .iter()
            .any(|x| p == *x || p.starts_with(&format!("{x}/")) || p.starts_with(&format!("{x}\\")))
    }
    pub fn excludes_file(&self, path: &Path, ext: &str) -> bool {
        if self.extensions.iter().any(|e| e == ext) {
            return true;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if self.names.contains(&name) {
            return true;
        }
        // Office lock / temp files.
        if name.starts_with("~$")
            || name.ends_with(".tmp")
            || name.ends_with(".crdownload")
            || name.ends_with(".part")
            || name == "desktop.ini"
            || name == ".ds_store"
            || name == "thumbs.db"
        {
            return true;
        }
        let p = path.to_string_lossy().to_lowercase();
        self.paths
            .iter()
            .any(|x| p == *x || p.starts_with(&format!("{x}/")) || p.starts_with(&format!("{x}\\")))
    }
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.') && name != "." && name != ".."
}

fn secs(t: std::io::Result<std::time::SystemTime>) -> Option<i64> {
    t.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
}

/// Upsert one file's metadata. Returns true if it was queued for (re)processing.
pub fn upsert_file(
    conn: &Connection,
    folder_id: i64,
    root: &Path,
    path: &Path,
    meta: &std::fs::Metadata,
    generation: i64,
) -> Result<bool> {
    let canonical = path.to_string_lossy().to_string();
    let filename = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = extension_of(&filename);
    let rel = path
        .strip_prefix(root)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| filename.clone());
    let size = meta.len() as i64;
    let mtime = secs(meta.modified());
    let ctime = secs(meta.created()).or(mtime);

    let existing: Option<(i64, i64, Option<i64>, String, i64)> = conn
        .query_row(
            "SELECT id, size, modified_time, indexing_status, extractor_version FROM files WHERE canonical_path = ?1",
            [&canonical],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    if let Some((id, osize, omtime, status, ver)) = &existing {
        let unchanged = *osize == size && *omtime == mtime;
        let settled = matches!(status.as_str(), "indexed" | "skipped" | "failed")
            && *ver == EXTRACTOR_VERSION;
        if unchanged && settled {
            conn.execute(
                "UPDATE files SET seen_generation = ?2 WHERE id = ?1",
                params![id, generation],
            )?;
            return Ok(false);
        }
        if unchanged && matches!(status.as_str(), "queued" | "processing") {
            conn.execute(
                "UPDATE files SET seen_generation = ?2 WHERE id = ?1",
                params![id, generation],
            )?;
            repo::enqueue(conn, *id, 0)?;
            return Ok(true);
        }
    }
    let mime = mime_guess::from_ext(&ext)
        .first()
        .map(|m| m.essence_str().to_string());
    conn.execute(
        "INSERT INTO files(folder_id, canonical_path, rel_path, filename, extension, category, mime_type, size,
                           modified_time, created_time, indexing_status, seen_generation)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'queued', ?11)
         ON CONFLICT(canonical_path) DO UPDATE SET folder_id = excluded.folder_id, rel_path = excluded.rel_path,
            filename = excluded.filename, extension = excluded.extension, category = excluded.category,
            mime_type = excluded.mime_type, size = excluded.size, modified_time = excluded.modified_time,
            created_time = excluded.created_time, indexing_status = 'queued', seen_generation = excluded.seen_generation",
        params![folder_id, canonical, rel, filename, ext, categorize(&ext).as_str(), mime, size, mtime, ctime, generation],
    )?;
    let id: i64 = conn.query_row(
        "SELECT id FROM files WHERE canonical_path = ?1",
        [&canonical],
        |r| r.get(0),
    )?;
    // Newer files first: they are what people search for most.
    let priority = mtime.map(|m| (m / 86400) % 1_000_000).unwrap_or(0);
    repo::enqueue(conn, id, priority)?;
    Ok(true)
}

/// Recursively scan a folder, upserting metadata and queueing changed files.
/// Files that disappeared since the last complete scan are removed from the index.
pub fn scan_folder(
    conn: &mut Connection,
    folder_id: i64,
    cfg: &IndexerConfig,
    control: &Control,
    on_progress: &dyn Fn(u64, &str),
) -> Result<ScanSummary> {
    let root_s = repo::get_folder_path(conn, folder_id)?;
    let root = Path::new(&root_s).to_path_buf();
    if !root.is_dir() {
        repo::set_folder_status(
            conn,
            folder_id,
            "error",
            Some("Folder is missing or not accessible."),
        )?;
        return Err(FindlyError::NotFound("folder".into()));
    }
    let exclusions = Exclusions::load(conn, Some(folder_id), cfg)?;
    let generation: i64 = conn.query_row(
        "SELECT scan_generation + 1 FROM folders WHERE id = ?1",
        [folder_id],
        |r| r.get(0),
    )?;
    repo::set_folder_status(conn, folder_id, "scanning", None)?;

    let mut summary = ScanSummary::default();
    let walker = walkdir::WalkDir::new(&root)
        .follow_links(cfg.follow_symlinks)
        .same_file_system(false)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            if !cfg.index_hidden && is_hidden(&name) {
                return false;
            }
            if e.file_type().is_dir() {
                return !exclusions.excludes_dir(e.path());
            }
            true
        });

    let mut tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let mut in_tx = 0;
    for entry in walker {
        if control.cancel_scan.load(Ordering::Relaxed) || control.shutdown.load(Ordering::Relaxed) {
            summary.cancelled = true;
            break;
        }
        let entry = match entry {
            Ok(e) => e,
            Err(_) => {
                summary.unreadable += 1; // permission denied or vanished during scan
                continue;
            }
        };
        let ft = entry.file_type();
        if ft.is_symlink() || !ft.is_file() {
            continue; // symlinks are never followed unless configured; special files skipped
        }
        let path = entry.path();
        // Defence in depth: never index anything outside the selected root.
        if !path.starts_with(&root) {
            continue;
        }
        let ext = extension_of(&entry.file_name().to_string_lossy());
        if exclusions.excludes_file(path, &ext) {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => {
                summary.unreadable += 1;
                continue;
            }
        };
        summary.seen += 1;
        if upsert_file(&tx, folder_id, &root, path, &meta, generation)? {
            summary.queued += 1;
        }
        in_tx += 1;
        if in_tx >= 500 {
            tx.commit()?;
            control.bump();
            on_progress(summary.seen, &root_s);
            tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            in_tx = 0;
        }
    }
    tx.commit()?;

    if !summary.cancelled {
        summary.removed = conn.execute(
            "DELETE FROM files WHERE folder_id = ?1 AND seen_generation < ?2",
            params![folder_id, generation],
        )? as u64;
        conn.execute(
            "UPDATE folders SET scan_generation = ?2 WHERE id = ?1",
            params![folder_id, generation],
        )?;
        if summary.removed > 0 {
            repo::gc_embeddings(conn)?;
        }
    }
    let pending: i64 = conn.query_row(
        "SELECT COUNT(*) FROM jobs j JOIN files f ON f.id = j.file_id WHERE f.folder_id = ?1 AND j.status IN ('pending','running')",
        [folder_id],
        |r| r.get(0),
    )?;
    let status = if summary.cancelled {
        "paused"
    } else if pending > 0 {
        "indexing"
    } else {
        "idle"
    };
    repo::set_folder_status(conn, folder_id, status, None)?;
    control.bump();
    on_progress(summary.seen, &root_s);
    Ok(summary)
}

pub fn hash_file(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Indexed,
    Unchanged,
    Duplicate,
    MetadataOnly,
    Removed,
}

/// Process one queued file. Errors are classified by the caller into retry / give up.
pub fn process_file(
    conn: &mut Connection,
    file_id: i64,
    registry: &Registry,
    ocr: Option<&dyn OcrEngine>,
    cfg: &IndexerConfig,
) -> Result<Outcome> {
    let file = repo::get_file(conn, file_id)?;
    let path = Path::new(&file.path);
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            repo::remove_file(conn, file_id)?;
            return Ok(Outcome::Removed);
        }
        Err(e) => return Err(e.into()),
    };
    if meta.file_type().is_symlink() && !cfg.follow_symlinks {
        repo::remove_file(conn, file_id)?;
        return Ok(Outcome::Removed);
    }
    conn.execute(
        "UPDATE files SET indexing_status = 'processing' WHERE id = ?1",
        [file_id],
    )?;
    let size = meta.len();
    let mtime = secs(meta.modified());
    let max_bytes = cfg.max_file_size_mb.saturating_mul(1024 * 1024);

    if size > max_bytes {
        let msg = format!(
            "Larger than the {} MB limit; only its name and details are indexed.",
            cfg.max_file_size_mb
        );
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM chunks WHERE file_id = ?1", [file_id])?;
        tx.execute(
            "UPDATE files SET indexing_status='skipped', extraction_status='metadata_only', error_message=?2,
                 size=?3, modified_time=?4, last_indexed_at=?5, extractor_version=?6, file_hash=NULL WHERE id=?1",
            params![file_id, msg, size as i64, mtime, now(), EXTRACTOR_VERSION],
        )?;
        tx.commit()?;
        return Ok(Outcome::MetadataOnly);
    }

    let hash = hash_file(path)?;

    // Unchanged content (e.g. only touched): keep chunks and embeddings.
    if file.file_hash.as_deref() == Some(hash.as_str())
        && file.extractor_version == EXTRACTOR_VERSION
        && !matches!(file.extraction_status.as_str(), "none" | "failed")
    {
        conn.execute(
            "UPDATE files SET indexing_status='indexed', size=?2, modified_time=?3, last_indexed_at=?4 WHERE id=?1",
            params![file_id, size as i64, mtime, now()],
        )?;
        return Ok(Outcome::Unchanged);
    }

    // Exact duplicate of an already-indexed file: copy its chunks (embeddings are shared by content hash).
    let dup: Option<(i64, String, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT id, extraction_status, metadata_json, error_message FROM files
             WHERE file_hash = ?1 AND id != ?2 AND extractor_version = ?3 AND indexing_status = 'indexed' LIMIT 1",
            params![hash, file_id, EXTRACTOR_VERSION],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    if let Some((src, status, meta_json, warn)) = dup {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM chunks WHERE file_id = ?1", [file_id])?;
        tx.execute(
            "INSERT INTO chunks(file_id, chunk_index, source, locator, text, aux, content_hash)
             SELECT ?1, chunk_index, source, locator, text, aux, content_hash FROM chunks WHERE file_id = ?2",
            params![file_id, src],
        )?;
        tx.execute(
            "UPDATE files SET indexing_status='indexed', extraction_status=?2, metadata_json=?3, error_message=?4,
                 file_hash=?5, size=?6, modified_time=?7, last_indexed_at=?8, extractor_version=?9 WHERE id=?1",
            params![file_id, status, meta_json, warn, hash, size as i64, mtime, now(), EXTRACTOR_VERSION],
        )?;
        tx.commit()?;
        return Ok(Outcome::Duplicate);
    }

    let ctx = ExtractContext {
        max_bytes,
        ocr: if cfg.ocr_enabled { ocr } else { None },
    };
    let (status, segments, metadata, warnings) = match registry.extract(path, &file.extension, &ctx)
    {
        None => ("unsupported", vec![], serde_json::Map::new(), vec![]),
        Some(Ok(e)) => {
            let st = if !e.warnings.is_empty() {
                "partial"
            } else {
                "ok"
            };
            (st, e.segments, e.metadata, e.warnings)
        }
        Some(Err(FindlyError::Io(e))) => return Err(FindlyError::Io(e)),
        Some(Err(e)) => {
            // Corrupt / unparsable: keep metadata searchable, record the reason, don't retry.
            let msg = e.user_message();
            conn.execute(
                "UPDATE files SET indexing_status='failed', extraction_status='failed', error_message=?2, file_hash=?3,
                     size=?4, modified_time=?5, last_indexed_at=?6, extractor_version=?7 WHERE id=?1",
                params![file_id, msg, hash, size as i64, mtime, now(), EXTRACTOR_VERSION],
            )?;
            conn.execute("DELETE FROM chunks WHERE file_id = ?1", [file_id])?;
            return Ok(Outcome::MetadataOnly);
        }
    };

    // Clean → chunk.
    let mut rows: Vec<(String, Option<String>, String, String)> = vec![];
    'outer: for seg in segments {
        let cleaned = chunk::clean(&seg.text);
        for piece in chunk::chunk(&cleaned) {
            let h = chunk::content_hash(&piece);
            rows.push((
                seg.source.as_str().to_string(),
                seg.locator.clone(),
                piece,
                h,
            ));
            if rows.len() >= cfg.max_chunks_per_file {
                break 'outer;
            }
        }
    }
    let mut warnings = warnings;
    if rows.len() >= cfg.max_chunks_per_file {
        warnings.push("Very long file; only the first part was indexed.".into());
    }
    let meta_json = if metadata.is_empty() {
        None
    } else {
        Some(serde_json::Value::Object(metadata).to_string())
    };
    let err = if warnings.is_empty() {
        None
    } else {
        Some(warnings.join(" "))
    };

    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute("DELETE FROM chunks WHERE file_id = ?1", [file_id])?;
    {
        let mut st = tx.prepare_cached(
            "INSERT INTO chunks(file_id, chunk_index, source, locator, text, aux, content_hash) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for (i, (src, loc, text, h)) in rows.iter().enumerate() {
            st.execute(params![
                file_id,
                i as i64,
                src,
                loc,
                text,
                chunk::identifier_expansions(text),
                h
            ])?;
        }
    }
    let final_status = if status == "unsupported" {
        "metadata_only"
    } else {
        status
    };
    tx.execute(
        "UPDATE files SET indexing_status='indexed', extraction_status=?2, metadata_json=?3, error_message=?4, file_hash=?5,
             size=?6, modified_time=?7, last_indexed_at=?8, extractor_version=?9, attempts=attempts+1 WHERE id=?1",
        params![file_id, final_status, meta_json, err, hash, size as i64, mtime, now(), EXTRACTOR_VERSION],
    )?;
    tx.commit()?;
    Ok(if status == "unsupported" {
        Outcome::MetadataOnly
    } else {
        Outcome::Indexed
    })
}

/// Embed up to `batch` chunk texts that have no vector yet. Returns how many were embedded.
pub fn embed_pending(
    conn: &mut Connection,
    embedder: &dyn Embedder,
    batch: usize,
) -> Result<usize> {
    let todo = repo::missing_embeddings(conn, embedder.model_id(), batch as i64)?;
    if todo.is_empty() {
        return Ok(0);
    }
    let texts: Vec<&str> = todo.iter().map(|(_, t)| t.as_str()).collect();
    let vecs = embedder.embed(&texts, EmbedKind::Passage)?;
    let items: Vec<(String, Vec<f32>)> = todo.into_iter().map(|(h, _)| h).zip(vecs).collect();
    repo::put_embeddings(conn, embedder.model_id(), &items)?;
    Ok(items.len())
}

/// Is this I/O error worth retrying (file locked/busy) rather than permanent (permission denied)?
pub fn retryable(e: &FindlyError) -> bool {
    match e {
        FindlyError::Io(io) => !matches!(
            io.kind(),
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::NotFound
        ),
        FindlyError::Db(_) => true,
        _ => false,
    }
}
