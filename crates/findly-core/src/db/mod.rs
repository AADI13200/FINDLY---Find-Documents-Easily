//! SQLite storage: connection setup, migrations, integrity checks and recovery.

use crate::error::Result;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub mod repo;

/// Ordered list of migrations. Never edit a shipped migration; append a new one.
const MIGRATIONS: &[(&str, &str)] = &[("0001_init", include_str!("migrations/0001_init.sql"))];

pub fn latest_schema_version() -> i64 {
    MIGRATIONS.len() as i64
}

/// Open (creating if needed) the index database, apply pragmas and migrations.
pub fn open(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    configure(&conn)?;
    migrate(&conn)?;
    Ok(conn)
}

/// Open an in-memory database (tests).
pub fn open_in_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    configure(&conn)?;
    migrate(&conn)?;
    Ok(conn)
}

fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(Duration::from_secs(10))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -16000;",
    )?;
    Ok(())
}

pub fn migrate(conn: &Connection) -> Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, (name, sql)) in MIGRATIONS.iter().enumerate() {
        let version = i as i64 + 1;
        if version <= current {
            continue;
        }
        tracing::info!(migration = name, "applying migration");
        conn.execute_batch(&format!(
            "BEGIN; {sql}\nPRAGMA user_version = {version}; COMMIT;"
        ))
        .inspect_err(|_| {
            let _ = conn.execute_batch("ROLLBACK;");
        })?;
    }
    Ok(())
}

/// Result of opening the database with recovery.
pub struct Opened {
    pub conn: Connection,
    /// If the previous database was corrupt it was moved here and a fresh one created.
    pub recovered_from: Option<PathBuf>,
}

/// Open the database; if it fails an integrity check, move it aside and start fresh.
/// The index is a cache derived from the user's files, so rebuilding is always safe.
pub fn open_with_recovery(path: &Path) -> Result<Opened> {
    match open(path).and_then(|c| integrity_ok(&c).map(|ok| (c, ok))) {
        Ok((conn, true)) => Ok(Opened {
            conn,
            recovered_from: None,
        }),
        Ok((conn, false)) => {
            drop(conn);
            quarantine_and_reopen(path)
        }
        Err(e) => {
            tracing::warn!(error = %e, "database open failed; attempting recovery");
            quarantine_and_reopen(path)
        }
    }
}

fn quarantine_and_reopen(path: &Path) -> Result<Opened> {
    let stamp = chrono::Utc::now().format("%Y%m%d%H%M%S");
    let backup = path.with_extension(format!("corrupt-{stamp}.db"));
    if path.exists() {
        std::fs::rename(path, &backup)?;
    }
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", path.display()));
        let _ = std::fs::remove_file(side);
    }
    let conn = open(path)?;
    Ok(Opened {
        conn,
        recovered_from: Some(backup),
    })
}

pub fn integrity_ok(conn: &Connection) -> Result<bool> {
    let res: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    Ok(res == "ok")
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_apply_and_are_idempotent() {
        let conn = open_in_memory().unwrap();
        migrate(&conn).unwrap();
        let v: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, latest_schema_version());
        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
    }

    #[test]
    fn corrupt_database_is_quarantined_and_rebuilt() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("index.db");
        std::fs::write(
            &p,
            b"this is definitely not a sqlite database, just garbage bytes......",
        )
        .unwrap();
        let opened = open_with_recovery(&p).unwrap();
        assert!(opened.recovered_from.is_some());
        assert!(integrity_ok(&opened.conn).unwrap());
    }
}
