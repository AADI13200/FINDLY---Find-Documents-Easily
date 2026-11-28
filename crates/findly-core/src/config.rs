//! User-tunable configuration, persisted as JSON in the `settings` table.

use crate::db::repo;
use crate::error::Result;
use crate::rank::RankingConfig;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Intensity {
    /// One worker, pauses between files. For battery / background use.
    Low,
    /// Half the cores (min 1, max 4).
    Balanced,
    /// All but one core.
    High,
}

impl Intensity {
    pub fn workers(self) -> usize {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        match self {
            Intensity::Low => 1,
            Intensity::Balanced => (cores / 2).clamp(1, 4),
            Intensity::High => cores.saturating_sub(1).max(1),
        }
    }
    pub fn pause_between_files_ms(self) -> u64 {
        match self {
            Intensity::Low => 150,
            Intensity::Balanced => 10,
            Intensity::High => 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexerConfig {
    /// Files larger than this have metadata indexed but content skipped.
    pub max_file_size_mb: u64,
    pub intensity: Intensity,
    /// Following symlinks can escape the selected folder or loop; off by default.
    pub follow_symlinks: bool,
    pub index_hidden: bool,
    pub ocr_enabled: bool,
    /// Optional explicit path to the tesseract binary; otherwise looked up next to the app, then on PATH.
    pub tesseract_path: Option<String>,
    /// Tesseract language codes, e.g. "eng+deu".
    pub ocr_languages: String,
    /// Directory names always skipped (matched case-insensitively, anywhere in the tree).
    pub default_excluded_dirs: Vec<String>,
    pub max_chunks_per_file: usize,
}

impl Default for IndexerConfig {
    fn default() -> Self {
        Self {
            max_file_size_mb: 100,
            intensity: Intensity::Balanced,
            follow_symlinks: false,
            index_hidden: false,
            ocr_enabled: true,
            tesseract_path: None,
            ocr_languages: "eng".into(),
            default_excluded_dirs: [
                ".git",
                "node_modules",
                "__pycache__",
                ".venv",
                "venv",
                "target",
                ".cache",
                ".Trash",
                "$RECYCLE.BIN",
                "System Volume Information",
                ".idea",
                ".vscode",
                "dist",
                "build",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            max_chunks_per_file: 2000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PrivacyConfig {
    /// Telemetry is not implemented in this build; the flag exists so the UI can state it is off.
    pub telemetry_enabled: bool,
    /// Optional LLM-assisted search. Disabled by default; requires explicit consent.
    pub llm_assist_enabled: bool,
    pub llm_assist_consented_at: Option<i64>,
    pub keep_search_history: bool,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            telemetry_enabled: false,
            llm_assist_enabled: false,
            llm_assist_consented_at: None,
            keep_search_history: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub indexer: IndexerConfig,
    pub ranking: RankingConfig,
    pub privacy: PrivacyConfig,
    /// "system" | "light" | "dark"
    pub theme: Option<String>,
    /// BCP-47 UI language; None = follow OS.
    pub locale: Option<String>,
    pub global_shortcut: Option<String>,
    pub active_model: Option<String>,
}

const KEY: &str = "app_config";

pub fn load(conn: &Connection) -> Result<AppConfig> {
    Ok(repo::get_setting(conn, KEY)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub fn save(conn: &Connection, cfg: &AppConfig) -> Result<()> {
    let s =
        serde_json::to_string(cfg).map_err(|e| crate::error::FindlyError::Other(e.to_string()))?;
    repo::set_setting(conn, KEY, &s)
}
