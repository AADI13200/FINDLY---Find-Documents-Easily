//! Typed command surface shared by the Tauri IPC layer and the CLI dev bridge.
//! Every command has a validated, `deny_unknown_fields` argument struct.

use crate::config::AppConfig;
use crate::db::repo::FileListQuery;
use crate::engine::Engine;
use crate::error::{FindlyError, Result};
use crate::search::SearchOptions;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    query: String,
    #[serde(default)]
    options: SearchOptions,
    #[serde(default)]
    tz_offset_minutes: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathArg {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Toggle {
    id: i64,
    value: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reindex {
    id: i64,
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExclusionArgs {
    folder_id: Option<i64>,
    kind: String,
    value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FeedbackArgs {
    file_id: i64,
    query_id: Option<i64>,
    query: String,
    value: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContentArgs {
    id: i64,
    #[serde(default = "default_limit")]
    limit: i64,
}
fn default_limit() -> i64 {
    100
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Limit {
    #[serde(default = "default_limit")]
    limit: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteIndex {
    include_settings: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelArg {
    id: Option<String>,
}

fn args<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T> {
    let v = if v.is_null() { json!({}) } else { v };
    serde_json::from_value(v).map_err(|e| FindlyError::InvalidInput(e.to_string()))
}

fn ok<T: serde::Serialize>(t: T) -> Result<Value> {
    serde_json::to_value(t).map_err(|e| FindlyError::Other(e.to_string()))
}

/// Names of all commands (for capability docs / tests).
pub const COMMANDS: &[&str] = &[
    "search",
    "add_folder",
    "remove_folder",
    "set_folder_enabled",
    "list_folders",
    "reindex_folder",
    "rescan_all",
    "pause",
    "resume",
    "cancel",
    "retry_failed",
    "progress",
    "stats",
    "errors",
    "list_files",
    "get_file",
    "file_content",
    "duplicates",
    "preview_image",
    "remove_file",
    "set_starred",
    "feedback",
    "recent_searches",
    "clear_history",
    "get_config",
    "set_config",
    "list_exclusions",
    "add_exclusion",
    "remove_exclusion",
    "storage",
    "delete_index",
    "models",
    "activate_model",
    "remove_model",
    "capabilities",
];

pub fn dispatch(engine: &Engine, cmd: &str, a: Value) -> Result<Value> {
    match cmd {
        "search" => {
            let a: SearchArgs = args(a)?;
            ok(engine.search(&a.query, &a.options, a.tz_offset_minutes)?)
        }
        "add_folder" => ok(engine.add_folder(&args::<PathArg>(a)?.path)?),
        "remove_folder" => ok(engine.remove_folder(args::<Id>(a)?.id)?),
        "set_folder_enabled" => {
            let t: Toggle = args(a)?;
            ok(engine.set_folder_enabled(t.id, t.value)?)
        }
        "list_folders" => ok(engine.list_folders()?),
        "reindex_folder" => {
            let r: Reindex = args(a)?;
            ok(engine.reindex_folder(r.id, r.force)?)
        }
        "rescan_all" => ok(engine.rescan_all()?),
        "pause" => {
            engine.pause();
            ok(())
        }
        "resume" => {
            engine.resume();
            ok(())
        }
        "cancel" => ok(engine.cancel()?),
        "retry_failed" => ok(engine.retry_failed()?),
        "progress" => ok(engine.progress()),
        "stats" => ok(engine.stats()?),
        "errors" => ok(engine.errors(args::<Limit>(a)?.limit.clamp(1, 1000))?),
        "list_files" => ok(engine.list_files(&args::<FileListQuery>(a)?)?),
        "get_file" => ok(engine.get_file(args::<Id>(a)?.id)?),
        "file_content" => {
            let c: ContentArgs = args(a)?;
            ok(engine.file_content(c.id, c.limit)?)
        }
        "duplicates" => ok(engine.duplicates(args::<Id>(a)?.id)?),
        "preview_image" => {
            use base64::Engine as _;
            let (mime, bytes) = engine.preview_image(args::<Id>(a)?.id)?;
            ok(
                json!({ "data_url": format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)) }),
            )
        }
        "remove_file" => ok(engine.remove_file_from_index(args::<Id>(a)?.id)?),
        "set_starred" => {
            let t: Toggle = args(a)?;
            ok(engine.set_starred(t.id, t.value)?)
        }
        "feedback" => {
            let f: FeedbackArgs = args(a)?;
            ok(engine.feedback(f.file_id, f.query_id, &f.query, f.value)?)
        }
        "recent_searches" => ok(engine.recent_searches(args::<Limit>(a)?.limit.clamp(1, 100))?),
        "clear_history" => ok(engine.clear_history()?),
        "get_config" => ok(engine.config()),
        "set_config" => ok(engine.set_config(args::<AppConfig>(a)?)?),
        "list_exclusions" => ok(engine.exclusions()?),
        "add_exclusion" => {
            let x: ExclusionArgs = args(a)?;
            ok(engine.add_exclusion(x.folder_id, &x.kind, &x.value)?)
        }
        "remove_exclusion" => ok(engine.remove_exclusion(args::<Id>(a)?.id)?),
        "storage" => ok(engine.storage()?),
        "delete_index" => ok(engine.delete_index(args::<DeleteIndex>(a)?.include_settings)?),
        "models" => ok(engine.models()),
        "activate_model" => ok(engine.activate_model(args::<ModelArg>(a)?.id.as_deref())?),
        "remove_model" => {
            let m: ModelArg = args(a)?;
            ok(
                engine
                    .remove_model(&m.id.ok_or_else(|| FindlyError::InvalidInput("id".into()))?)?,
            )
        }
        "capabilities" => ok(json!({
            "ocr": engine.ocr_available(),
            "semantic": engine.semantic_ready(),
            "onnx_runtime": crate::embed::runtime_compiled(),
            "model_download": cfg!(feature = "download"),
            "supported_extensions": crate::extract::Registry::default().supported_extensions(),
            "version": env!("CARGO_PKG_VERSION"),
        })),
        _ => Err(FindlyError::InvalidInput(format!("unknown command {cmd}"))),
    }
}
