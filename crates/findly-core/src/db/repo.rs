//! Typed data-access functions. All SQL lives here or in `search`.

use super::now;
use crate::error::{FindlyError, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Folder {
    pub id: i64,
    pub path: String,
    pub enabled: bool,
    pub status: String,
    pub added_at: i64,
    pub indexed_at: Option<i64>,
    pub last_error: Option<String>,
    pub file_count: i64,
    pub indexed_count: i64,
    pub failed_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRecord {
    pub id: i64,
    pub folder_id: i64,
    pub path: String,
    pub rel_path: String,
    pub filename: String,
    pub extension: String,
    pub category: String,
    pub mime_type: Option<String>,
    pub size: i64,
    pub modified_time: Option<i64>,
    pub created_time: Option<i64>,
    pub file_hash: Option<String>,
    pub indexing_status: String,
    pub extraction_status: String,
    pub extractor_version: i64,
    pub last_indexed_at: Option<i64>,
    pub error_message: Option<String>,
    pub metadata: Option<serde_json::Value>,
    pub starred: bool,
}

pub const FILE_COLS: &str = "f.id, f.folder_id, f.canonical_path, f.rel_path, f.filename, f.extension, f.category, \
    f.mime_type, f.size, f.modified_time, f.created_time, f.file_hash, f.indexing_status, f.extraction_status, \
    f.extractor_version, f.last_indexed_at, f.error_message, f.metadata_json, f.starred";

pub fn file_from_row(r: &Row<'_>) -> rusqlite::Result<FileRecord> {
    let meta: Option<String> = r.get(17)?;
    Ok(FileRecord {
        id: r.get(0)?,
        folder_id: r.get(1)?,
        path: r.get(2)?,
        rel_path: r.get(3)?,
        filename: r.get(4)?,
        extension: r.get(5)?,
        category: r.get(6)?,
        mime_type: r.get(7)?,
        size: r.get(8)?,
        modified_time: r.get(9)?,
        created_time: r.get(10)?,
        file_hash: r.get(11)?,
        indexing_status: r.get(12)?,
        extraction_status: r.get(13)?,
        extractor_version: r.get(14)?,
        last_indexed_at: r.get(15)?,
        error_message: r.get(16)?,
        metadata: meta.and_then(|m| serde_json::from_str(&m).ok()),
        starred: r.get::<_, i64>(18)? != 0,
    })
}

// ---------------------------------------------------------------- folders

pub fn add_folder(conn: &Connection, canonical_path: &str) -> Result<i64> {
    conn.execute(
        "INSERT INTO folders(path, added_at, status) VALUES (?1, ?2, 'pending')
         ON CONFLICT(path) DO UPDATE SET enabled = 1",
        params![canonical_path, now()],
    )?;
    Ok(conn.query_row(
        "SELECT id FROM folders WHERE path = ?1",
        [canonical_path],
        |r| r.get(0),
    )?)
}

/// Removes a folder from the index. Cascades to files, chunks, jobs and feedback.
/// Never touches the folder on disk.
pub fn remove_folder(conn: &Connection, folder_id: i64) -> Result<()> {
    let n = conn.execute("DELETE FROM folders WHERE id = ?1", [folder_id])?;
    if n == 0 {
        return Err(FindlyError::NotFound("folder".into()));
    }
    gc_embeddings(conn)?;
    Ok(())
}

pub fn list_folders(conn: &Connection) -> Result<Vec<Folder>> {
    let mut st = conn.prepare(
        "SELECT d.id, d.path, d.enabled, d.status, d.added_at, d.indexed_at, d.last_error,
            (SELECT COUNT(*) FROM files f WHERE f.folder_id = d.id),
            (SELECT COUNT(*) FROM files f WHERE f.folder_id = d.id AND f.indexing_status IN ('indexed','skipped')),
            (SELECT COUNT(*) FROM files f WHERE f.folder_id = d.id AND f.indexing_status = 'failed')
         FROM folders d ORDER BY d.path",
    )?;
    let rows = st.query_map([], |r| {
        Ok(Folder {
            id: r.get(0)?,
            path: r.get(1)?,
            enabled: r.get::<_, i64>(2)? != 0,
            status: r.get(3)?,
            added_at: r.get(4)?,
            indexed_at: r.get(5)?,
            last_error: r.get(6)?,
            file_count: r.get(7)?,
            indexed_count: r.get(8)?,
            failed_count: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get_folder_path(conn: &Connection, folder_id: i64) -> Result<String> {
    conn.query_row("SELECT path FROM folders WHERE id = ?1", [folder_id], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or_else(|| FindlyError::NotFound("folder".into()))
}

pub fn set_folder_status(
    conn: &Connection,
    folder_id: i64,
    status: &str,
    error: Option<&str>,
) -> Result<()> {
    conn.execute(
        "UPDATE folders SET status = ?2, last_error = ?3,
            indexed_at = CASE WHEN ?2 = 'idle' THEN ?4 ELSE indexed_at END
         WHERE id = ?1",
        params![folder_id, status, error, now()],
    )?;
    Ok(())
}

pub fn set_folder_enabled(conn: &Connection, folder_id: i64, enabled: bool) -> Result<()> {
    conn.execute(
        "UPDATE folders SET enabled = ?2 WHERE id = ?1",
        params![folder_id, enabled as i64],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- exclusions

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exclusion {
    pub id: i64,
    pub folder_id: Option<i64>,
    pub kind: String,
    pub value: String,
}

pub fn add_exclusion(
    conn: &Connection,
    folder_id: Option<i64>,
    kind: &str,
    value: &str,
) -> Result<i64> {
    if !matches!(kind, "path" | "extension" | "name") {
        return Err(FindlyError::InvalidInput("exclusion kind".into()));
    }
    let value = value.trim();
    if value.is_empty() || value.len() > 1024 {
        return Err(FindlyError::InvalidInput("exclusion value".into()));
    }
    let value = if kind == "extension" {
        value.trim_start_matches('.').to_lowercase()
    } else {
        value.to_string()
    };
    conn.execute(
        "INSERT OR IGNORE INTO exclusions(folder_id, kind, value) VALUES (?1, ?2, ?3)",
        params![folder_id, kind, value],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn remove_exclusion(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM exclusions WHERE id = ?1", [id])?;
    Ok(())
}

pub fn list_exclusions(conn: &Connection) -> Result<Vec<Exclusion>> {
    let mut st =
        conn.prepare("SELECT id, folder_id, kind, value FROM exclusions ORDER BY kind, value")?;
    let rows = st.query_map([], |r| {
        Ok(Exclusion {
            id: r.get(0)?,
            folder_id: r.get(1)?,
            kind: r.get(2)?,
            value: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------- files

pub fn get_file(conn: &Connection, id: i64) -> Result<FileRecord> {
    conn.query_row(
        &format!("SELECT {FILE_COLS} FROM files f WHERE f.id = ?1"),
        [id],
        file_from_row,
    )
    .optional()?
    .ok_or_else(|| FindlyError::NotFound("file".into()))
}

pub fn get_files(conn: &Connection, ids: &[i64]) -> Result<Vec<FileRecord>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let mut st = conn.prepare(&format!(
        "SELECT {FILE_COLS} FROM files f WHERE f.id IN ({placeholders})"
    ))?;
    let rows = st.query_map(rusqlite::params_from_iter(ids.iter()), file_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileListQuery {
    pub category: Option<String>,
    pub folder_id: Option<i64>,
    pub status: Option<String>,
    pub starred: Option<bool>,
    /// "modified" | "indexed" | "name" | "size"
    pub order: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub fn list_files(conn: &Connection, q: &FileListQuery) -> Result<Vec<FileRecord>> {
    let mut sql = format!("SELECT {FILE_COLS} FROM files f WHERE 1=1");
    let mut args: Vec<rusqlite::types::Value> = vec![];
    if let Some(c) = &q.category {
        sql.push_str(" AND f.category = ?");
        args.push(c.clone().into());
    }
    if let Some(fid) = q.folder_id {
        sql.push_str(" AND f.folder_id = ?");
        args.push(fid.into());
    }
    if let Some(s) = &q.status {
        sql.push_str(" AND f.indexing_status = ?");
        args.push(s.clone().into());
    }
    if let Some(true) = q.starred {
        sql.push_str(" AND f.starred = 1");
    }
    let order = match q.order.as_deref() {
        Some("indexed") => "f.last_indexed_at DESC NULLS LAST",
        Some("name") => "f.filename COLLATE NOCASE ASC",
        Some("size") => "f.size DESC",
        _ => "f.modified_time DESC NULLS LAST",
    };
    sql.push_str(&format!(" ORDER BY {order} LIMIT ? OFFSET ?"));
    args.push(q.limit.unwrap_or(50).clamp(1, 1000).into());
    args.push(q.offset.unwrap_or(0).max(0).into());
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map(rusqlite::params_from_iter(args), file_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Remove a single file from the index (not from disk).
pub fn remove_file(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM files WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_starred(conn: &Connection, id: i64, starred: bool) -> Result<()> {
    conn.execute(
        "UPDATE files SET starred = ?2 WHERE id = ?1",
        params![id, starred as i64],
    )?;
    Ok(())
}

/// Look up an indexed file by canonical path. Used to authorise open/reveal actions:
/// the UI may only act on paths that are already in the index.
pub fn find_file_by_path(conn: &Connection, canonical_path: &str) -> Result<Option<FileRecord>> {
    Ok(conn
        .query_row(
            &format!("SELECT {FILE_COLS} FROM files f WHERE f.canonical_path = ?1"),
            [canonical_path],
            file_from_row,
        )
        .optional()?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkView {
    pub chunk_index: i64,
    pub source: String,
    pub locator: Option<String>,
    pub text: String,
}

pub fn file_chunks(conn: &Connection, file_id: i64, limit: i64) -> Result<Vec<ChunkView>> {
    let mut st = conn.prepare(
        "SELECT chunk_index, source, locator, text FROM chunks WHERE file_id = ?1 ORDER BY chunk_index LIMIT ?2",
    )?;
    let rows = st.query_map(params![file_id, limit], |r| {
        Ok(ChunkView {
            chunk_index: r.get(0)?,
            source: r.get(1)?,
            locator: r.get(2)?,
            text: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn duplicates_of(conn: &Connection, file_id: i64) -> Result<Vec<FileRecord>> {
    let mut st = conn.prepare(&format!(
        "SELECT {FILE_COLS} FROM files f WHERE f.file_hash IS NOT NULL
           AND f.file_hash = (SELECT file_hash FROM files WHERE id = ?1) AND f.id != ?1"
    ))?;
    let rows = st.query_map([file_id], file_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------- jobs

#[derive(Debug, Clone)]
pub struct Job {
    pub id: i64,
    pub file_id: i64,
    pub attempts: i64,
}

pub fn enqueue(conn: &Connection, file_id: i64, priority: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO jobs(file_id, kind, status, priority, created_at) VALUES (?1, 'index', 'pending', ?2, ?3)
         ON CONFLICT(file_id, kind) DO UPDATE SET status = 'pending', attempts = 0, next_attempt_at = 0,
             priority = excluded.priority, error = NULL",
        params![file_id, priority, now()],
    )?;
    Ok(())
}

/// Atomically claim the next ready job.
pub fn claim_job(conn: &Connection) -> Result<Option<Job>> {
    Ok(conn
        .query_row(
            "UPDATE jobs SET status = 'running', attempts = attempts + 1
             WHERE id = (SELECT j.id FROM jobs j JOIN files f ON f.id = j.file_id JOIN folders d ON d.id = f.folder_id
                         WHERE j.status = 'pending' AND j.next_attempt_at <= ?1 AND d.enabled = 1
                         ORDER BY j.priority DESC, j.id LIMIT 1)
             RETURNING id, file_id, attempts",
            [now()],
            |r| Ok(Job { id: r.get(0)?, file_id: r.get(1)?, attempts: r.get(2)? }),
        )
        .optional()?)
}

pub fn complete_job(conn: &Connection, job_id: i64) -> Result<()> {
    conn.execute("DELETE FROM jobs WHERE id = ?1", [job_id])?;
    Ok(())
}

pub const MAX_ATTEMPTS: i64 = 3;

/// Record a failure: retry with exponential backoff, or give up after MAX_ATTEMPTS.
pub fn fail_job(conn: &Connection, job: &Job, user_error: &str, retryable: bool) -> Result<()> {
    if retryable && job.attempts < MAX_ATTEMPTS {
        let backoff = 30 * (1 << job.attempts.min(6));
        conn.execute(
            "UPDATE jobs SET status = 'pending', next_attempt_at = ?2, error = ?3 WHERE id = ?1",
            params![job.id, now() + backoff, user_error],
        )?;
        conn.execute(
            "UPDATE files SET indexing_status='queued', error_message=?2 WHERE id=?1",
            params![job.file_id, user_error],
        )?;
    } else {
        conn.execute(
            "UPDATE jobs SET status = 'failed', error = ?2 WHERE id = ?1",
            params![job.id, user_error],
        )?;
        conn.execute(
            "UPDATE files SET indexing_status='failed', extraction_status='failed', error_message=?2, last_indexed_at=?3 WHERE id=?1",
            params![job.file_id, user_error, now()],
        )?;
    }
    Ok(())
}

/// After a crash, anything left 'running' is put back in the queue.
pub fn recover_interrupted_jobs(conn: &Connection) -> Result<usize> {
    let n = conn.execute(
        "UPDATE jobs SET status = 'pending' WHERE status = 'running'",
        [],
    )?;
    conn.execute(
        "UPDATE files SET indexing_status = 'queued' WHERE indexing_status = 'processing'",
        [],
    )?;
    Ok(n)
}

/// Re-queue all failed files (user-triggered retry).
pub fn retry_failed(conn: &Connection) -> Result<usize> {
    let n = conn.execute(
        "UPDATE jobs SET status='pending', attempts=0, next_attempt_at=0 WHERE status='failed'",
        [],
    )?;
    conn.execute(
        "UPDATE files SET indexing_status='queued' WHERE indexing_status='failed'",
        [],
    )?;
    Ok(n)
}

pub fn pending_job_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM jobs WHERE status IN ('pending','running')",
        [],
        |r| r.get(0),
    )?)
}

// ---------------------------------------------------------------- embeddings

pub fn vector_to_blob(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out
}

pub fn blob_to_vector(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// Distinct chunk texts that still need an embedding for `model_id`.
pub fn missing_embeddings(
    conn: &Connection,
    model_id: &str,
    limit: i64,
) -> Result<Vec<(String, String)>> {
    let mut st = conn.prepare(
        "SELECT c.content_hash, MIN(c.text) FROM chunks c
         LEFT JOIN embeddings e ON e.content_hash = c.content_hash AND e.model_id = ?1
         WHERE e.content_hash IS NULL GROUP BY c.content_hash LIMIT ?2",
    )?;
    let rows = st.query_map(params![model_id, limit], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn put_embeddings(
    conn: &mut Connection,
    model_id: &str,
    items: &[(String, Vec<f32>)],
) -> Result<()> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    {
        let mut st = tx.prepare(
            "INSERT OR REPLACE INTO embeddings(content_hash, model_id, dim, vector) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (h, v) in items {
            st.execute(params![h, model_id, v.len() as i64, vector_to_blob(v)])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Delete embeddings whose text no longer exists in any chunk.
pub fn gc_embeddings(conn: &Connection) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM embeddings WHERE content_hash NOT IN (SELECT DISTINCT content_hash FROM chunks)",
        [],
    )?)
}

// ---------------------------------------------------------------- settings

pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- history & feedback

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub query: String,
    pub timestamp: i64,
    pub result_count: i64,
}

pub fn record_search(
    conn: &Connection,
    query: &str,
    normalized: &str,
    result_count: usize,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO search_history(query, normalized, timestamp, result_count) VALUES (?1, ?2, ?3, ?4)",
        params![query, normalized, now(), result_count as i64],
    )?;
    let id = conn.last_insert_rowid();
    // Bound history size.
    conn.execute(
        "DELETE FROM search_history WHERE id NOT IN (SELECT id FROM search_history ORDER BY timestamp DESC LIMIT 500)",
        [],
    )?;
    Ok(id)
}

pub fn recent_searches(conn: &Connection, limit: i64) -> Result<Vec<HistoryEntry>> {
    let mut st = conn.prepare(
        "SELECT MAX(id), query, MAX(timestamp), MAX(result_count) FROM search_history
         GROUP BY normalized ORDER BY MAX(timestamp) DESC LIMIT ?1",
    )?;
    let rows = st.query_map([limit], |r| {
        Ok(HistoryEntry {
            id: r.get(0)?,
            query: r.get(1)?,
            timestamp: r.get(2)?,
            result_count: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn clear_history(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM search_history", [])?;
    Ok(())
}

pub fn add_feedback(
    conn: &Connection,
    file_id: i64,
    query_id: Option<i64>,
    normalized_query: &str,
    value: i64,
) -> Result<()> {
    if value != 1 && value != -1 {
        return Err(FindlyError::InvalidInput("feedback must be 1 or -1".into()));
    }
    conn.execute(
        "INSERT INTO feedback(file_id, query_id, normalized_query, relevance_feedback, timestamp) VALUES (?1,?2,?3,?4,?5)",
        params![file_id, query_id, normalized_query, value, now()],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- stats

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IndexStats {
    pub folders: i64,
    pub files: i64,
    pub indexed: i64,
    pub queued: i64,
    pub failed: i64,
    pub chunks: i64,
    pub embeddings: i64,
    pub by_category: Vec<(String, i64)>,
    pub db_bytes: i64,
}

pub fn stats(conn: &Connection) -> Result<IndexStats> {
    let one = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
    let mut st = conn
        .prepare("SELECT category, COUNT(*) FROM files GROUP BY category ORDER BY COUNT(*) DESC")?;
    let by_category = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(IndexStats {
        folders: one("SELECT COUNT(*) FROM folders")?,
        files: one("SELECT COUNT(*) FROM files")?,
        indexed: one("SELECT COUNT(*) FROM files WHERE indexing_status IN ('indexed','skipped')")?,
        queued: one("SELECT COUNT(*) FROM files WHERE indexing_status IN ('queued','processing')")?,
        failed: one("SELECT COUNT(*) FROM files WHERE indexing_status = 'failed'")?,
        chunks: one("SELECT COUNT(*) FROM chunks")?,
        embeddings: one("SELECT COUNT(*) FROM embeddings")?,
        by_category,
        db_bytes: one(
            "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
        )?,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexError {
    pub file_id: i64,
    pub path: String,
    pub error: String,
    pub at: Option<i64>,
}

pub fn index_errors(conn: &Connection, limit: i64) -> Result<Vec<IndexError>> {
    let mut st = conn.prepare(
        "SELECT id, canonical_path, COALESCE(error_message,'Unknown error'), last_indexed_at FROM files
         WHERE indexing_status = 'failed' OR (error_message IS NOT NULL AND extraction_status IN ('partial','metadata_only'))
         ORDER BY last_indexed_at DESC LIMIT ?1",
    )?;
    let rows = st.query_map([limit], |r| {
        Ok(IndexError {
            file_id: r.get(0)?,
            path: r.get(1)?,
            error: r.get(2)?,
            at: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Wipe the whole index (user-initiated "delete my index"). Settings are kept unless `include_settings`.
pub fn wipe(conn: &Connection, include_settings: bool) -> Result<()> {
    conn.execute_batch(
        "DELETE FROM jobs; DELETE FROM feedback; DELETE FROM search_history; DELETE FROM chunks;
         DELETE FROM embeddings; DELETE FROM files; DELETE FROM exclusions; DELETE FROM folders;
         INSERT INTO chunks_fts(chunks_fts) VALUES('rebuild'); INSERT INTO names_fts(names_fts) VALUES('rebuild');",
    )?;
    if include_settings {
        conn.execute("DELETE FROM settings", [])?;
    }
    conn.execute_batch("VACUUM;")?;
    Ok(())
}
