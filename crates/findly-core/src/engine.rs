//! The engine: owns the database, background workers, file watcher and search caches.
//! It is the single API used by the desktop app (Tauri commands) and the CLI.

use crate::config::{self, AppConfig};
use crate::db::{self, repo};
use crate::embed::{self, vector::VectorIndex, Embedder, ModelStatus};
use crate::error::{FindlyError, Result};
use crate::extract::{image::TesseractCli, OcrEngine, Registry};
use crate::indexer::{self, Control, Outcome};
use crate::paths;
use crate::query;
use crate::search::{self, SearchContext, SearchOptions, SearchResponse};
use chrono::FixedOffset;
use crossbeam_channel::{unbounded, Receiver, Sender};
use parking_lot::{Condvar, Mutex, RwLock};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    /// idle | scanning | indexing | embedding | paused
    pub state: String,
    pub scanning_folder: Option<String>,
    pub scanned: u64,
    pub pending: i64,
    pub processed_session: u64,
    pub failed_session: u64,
    pub embedded_session: u64,
    pub embeddings_pending: i64,
    /// File name only (never content).
    pub current_file: Option<String>,
    pub workers: usize,
    pub files_per_minute: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EngineEvent {
    Progress(Progress),
    FolderUpdated { folder_id: i64 },
    IndexChanged,
    Recovered { backup: String },
}

pub type EventSink = Arc<dyn Fn(EngineEvent) + Send + Sync>;

struct Inner {
    data_dir: PathBuf,
    db_path: PathBuf,
    registry: Registry,
    config: RwLock<AppConfig>,
    ocr: RwLock<Arc<dyn OcrEngine>>,
    /// Platform OCR (e.g. Android ML Kit) that replaces Tesseract when set.
    ocr_override: RwLock<Option<Arc<dyn OcrEngine>>>,
    embedder: RwLock<Option<Arc<dyn Embedder>>>,
    vectors: RwLock<Option<Arc<VectorIndex>>>,
    control: Control,
    progress: Mutex<Progress>,
    search_conn: Mutex<Connection>,
    wake: (Mutex<()>, Condvar),
    scan_tx: Sender<i64>,
    scan_rx: Receiver<i64>,
    sink: RwLock<Option<EventSink>>,
    cache: Mutex<(u64, HashMap<String, SearchResponse>, VecDeque<String>)>,
    active_workers: AtomicUsize,
    processed_times: Mutex<VecDeque<Instant>>,
    last_emit: Mutex<Option<Instant>>,
    model_loaded_version: AtomicU64,
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

pub struct EngineHandle {
    threads: Vec<JoinHandle<()>>,
    engine: Engine,
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        self.engine
            .inner
            .control
            .shutdown
            .store(true, Ordering::SeqCst);
        self.engine.inner.wake.1.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

const MAX_WORKERS: usize = 8;

impl Engine {
    /// Open the engine in `data_dir` (database at `<data_dir>/index.db`).
    pub fn open(data_dir: &Path) -> Result<Engine> {
        std::fs::create_dir_all(data_dir)?;
        let db_path = data_dir.join("index.db");
        let opened = db::open_with_recovery(&db_path)?;
        let recovered = opened.recovered_from.clone();
        let conn = opened.conn;
        repo::recover_interrupted_jobs(&conn)?;
        let cfg = config::load(&conn)?;
        let ocr: Arc<dyn OcrEngine> = Arc::new(TesseractCli::new(
            cfg.indexer.tesseract_path.as_deref(),
            &cfg.indexer.ocr_languages,
        ));
        let (scan_tx, scan_rx) = unbounded();
        let workers = cfg.indexer.intensity.workers().min(MAX_WORKERS);
        let engine = Engine {
            inner: Arc::new(Inner {
                data_dir: data_dir.to_path_buf(),
                db_path,
                registry: Registry::default(),
                config: RwLock::new(cfg),
                ocr: RwLock::new(ocr),
                ocr_override: RwLock::new(None),
                embedder: RwLock::new(None),
                vectors: RwLock::new(None),
                control: Control::default(),
                progress: Mutex::new(Progress {
                    state: "idle".into(),
                    workers,
                    ..Default::default()
                }),
                search_conn: Mutex::new(conn),
                wake: (Mutex::new(()), Condvar::new()),
                scan_tx,
                scan_rx,
                sink: RwLock::new(None),
                cache: Mutex::new((0, HashMap::new(), VecDeque::new())),
                active_workers: AtomicUsize::new(workers),
                processed_times: Mutex::new(VecDeque::new()),
                last_emit: Mutex::new(None),
                model_loaded_version: AtomicU64::new(0),
                watcher: Mutex::new(None),
            }),
        };
        if let Some(b) = recovered {
            tracing::warn!("index database was corrupt; rebuilt (backup kept)");
            engine.emit(EngineEvent::Recovered {
                backup: b.display().to_string(),
            });
        }
        engine.try_load_model();
        Ok(engine)
    }

    pub fn data_dir(&self) -> &Path {
        &self.inner.data_dir
    }

    fn conn(&self) -> Result<Connection> {
        db::open(&self.inner.db_path)
    }

    pub fn set_event_sink(&self, sink: EventSink) {
        *self.inner.sink.write() = Some(sink);
    }

    fn emit(&self, e: EngineEvent) {
        if let Some(s) = self.inner.sink.read().as_ref() {
            s(e);
        }
    }

    fn emit_progress(&self, force: bool) {
        let mut last = self.inner.last_emit.lock();
        if !force && last.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        *last = Some(Instant::now());
        drop(last);
        let p = self.progress();
        self.emit(EngineEvent::Progress(p));
    }

    /// Start background threads: scanner, workers, file watcher. Keep the handle alive.
    pub fn start(&self) -> Result<EngineHandle> {
        let mut threads = vec![];
        {
            let e = self.clone();
            threads.push(
                std::thread::Builder::new()
                    .name("findly-scan".into())
                    .spawn(move || e.scan_loop())?,
            );
        }
        for i in 0..MAX_WORKERS {
            let e = self.clone();
            threads.push(
                std::thread::Builder::new()
                    .name(format!("findly-worker-{i}"))
                    .spawn(move || e.worker_loop(i))?,
            );
        }
        if let Ok(w) = self.start_watcher(&mut threads) {
            *self.inner.watcher.lock() = Some(w);
        }
        // Catch up on anything that changed while the app was closed.
        for f in self.list_folders()? {
            if f.enabled {
                let _ = self.inner.scan_tx.send(f.id);
            }
        }
        Ok(EngineHandle {
            threads,
            engine: self.clone(),
        })
    }

    fn wake_workers(&self) {
        self.inner.wake.1.notify_all();
    }

    fn scan_loop(&self) {
        let mut conn = match self.conn() {
            Ok(c) => c,
            Err(e) => {
                tracing::error!(error = %e, "scanner could not open database");
                return;
            }
        };
        while !self.inner.control.shutdown.load(Ordering::Relaxed) {
            let Ok(folder_id) = self.inner.scan_rx.recv_timeout(Duration::from_millis(500)) else {
                continue;
            };
            // Coalesce duplicate requests.
            let mut ids = vec![folder_id];
            while let Ok(x) = self.inner.scan_rx.try_recv() {
                if !ids.contains(&x) {
                    ids.push(x);
                }
            }
            for id in ids {
                while self.inner.control.paused.load(Ordering::Relaxed)
                    && !self.inner.control.shutdown.load(Ordering::Relaxed)
                {
                    std::thread::sleep(Duration::from_millis(300));
                }
                self.inner
                    .control
                    .cancel_scan
                    .store(false, Ordering::SeqCst);
                let cfg = self.inner.config.read().indexer.clone();
                let path = repo::get_folder_path(&conn, id).ok();
                {
                    let mut p = self.inner.progress.lock();
                    p.state = "scanning".into();
                    p.scanning_folder = path.clone();
                    p.scanned = 0;
                }
                self.emit_progress(true);
                let res =
                    indexer::scan_folder(&mut conn, id, &cfg, &self.inner.control, &|n, _| {
                        self.inner.progress.lock().scanned = n;
                        self.wake_workers();
                        self.emit_progress(false);
                    });
                if let Err(e) = res {
                    tracing::warn!(folder_id = id, error = %e, "scan failed");
                    let _ = repo::set_folder_status(&conn, id, "error", Some(&e.user_message()));
                }
                self.inner.progress.lock().scanning_folder = None;
                self.emit(EngineEvent::FolderUpdated { folder_id: id });
                self.wake_workers();
            }
            self.refresh_state();
        }
    }

    fn refresh_state(&self) {
        let pending = self
            .conn()
            .and_then(|c| repo::pending_job_count(&c))
            .unwrap_or(0);
        let mut p = self.inner.progress.lock();
        p.pending = pending;
        p.state = if self.inner.control.paused.load(Ordering::Relaxed) {
            "paused".into()
        } else if p.scanning_folder.is_some() {
            "scanning".into()
        } else if pending > 0 {
            "indexing".into()
        } else if p.embeddings_pending > 0 && self.inner.embedder.read().is_some() {
            "embedding".into()
        } else {
            "idle".into()
        };
        drop(p);
        self.emit_progress(true);
    }

    fn worker_loop(&self, idx: usize) {
        let mut conn = match self.conn() {
            Ok(c) => c,
            Err(_) => return,
        };
        let mut idle_ticks = 0u32;
        while !self.inner.control.shutdown.load(Ordering::Relaxed) {
            if self.inner.control.paused.load(Ordering::Relaxed)
                || idx >= self.inner.active_workers.load(Ordering::Relaxed)
            {
                self.wait(Duration::from_millis(1000));
                continue;
            }
            let cfg = self.inner.config.read().indexer.clone();
            match repo::claim_job(&conn) {
                Ok(Some(job)) => {
                    idle_ticks = 0;
                    let file = repo::get_file(&conn, job.file_id).ok();
                    self.inner.progress.lock().current_file =
                        file.as_ref().map(|f| f.filename.clone());
                    let ocr = self.inner.ocr.read().clone();
                    let res = indexer::process_file(
                        &mut conn,
                        job.file_id,
                        &self.inner.registry,
                        Some(ocr.as_ref()),
                        &cfg,
                    );
                    match res {
                        Ok(outcome) => {
                            let _ = repo::complete_job(&conn, job.id);
                            if outcome != Outcome::Unchanged {
                                self.inner.control.bump();
                            }
                            self.inner.progress.lock().processed_session += 1;
                            let mut t = self.inner.processed_times.lock();
                            t.push_back(Instant::now());
                            while t.len() > 200 {
                                t.pop_front();
                            }
                        }
                        Err(e) => {
                            // Log the error kind and file id only – never file contents.
                            tracing::warn!(file_id = job.file_id, error = %e.user_message(), "indexing failed");
                            let _ = repo::fail_job(
                                &conn,
                                &job,
                                &e.user_message(),
                                indexer::retryable(&e),
                            );
                            self.inner.progress.lock().failed_session += 1;
                        }
                    }
                    if let Ok(n) = repo::pending_job_count(&conn) {
                        let mut p = self.inner.progress.lock();
                        p.pending = n;
                        if p.scanning_folder.is_none() {
                            p.state = "indexing".into();
                        }
                    }
                    self.emit_progress(false);
                    let pause = cfg.intensity.pause_between_files_ms();
                    if pause > 0 {
                        std::thread::sleep(Duration::from_millis(pause));
                    }
                }
                Ok(None) => {
                    // Queue empty → embed (worker 0 only; the model is internally parallel).
                    if idx == 0 {
                        if let Some(emb) = self.inner.embedder.read().clone() {
                            match indexer::embed_pending(&mut conn, emb.as_ref(), 32) {
                                Ok(n) if n > 0 => {
                                    self.inner.progress.lock().embedded_session += n as u64;
                                    self.inner.control.bump();
                                    self.update_embedding_backlog(&conn);
                                    self.emit_progress(false);
                                    continue;
                                }
                                Ok(_) => {}
                                Err(e) => tracing::warn!(error = %e, "embedding batch failed"),
                            }
                        }
                        if idle_ticks == 0 {
                            self.update_embedding_backlog(&conn);
                            self.inner.progress.lock().current_file = None;
                            self.refresh_state();
                            self.emit(EngineEvent::IndexChanged);
                            // Folder statuses: indexing → idle when their queue drains.
                            let _ = conn.execute(
                                "UPDATE folders SET status='idle', indexed_at=strftime('%s','now') WHERE status='indexing' AND NOT EXISTS
                                 (SELECT 1 FROM jobs j JOIN files f ON f.id=j.file_id WHERE f.folder_id=folders.id AND j.status IN ('pending','running'))",
                                [],
                            );
                        }
                    }
                    idle_ticks = idle_ticks.saturating_add(1);
                    self.wait(Duration::from_millis(if idle_ticks > 10 {
                        3000
                    } else {
                        500
                    }));
                }
                Err(e) => {
                    tracing::warn!(error = %e, "job claim failed");
                    self.wait(Duration::from_millis(1000));
                }
            }
        }
    }

    fn update_embedding_backlog(&self, conn: &Connection) {
        if let Some(emb) = self.inner.embedder.read().as_ref() {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(DISTINCT c.content_hash) FROM chunks c LEFT JOIN embeddings e
                     ON e.content_hash = c.content_hash AND e.model_id = ?1 WHERE e.content_hash IS NULL",
                    [emb.model_id()],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            self.inner.progress.lock().embeddings_pending = n;
        }
    }

    fn wait(&self, d: Duration) {
        let mut g = self.inner.wake.0.lock();
        self.inner.wake.1.wait_for(&mut g, d);
    }

    // ------------------------------------------------------------ file watcher

    fn start_watcher(
        &self,
        threads: &mut Vec<JoinHandle<()>>,
    ) -> Result<notify::RecommendedWatcher> {
        use notify::{RecursiveMode, Watcher};
        let (tx, rx) = unbounded::<PathBuf>();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                if matches!(ev.kind, notify::EventKind::Access(_)) {
                    return;
                }
                for p in ev.paths {
                    let _ = tx.send(p);
                }
            }
        })
        .map_err(|e| FindlyError::Other(format!("file watcher: {e}")))?;
        for f in self.list_folders()? {
            if f.enabled {
                let _ = watcher.watch(Path::new(&f.path), RecursiveMode::Recursive);
            }
        }
        let e = self.clone();
        threads.push(
            std::thread::Builder::new()
                .name("findly-watch".into())
                .spawn(move || e.watch_loop(rx))?,
        );
        Ok(watcher)
    }

    fn watch_loop(&self, rx: Receiver<PathBuf>) {
        let Ok(conn) = self.conn() else { return };
        let mut pending: HashSet<PathBuf> = HashSet::new();
        let mut first: Option<Instant> = None;
        while !self.inner.control.shutdown.load(Ordering::Relaxed) {
            match rx.recv_timeout(Duration::from_millis(400)) {
                Ok(p) => {
                    pending.insert(p);
                    first.get_or_insert_with(Instant::now);
                }
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            // Debounce: apply 1.5 s after the first event of a burst.
            if first.is_some_and(|t| t.elapsed() > Duration::from_millis(1500)) {
                let batch: Vec<PathBuf> = pending.drain().collect();
                first = None;
                let _ = self.apply_fs_changes(&conn, &batch);
            }
        }
    }

    fn apply_fs_changes(&self, conn: &Connection, paths: &[PathBuf]) -> Result<()> {
        let folders = repo::list_folders(conn)?;
        let cfg = self.inner.config.read().indexer.clone();
        let mut changed = false;
        for p in paths {
            let Some(folder) = folders
                .iter()
                .filter(|f| f.enabled && p.starts_with(&f.path))
                .max_by_key(|f| f.path.len())
            else {
                continue;
            };
            let root = Path::new(&folder.path);
            let rel_hidden = p.strip_prefix(root).ok().is_some_and(|r| {
                r.components().any(|c| {
                    let s = c.as_os_str().to_string_lossy();
                    (!cfg.index_hidden && s.starts_with('.'))
                        || cfg
                            .default_excluded_dirs
                            .iter()
                            .any(|d| d.eq_ignore_ascii_case(&s))
                })
            });
            if rel_hidden {
                continue;
            }
            match std::fs::symlink_metadata(p) {
                Ok(m) if m.is_file() => {
                    let ext = crate::classify::extension_of(&p.to_string_lossy());
                    let ex = indexer::Exclusions::load(conn, Some(folder.id), &cfg)?;
                    if ex.excludes_file(p, &ext) {
                        continue;
                    }
                    let gen: i64 = conn.query_row(
                        "SELECT scan_generation FROM folders WHERE id=?1",
                        [folder.id],
                        |r| r.get(0),
                    )?;
                    if indexer::upsert_file(conn, folder.id, root, p, &m, gen)? {
                        changed = true;
                    }
                }
                Ok(m) if m.is_dir() => {
                    // New directory (e.g. moved in): rescan the folder; cheap because unchanged files are skipped.
                    let _ = self.inner.scan_tx.send(folder.id);
                }
                Ok(_) => {}
                Err(_) => {
                    // Deleted or renamed away: remove the file or everything under the directory.
                    let s = p.to_string_lossy().to_string();
                    let sep = std::path::MAIN_SEPARATOR;
                    let n = conn.execute(
                        "DELETE FROM files WHERE canonical_path = ?1 OR substr(canonical_path, 1, length(?2)) = ?2",
                        rusqlite::params![s, format!("{s}{sep}")],
                    )?;
                    changed |= n > 0;
                }
            }
        }
        if changed {
            self.inner.control.bump();
            self.wake_workers();
            self.emit(EngineEvent::IndexChanged);
        }
        Ok(())
    }

    // ------------------------------------------------------------ folders

    pub fn add_folder(&self, path: &str) -> Result<repo::Folder> {
        let canon = paths::canonical_folder(path)?;
        let canon_s = canon.to_string_lossy().to_string();
        let conn = self.conn()?;
        // Overlapping folders would index files twice.
        for f in repo::list_folders(&conn)? {
            if canon.starts_with(&f.path) && canon_s != f.path {
                return Err(FindlyError::InvalidInput(format!(
                    "This folder is already included in {}",
                    f.path
                )));
            }
        }
        let id = repo::add_folder(&conn, &canon_s)?;
        // Child folders previously added separately are merged into the new parent.
        let children: Vec<i64> = repo::list_folders(&conn)?
            .into_iter()
            .filter(|f| f.id != id && Path::new(&f.path).starts_with(&canon))
            .map(|f| f.id)
            .collect();
        for c in children {
            conn.execute(
                "UPDATE files SET folder_id = ?1 WHERE folder_id = ?2",
                [id, c],
            )?;
            conn.execute("DELETE FROM folders WHERE id = ?1", [c])?;
        }
        if let Some(w) = self.inner.watcher.lock().as_mut() {
            use notify::Watcher;
            let _ = w.watch(&canon, notify::RecursiveMode::Recursive);
        }
        let _ = self.inner.scan_tx.send(id);
        self.emit(EngineEvent::FolderUpdated { folder_id: id });
        repo::list_folders(&conn)?
            .into_iter()
            .find(|f| f.id == id)
            .ok_or_else(|| FindlyError::NotFound("folder".into()))
    }

    pub fn remove_folder(&self, folder_id: i64) -> Result<()> {
        self.inner.control.cancel_scan.store(true, Ordering::SeqCst);
        let conn = self.conn()?;
        if let (Ok(p), Some(w)) = (
            repo::get_folder_path(&conn, folder_id),
            self.inner.watcher.lock().as_mut(),
        ) {
            use notify::Watcher;
            let _ = w.unwatch(Path::new(&p));
        }
        repo::remove_folder(&conn, folder_id)?;
        self.inner.control.bump();
        self.emit(EngineEvent::IndexChanged);
        Ok(())
    }

    pub fn set_folder_enabled(&self, folder_id: i64, enabled: bool) -> Result<()> {
        let conn = self.conn()?;
        repo::set_folder_enabled(&conn, folder_id, enabled)?;
        self.inner.control.bump();
        if enabled {
            let _ = self.inner.scan_tx.send(folder_id);
        }
        Ok(())
    }

    pub fn list_folders(&self) -> Result<Vec<repo::Folder>> {
        repo::list_folders(&self.inner.search_conn.lock())
    }

    /// Rescan a folder. With `force`, all files are re-extracted (e.g. after enabling OCR).
    pub fn reindex_folder(&self, folder_id: i64, force: bool) -> Result<()> {
        let conn = self.conn()?;
        if force {
            conn.execute(
                "UPDATE files SET extractor_version = 0, file_hash = NULL WHERE folder_id = ?1",
                [folder_id],
            )?;
        }
        let _ = self.inner.scan_tx.send(folder_id);
        Ok(())
    }

    pub fn rescan_all(&self) -> Result<()> {
        for f in self.list_folders()? {
            if f.enabled {
                let _ = self.inner.scan_tx.send(f.id);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ control

    pub fn pause(&self) {
        self.inner.control.paused.store(true, Ordering::SeqCst);
        self.refresh_state();
    }
    pub fn resume(&self) {
        self.inner.control.paused.store(false, Ordering::SeqCst);
        self.wake_workers();
        self.refresh_state();
    }
    /// Stop the current scan and drop all queued work. Already-indexed content stays searchable.
    pub fn cancel(&self) -> Result<()> {
        self.inner.control.cancel_scan.store(true, Ordering::SeqCst);
        while self.inner.scan_rx.try_recv().is_ok() {}
        let conn = self.conn()?;
        conn.execute("DELETE FROM jobs WHERE status = 'pending'", [])?;
        conn.execute(
            "UPDATE folders SET status='paused' WHERE status IN ('scanning','indexing')",
            [],
        )?;
        self.refresh_state();
        Ok(())
    }
    pub fn retry_failed(&self) -> Result<usize> {
        let n = repo::retry_failed(&self.conn()?)?;
        self.wake_workers();
        Ok(n)
    }

    pub fn progress(&self) -> Progress {
        let mut p = self.inner.progress.lock().clone();
        p.workers = self.inner.active_workers.load(Ordering::Relaxed);
        let t = self.inner.processed_times.lock();
        if t.len() >= 2 {
            let span = t
                .back()
                .unwrap()
                .duration_since(*t.front().unwrap())
                .as_secs_f32()
                .max(0.5);
            if t.back().unwrap().elapsed() < Duration::from_secs(10) {
                p.files_per_minute = (t.len() as f32 - 1.0) / span * 60.0;
            }
        }
        if self.inner.control.paused.load(Ordering::Relaxed) {
            p.state = "paused".into();
        }
        p
    }

    /// Block until the queue is drained (CLI, tests, benchmarks).
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(300));
        while start.elapsed() < timeout {
            let busy_scan = self.inner.progress.lock().scanning_folder.is_some()
                || !self.inner.scan_rx.is_empty();
            let pending = self
                .conn()
                .and_then(|c| repo::pending_job_count(&c))
                .unwrap_or(1);
            let emb_pending = self.inner.embedder.read().is_some() && {
                let c = self.conn();
                c.map(|c| {
                    self.update_embedding_backlog(&c);
                    self.inner.progress.lock().embeddings_pending > 0
                })
                .unwrap_or(false)
            };
            if !busy_scan && pending == 0 && !emb_pending {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    // ------------------------------------------------------------ search

    pub fn search(
        &self,
        query_text: &str,
        opts: &SearchOptions,
        tz_offset_minutes: i32,
    ) -> Result<SearchResponse> {
        if query_text.len() > 1000 {
            return Err(FindlyError::InvalidInput("query too long".into()));
        }
        let offset = FixedOffset::east_opt(tz_offset_minutes.clamp(-14 * 60, 14 * 60) * 60)
            .unwrap_or(FixedOffset::east_opt(0).unwrap());
        let now = chrono::Utc::now();
        let version = self.inner.control.index_version.load(Ordering::Relaxed);
        let key = format!(
            "{tz_offset_minutes}|{}|{}",
            query_text.trim(),
            serde_json::to_string(opts).unwrap_or_default()
        );
        if !opts.record_history && !opts.bypass_cache {
            let c = self.inner.cache.lock();
            if c.0 == version {
                if let Some(hit) = c.1.get(&key) {
                    return Ok(hit.clone());
                }
            }
        }
        self.refresh_vectors_if_stale();
        let cfg = self.inner.config.read().clone();
        let q = query::parse(query_text, now, offset);
        let emb = self.inner.embedder.read().clone();
        let vecs = self.inner.vectors.read().clone();
        let ctx = SearchContext {
            ranking: &cfg.ranking,
            embedder: emb.as_deref(),
            vectors: vecs.as_deref(),
            now: now.timestamp(),
            offset,
        };
        let mut opts = opts.clone();
        opts.record_history &= cfg.privacy.keep_search_history;
        let resp = search::search(&self.inner.search_conn.lock(), &q, &opts, &ctx)?;
        let mut c = self.inner.cache.lock();
        if c.0 != version {
            c.1.clear();
            c.2.clear();
            c.0 = version;
        }
        if c.1.insert(key.clone(), resp.clone()).is_none() {
            c.2.push_back(key);
        }
        while c.2.len() > 64 {
            if let Some(old) = c.2.pop_front() {
                c.1.remove(&old);
            }
        }
        Ok(resp)
    }

    fn refresh_vectors_if_stale(&self) {
        let Some(emb) = self.inner.embedder.read().clone() else {
            return;
        };
        let conn = self.inner.search_conn.lock();
        let stale = match self.inner.vectors.read().as_ref() {
            None => true,
            Some(v) => {
                // Cheap check, at most once per index version.
                let ver = self.inner.control.index_version.load(Ordering::Relaxed);
                ver != self.inner.model_loaded_version.load(Ordering::Relaxed)
                    && v.is_stale(&conn).unwrap_or(true)
            }
        };
        if stale {
            if let Ok(v) = VectorIndex::load(&conn, emb.model_id()) {
                *self.inner.vectors.write() = Some(Arc::new(v));
            }
        }
        self.inner.model_loaded_version.store(
            self.inner.control.index_version.load(Ordering::Relaxed),
            Ordering::Relaxed,
        );
    }

    // ------------------------------------------------------------ files

    pub fn list_files(&self, q: &repo::FileListQuery) -> Result<Vec<repo::FileRecord>> {
        repo::list_files(&self.inner.search_conn.lock(), q)
    }
    pub fn get_file(&self, id: i64) -> Result<repo::FileRecord> {
        repo::get_file(&self.inner.search_conn.lock(), id)
    }
    pub fn file_content(&self, id: i64, limit: i64) -> Result<Vec<repo::ChunkView>> {
        repo::file_chunks(&self.inner.search_conn.lock(), id, limit.clamp(1, 500))
    }
    pub fn duplicates(&self, id: i64) -> Result<Vec<repo::FileRecord>> {
        repo::duplicates_of(&self.inner.search_conn.lock(), id)
    }
    pub fn remove_file_from_index(&self, id: i64) -> Result<()> {
        let conn = self.conn()?;
        // Exclude it so the next scan doesn't add it back.
        let f = repo::get_file(&conn, id)?;
        repo::add_exclusion(&conn, Some(f.folder_id), "path", &f.path)?;
        repo::remove_file(&conn, id)?;
        self.inner.control.bump();
        Ok(())
    }
    pub fn set_starred(&self, id: i64, starred: bool) -> Result<()> {
        repo::set_starred(&self.conn()?, id, starred)?;
        self.inner.control.bump();
        Ok(())
    }
    pub fn feedback(
        &self,
        file_id: i64,
        query_id: Option<i64>,
        query_text: &str,
        value: i64,
    ) -> Result<()> {
        let q = query::parse(
            query_text,
            chrono::Utc::now(),
            FixedOffset::east_opt(0).unwrap(),
        );
        repo::add_feedback(&self.conn()?, file_id, query_id, &q.normalized, value)?;
        self.inner.control.bump();
        Ok(())
    }

    /// Resolve a file id to a path the OS may open. Only indexed files inside an enabled,
    /// still-registered folder are allowed — the UI cannot ask us to open arbitrary paths.
    pub fn authorized_path(&self, id: i64) -> Result<PathBuf> {
        let conn = self.inner.search_conn.lock();
        let f = repo::get_file(&conn, id)?;
        let root = repo::get_folder_path(&conn, f.folder_id)?;
        let p = PathBuf::from(&f.path);
        if !paths::is_within(Path::new(&root), &p) {
            return Err(FindlyError::PathNotIndexed);
        }
        let canon = paths::dunce_canonicalize(&p)?;
        if !canon.starts_with(&root) {
            return Err(FindlyError::PathNotIndexed);
        }
        Ok(canon)
    }

    /// Image bytes for preview (indexed images only, ≤ 20 MB).
    pub fn preview_image(&self, id: i64) -> Result<(String, Vec<u8>)> {
        let f = self.get_file(id)?;
        if f.category != "image" {
            return Err(FindlyError::InvalidInput("not an image".into()));
        }
        let p = self.authorized_path(id)?;
        let len = std::fs::metadata(&p)?.len();
        if len > 20 * 1024 * 1024 {
            return Err(FindlyError::InvalidInput(
                "image too large to preview".into(),
            ));
        }
        let mime = f
            .mime_type
            .unwrap_or_else(|| "application/octet-stream".into());
        if !mime.starts_with("image/") || mime.contains("svg") {
            return Err(FindlyError::InvalidInput("unsupported preview type".into()));
        }
        Ok((mime, std::fs::read(p)?))
    }

    pub fn recent_searches(&self, limit: i64) -> Result<Vec<repo::HistoryEntry>> {
        repo::recent_searches(&self.inner.search_conn.lock(), limit)
    }
    pub fn clear_history(&self) -> Result<()> {
        repo::clear_history(&self.conn()?)
    }

    // ------------------------------------------------------------ settings / admin

    pub fn config(&self) -> AppConfig {
        self.inner.config.read().clone()
    }
    pub fn set_config(&self, cfg: AppConfig) -> Result<()> {
        let mut cfg = cfg;
        cfg.indexer.max_file_size_mb = cfg.indexer.max_file_size_mb.clamp(1, 4096);
        cfg.indexer.max_chunks_per_file = cfg.indexer.max_chunks_per_file.clamp(10, 100_000);
        cfg.privacy.telemetry_enabled = false; // not implemented in this build
        config::save(&self.conn()?, &cfg)?;
        let ocr: Arc<dyn OcrEngine> = Arc::new(TesseractCli::new(
            cfg.indexer.tesseract_path.as_deref(),
            &cfg.indexer.ocr_languages,
        ));
        if self.inner.ocr_override.read().is_none() {
            *self.inner.ocr.write() = ocr;
        }
        self.inner.active_workers.store(
            cfg.indexer.intensity.workers().min(MAX_WORKERS),
            Ordering::Relaxed,
        );
        let model_changed = cfg.active_model != self.inner.config.read().active_model;
        *self.inner.config.write() = cfg;
        if model_changed {
            self.try_load_model();
        }
        self.inner.control.bump();
        self.wake_workers();
        Ok(())
    }

    /// Use a platform OCR engine instead of the Tesseract command-line tool.
    pub fn set_ocr_engine(&self, engine: Arc<dyn OcrEngine>) {
        *self.inner.ocr_override.write() = Some(engine.clone());
        *self.inner.ocr.write() = engine;
    }

    pub fn ocr_available(&self) -> bool {
        self.inner.ocr.read().available()
    }

    pub fn exclusions(&self) -> Result<Vec<repo::Exclusion>> {
        repo::list_exclusions(&self.inner.search_conn.lock())
    }
    pub fn add_exclusion(&self, folder_id: Option<i64>, kind: &str, value: &str) -> Result<()> {
        let conn = self.conn()?;
        repo::add_exclusion(&conn, folder_id, kind, value)?;
        // Apply immediately to already-indexed files.
        match kind {
            "extension" => {
                let v = value.trim_start_matches('.').to_lowercase();
                conn.execute(
                    "DELETE FROM files WHERE extension = ?1 AND (?2 IS NULL OR folder_id = ?2)",
                    rusqlite::params![v, folder_id],
                )?;
            }
            "path" => {
                let sep = std::path::MAIN_SEPARATOR;
                conn.execute(
                    "DELETE FROM files WHERE canonical_path = ?1 OR substr(canonical_path,1,length(?2)) = ?2",
                    rusqlite::params![value, format!("{}{sep}", value.trim_end_matches(['/', '\\']))],
                )?;
            }
            _ => {}
        }
        self.inner.control.bump();
        Ok(())
    }
    pub fn remove_exclusion(&self, id: i64) -> Result<()> {
        repo::remove_exclusion(&self.conn()?, id)?;
        self.rescan_all()
    }

    pub fn stats(&self) -> Result<repo::IndexStats> {
        repo::stats(&self.inner.search_conn.lock())
    }
    pub fn errors(&self, limit: i64) -> Result<Vec<repo::IndexError>> {
        repo::index_errors(&self.inner.search_conn.lock(), limit)
    }

    pub fn storage(&self) -> Result<StorageInfo> {
        let dir_size = |p: &Path| -> u64 {
            walkdir::WalkDir::new(p)
                .into_iter()
                .flatten()
                .filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum()
        };
        let db_files: u64 = ["index.db", "index.db-wal", "index.db-shm"]
            .iter()
            .filter_map(|n| std::fs::metadata(self.inner.data_dir.join(n)).ok())
            .map(|m| m.len())
            .sum();
        Ok(StorageInfo {
            data_dir: self.inner.data_dir.display().to_string(),
            database_bytes: db_files,
            models_bytes: dir_size(&self.inner.data_dir.join("models")),
        })
    }

    /// Delete the entire local index (the user's files are untouched).
    pub fn delete_index(&self, include_settings: bool) -> Result<()> {
        self.cancel()?;
        let conn = self.inner.search_conn.lock();
        repo::wipe(&conn, include_settings)?;
        drop(conn);
        if include_settings {
            *self.inner.config.write() = AppConfig::default();
        }
        *self.inner.vectors.write() = None;
        self.inner.control.bump();
        self.emit(EngineEvent::IndexChanged);
        Ok(())
    }

    // ------------------------------------------------------------ models

    pub fn models(&self) -> Vec<ModelStatus> {
        let active = self.inner.config.read().active_model.clone();
        embed::catalog()
            .into_iter()
            .map(|spec| ModelStatus {
                installed: embed::is_installed(&self.inner.data_dir, &spec),
                active: active.as_deref() == Some(spec.id.as_str()),
                runtime_available: embed::runtime_compiled(),
                path: embed::model_dir(&self.inner.data_dir, &spec.id)
                    .display()
                    .to_string(),
                spec,
            })
            .collect()
    }

    pub fn semantic_ready(&self) -> bool {
        self.inner.embedder.read().is_some()
    }

    #[cfg(feature = "download")]
    pub fn install_model(&self, id: &str, progress: &dyn Fn(u64, u64)) -> Result<()> {
        let spec = embed::find_spec(id)?;
        embed::download(&self.inner.data_dir, &spec, progress)
    }

    pub fn activate_model(&self, id: Option<&str>) -> Result<()> {
        if let Some(id) = id {
            let spec = embed::find_spec(id)?;
            if !embed::is_installed(&self.inner.data_dir, &spec) {
                return Err(FindlyError::Model("model is not installed".into()));
            }
        }
        let mut cfg = self.config();
        cfg.active_model = id.map(String::from);
        self.set_config(cfg)
    }

    pub fn remove_model(&self, id: &str) -> Result<()> {
        if self.config().active_model.as_deref() == Some(id) {
            self.activate_model(None)?;
        }
        let conn = self.conn()?;
        conn.execute("DELETE FROM embeddings WHERE model_id = ?1", [id])?;
        embed::remove(&self.inner.data_dir, id)
    }

    /// Install an embedder directly (tests, alternative runtimes).
    pub fn set_embedder(&self, e: Option<Arc<dyn Embedder>>) {
        *self.inner.embedder.write() = e;
        *self.inner.vectors.write() = None;
        self.inner.control.bump();
        self.wake_workers();
    }

    fn try_load_model(&self) {
        let active = self.inner.config.read().active_model.clone();
        let loaded: Option<Arc<dyn Embedder>> = active
            .and_then(|id| embed::find_spec(&id).ok())
            .and_then(|spec| match embed::load(&self.inner.data_dir, &spec) {
                Ok(Some(e)) => Some(Arc::from(e)),
                Ok(None) => None,
                Err(e) => {
                    tracing::warn!(error = %e, "embedding model failed to load");
                    None
                }
            });
        self.set_embedder(loaded);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StorageInfo {
    pub data_dir: String,
    pub database_bytes: u64,
    pub models_bytes: u64,
}
