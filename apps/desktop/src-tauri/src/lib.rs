//! FINDLY desktop shell. The webview never touches the filesystem: it calls
//! `findly_call` (validated by `findly_core::api`) and a handful of OS actions that only
//! accept *file ids* already in the index, never raw paths.

use findly_core::{api, Engine, EngineEvent, EngineHandle};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_opener::OpenerExt;

struct AppState {
    engine: Engine,
    _handle: Mutex<Option<EngineHandle>>,
    shortcut: Mutex<Option<Shortcut>>,
}

pub const DEFAULT_GLOBAL_SHORTCUT: &str = "CmdOrCtrl+Shift+F";

#[tauri::command]
async fn findly_call(
    state: State<'_, Arc<AppState>>,
    cmd: String,
    args: Value,
) -> Result<Value, String> {
    if cmd.len() > 64 {
        return Err("invalid command".into());
    }
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        api::dispatch(&engine, &cmd, args).map_err(|e| e.user_message())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_file(app: AppHandle, state: State<'_, Arc<AppState>>, id: i64) -> Result<(), String> {
    let path = state
        .engine
        .authorized_path(id)
        .map_err(|e| e.user_message())?;
    // Opening hands the file to the OS default application; FINDLY itself never executes it.
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn reveal_file(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: i64,
) -> Result<(), String> {
    let path = state
        .engine
        .authorized_path(id)
        .map_err(|e| e.user_message())?;
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn file_path(state: State<'_, Arc<AppState>>, id: i64) -> Result<String, String> {
    state
        .engine
        .authorized_path(id)
        .map(|p| p.display().to_string())
        .map_err(|e| e.user_message())
}

#[tauri::command]
async fn install_model(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    #[cfg(feature = "semantic")]
    {
        let engine = state.engine.clone();
        let app2 = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            engine.install_model(&id, &|done, total| {
                let _ = app2.emit(
                    "findly://model-progress",
                    serde_json::json!({ "id": id, "done": done, "total": total }),
                );
            })?;
            engine.activate_model(Some(&id))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.user_message())
    }
    #[cfg(not(feature = "semantic"))]
    {
        let _ = (app, state, id);
        Err("This build was compiled without semantic search.".into())
    }
}

#[tauri::command]
async fn set_global_shortcut(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    accelerator: String,
) -> Result<(), String> {
    register_shortcut(&app, &state, &accelerator)?;
    let mut cfg = state.engine.config();
    cfg.global_shortcut = Some(accelerator);
    state.engine.set_config(cfg).map_err(|e| e.user_message())
}

#[tauri::command]
fn show_main(app: AppHandle, query: Option<String>) {
    if let Some(q) = app.get_webview_window("quick") {
        let _ = q.hide();
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        if let Some(q) = query {
            let _ = w.emit("findly://search", q);
        }
    }
}

#[tauri::command]
fn hide_quick(app: AppHandle) {
    if let Some(q) = app.get_webview_window("quick") {
        let _ = q.hide();
    }
}

fn toggle_quick(app: &AppHandle) {
    let Some(w): Option<WebviewWindow> = app.get_webview_window("quick") else {
        return;
    };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
    } else {
        let _ = w.center();
        let _ = w.show();
        let _ = w.set_focus();
        let _ = w.emit("findly://quick-opened", ());
    }
}

fn register_shortcut(app: &AppHandle, state: &AppState, accelerator: &str) -> Result<(), String> {
    let new: Shortcut = accelerator
        .parse()
        .map_err(|_| format!("“{accelerator}” is not a valid shortcut"))?;
    let gs = app.global_shortcut();
    if let Some(old) = state.shortcut.lock().unwrap().take() {
        let _ = gs.unregister(old);
    }
    gs.register(new).map_err(|e| {
        format!("Could not register {accelerator}: it may be used by another app ({e})")
    })?;
    *state.shortcut.lock().unwrap() = Some(new);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "warn".into()))
        .init();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_main(app.clone(), None)
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_quick(app);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let platform_dir = app.path().app_data_dir().ok();
            let data_dir = findly_core::paths::data_dir(platform_dir);
            let engine = Engine::open(&data_dir).map_err(|e| e.user_message())?;
            let handle = app.handle().clone();
            engine.set_event_sink(Arc::new(move |e: EngineEvent| {
                let _ = handle.emit("findly://event", &e);
            }));
            let running = engine.start().map_err(|e| e.user_message())?;
            let accel = engine
                .config()
                .global_shortcut
                .unwrap_or_else(|| DEFAULT_GLOBAL_SHORTCUT.into());
            let state = Arc::new(AppState {
                engine,
                _handle: Mutex::new(Some(running)),
                shortcut: Mutex::new(None),
            });
            if let Err(e) = register_shortcut(app.handle(), &state, &accel) {
                tracing::warn!("{e}");
            }
            app.manage(state);
            // Closing the main window quits FINDLY. Without this, the hidden quick-search
            // window keeps the process alive with no visible window, and the
            // single-instance guard then swallows every later launch.
            if let Some(main) = app.get_webview_window("main") {
                let handle = app.handle().clone();
                main.on_window_event(move |ev| {
                    if let tauri::WindowEvent::CloseRequested { .. } = ev {
                        handle.exit(0);
                    }
                });
            }
            // Hide the quick window when it loses focus, like a launcher.
            if let Some(q) = app.get_webview_window("quick") {
                let q2 = q.clone();
                q.on_window_event(move |ev| {
                    if let tauri::WindowEvent::Focused(false) = ev {
                        let _ = q2.hide();
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            findly_call,
            open_file,
            reveal_file,
            file_path,
            install_model,
            set_global_shortcut,
            show_main,
            hide_quick
        ])
        .run(tauri::generate_context!())
        .expect("error while running FINDLY");
}
