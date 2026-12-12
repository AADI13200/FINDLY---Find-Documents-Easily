//! FINDLY app shell for desktop (Windows/macOS/Linux) and Android.
//!
//! The webview never touches the filesystem: it calls `findly_call` (validated by
//! `findly_core::api`) and a handful of OS actions that only accept *file ids* already in
//! the index, never raw paths.

use findly_core::{api, Engine, EngineEvent, EngineHandle};
use serde::Serialize;
use serde_json::Value;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

#[cfg(desktop)]
use tauri::WebviewWindow;
#[cfg(desktop)]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
#[cfg(desktop)]
use tauri_plugin_opener::OpenerExt;

struct AppState {
    engine: Engine,
    _handle: Mutex<Option<EngineHandle>>,
    #[cfg(desktop)]
    shortcut: Mutex<Option<Shortcut>>,
}

pub const DEFAULT_GLOBAL_SHORTCUT: &str = "CmdOrCtrl+Shift+F";

/// Links FINDLY may open in the browser (release downloads only).
const ALLOWED_LINK_PREFIX: &str = "https://github.com/AADI13200/FINDLY---Find-Documents-Easily/";

// ------------------------------------------------------------------ engine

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
async fn file_path(state: State<'_, Arc<AppState>>, id: i64) -> Result<String, String> {
    state
        .engine
        .authorized_path(id)
        .map(|p| p.display().to_string())
        .map_err(|e| e.user_message())
}

// ------------------------------------------------------------------ platform info

#[derive(Serialize)]
struct PlatformInfo {
    os: &'static str,
    mobile: bool,
    /// App version from tauri.conf.json (what releases are tagged with).
    version: String,
}

#[tauri::command]
fn platform_info(app: AppHandle) -> PlatformInfo {
    PlatformInfo {
        os: std::env::consts::OS,
        mobile: cfg!(mobile),
        version: app.package_info().version.to_string(),
    }
}

#[derive(Serialize)]
struct FolderSuggestion {
    label: &'static str,
    path: String,
}

#[derive(Serialize)]
struct StorageInfo {
    /// Whether FINDLY may read shared storage (always true on desktop).
    granted: bool,
    root: String,
    /// Common folders that exist on this device, for one-tap adding.
    suggestions: Vec<FolderSuggestion>,
}

fn suggestions_under(
    root: &std::path::Path,
    candidates: &[(&'static str, &str)],
) -> Vec<FolderSuggestion> {
    candidates
        .iter()
        .map(|(label, rel)| (*label, root.join(rel)))
        .filter(|(_, p)| p.is_dir())
        .map(|(label, p)| FolderSuggestion {
            label,
            path: p.display().to_string(),
        })
        .collect()
}

#[tauri::command]
fn storage_status(_app: AppHandle) -> Result<StorageInfo, String> {
    #[cfg(mobile)]
    {
        let s = tauri_plugin_findly_mobile::storage_status(&_app)?;
        let root = std::path::PathBuf::from(&s.root);
        let suggestions = if s.granted {
            suggestions_under(
                &root,
                &[
                    ("Downloads", "Download"),
                    ("Documents", "Documents"),
                    ("Screenshots", "Pictures/Screenshots"),
                    ("Screenshots", "DCIM/Screenshots"),
                    (
                        "WhatsApp documents",
                        "Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Documents",
                    ),
                    (
                        "WhatsApp images",
                        "Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Images",
                    ),
                    ("Telegram", "Download/Telegram"),
                    ("Camera photos", "DCIM/Camera"),
                ],
            )
        } else {
            vec![]
        };
        Ok(StorageInfo {
            granted: s.granted,
            root: s.root,
            suggestions,
        })
    }
    #[cfg(desktop)]
    {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let suggestions = suggestions_under(
            &home,
            &[
                ("Documents", "Documents"),
                ("Downloads", "Downloads"),
                ("Desktop", "Desktop"),
                ("Pictures", "Pictures"),
            ],
        );
        Ok(StorageInfo {
            granted: true,
            root: home.display().to_string(),
            suggestions,
        })
    }
}

#[tauri::command]
fn request_storage_access(_app: AppHandle) -> Result<(), String> {
    #[cfg(mobile)]
    return tauri_plugin_findly_mobile::request_storage(&_app);
    #[cfg(desktop)]
    Ok(())
}

// ------------------------------------------------------------------ file actions

#[tauri::command]
async fn open_file(app: AppHandle, state: State<'_, Arc<AppState>>, id: i64) -> Result<(), String> {
    let path = state
        .engine
        .authorized_path(id)
        .map_err(|e| e.user_message())?;
    // Opening hands the file to another app; FINDLY itself never executes it.
    #[cfg(mobile)]
    {
        let mime = state.engine.get_file(id).ok().and_then(|f| f.mime_type);
        return tauri_plugin_findly_mobile::open_file(
            &app,
            &path.to_string_lossy(),
            mime.as_deref(),
        );
    }
    #[cfg(desktop)]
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
    #[cfg(mobile)]
    {
        let _ = (app, path);
        return Err("Showing a file in its folder isn't available on Android.".into());
    }
    #[cfg(desktop)]
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn share_file(
    _app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: i64,
) -> Result<(), String> {
    let path = state
        .engine
        .authorized_path(id)
        .map_err(|e| e.user_message())?;
    #[cfg(mobile)]
    {
        let mime = state.engine.get_file(id).ok().and_then(|f| f.mime_type);
        return tauri_plugin_findly_mobile::share_file(
            &_app,
            &path.to_string_lossy(),
            mime.as_deref(),
        );
    }
    #[cfg(desktop)]
    {
        let _ = path;
        Err("Sharing is available on Android.".into())
    }
}

#[tauri::command]
fn open_external(_app: AppHandle, url: String) -> Result<(), String> {
    if !url.starts_with(ALLOWED_LINK_PREFIX) {
        return Err("This link is not allowed.".into());
    }
    #[cfg(mobile)]
    return tauri_plugin_findly_mobile::open_url(&_app, &url);
    #[cfg(desktop)]
    _app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ models (desktop only)

#[tauri::command]
async fn install_model(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    #[cfg(desktop)]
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
    #[cfg(mobile)]
    {
        let _ = (app, state, id);
        Err("Semantic search is not available on Android yet.".into())
    }
}

// ------------------------------------------------------------------ updates

#[derive(Serialize)]
struct UpdateInfo {
    version: String,
}

/// Desktop: signed self-update from the latest GitHub release.
/// Android checks GitHub from the UI and downloads the new APK in the browser.
#[tauri::command]
async fn check_update(_app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    #[cfg(desktop)]
    {
        use tauri_plugin_updater::UpdaterExt;
        let update = _app
            .updater()
            .map_err(|e| e.to_string())?
            .check()
            .await
            .map_err(|e| e.to_string())?;
        Ok(update.map(|u| UpdateInfo { version: u.version }))
    }
    #[cfg(mobile)]
    Ok(None)
}

#[tauri::command]
async fn install_update(_app: AppHandle) -> Result<(), String> {
    #[cfg(desktop)]
    {
        use tauri_plugin_updater::UpdaterExt;
        let updater = _app.updater().map_err(|e| e.to_string())?;
        if let Some(update) = updater.check().await.map_err(|e| e.to_string())? {
            update
                .download_and_install(|_, _| {}, || {})
                .await
                .map_err(|e| e.to_string())?;
            _app.restart();
        }
        Ok(())
    }
    #[cfg(mobile)]
    Err("Updates on Android are installed from the downloaded APK.".into())
}

// ------------------------------------------------------------------ windows & shortcut

#[tauri::command]
async fn set_global_shortcut(
    _app: AppHandle,
    state: State<'_, Arc<AppState>>,
    accelerator: String,
) -> Result<(), String> {
    #[cfg(desktop)]
    {
        register_shortcut(&_app, &state, &accelerator)?;
        let mut cfg = state.engine.config();
        cfg.global_shortcut = Some(accelerator);
        state.engine.set_config(cfg).map_err(|e| e.user_message())
    }
    #[cfg(mobile)]
    {
        let _ = (state, accelerator);
        Err("Global shortcuts are a desktop feature.".into())
    }
}

#[tauri::command]
fn show_main(app: AppHandle, query: Option<String>) {
    if let Some(q) = app.get_webview_window("quick") {
        let _ = q.hide();
    }
    if let Some(w) = app.get_webview_window("main") {
        #[cfg(desktop)]
        {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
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

#[cfg(desktop)]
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

#[cfg(desktop)]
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

// ------------------------------------------------------------------ Android OCR

/// Text recognition with Google ML Kit, on the device (no network).
#[cfg(target_os = "android")]
struct AndroidOcr(AppHandle);

#[cfg(target_os = "android")]
impl findly_core::extract::OcrEngine for AndroidOcr {
    fn name(&self) -> &str {
        "ml-kit"
    }
    fn available(&self) -> bool {
        true
    }
    fn recognize(&self, path: &std::path::Path) -> findly_core::Result<String> {
        // Phones have little memory per app: very large photos are skipped rather than
        // risking FINDLY being closed by the system.
        if let Ok(size) = imagesize::size(path) {
            if (size.width as u64) * (size.height as u64) > 16_000_000 {
                return Err(findly_core::FindlyError::Extraction(
                    "Image too large for text recognition on this phone".into(),
                ));
            }
        }
        tauri_plugin_findly_mobile::recognize_text(&self.0, &path.to_string_lossy())
            .map_err(findly_core::FindlyError::Extraction)
    }
}

// ------------------------------------------------------------------ entry point

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "warn".into()))
        .try_init();

    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_main(app.clone(), None)
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_quick(app);
                    }
                })
                .build(),
        );

    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_findly_mobile::init())
        .setup(|app| {
            let platform_dir = app.path().app_data_dir().ok();
            let data_dir = findly_core::paths::data_dir(platform_dir);
            let engine = Engine::open(&data_dir).map_err(|e| e.user_message())?;
            let handle = app.handle().clone();
            engine.set_event_sink(Arc::new(move |e: EngineEvent| {
                let _ = handle.emit("findly://event", &e);
            }));

            #[cfg(target_os = "android")]
            {
                engine.set_ocr_engine(Arc::new(AndroidOcr(app.handle().clone())));
                // Be gentle on battery by default on phones.
                let mut cfg = engine.config();
                if engine.list_folders().map(|f| f.is_empty()).unwrap_or(false)
                    && cfg.indexer.intensity == findly_core::config::Intensity::Balanced
                {
                    cfg.indexer.intensity = findly_core::config::Intensity::Low;
                    let _ = engine.set_config(cfg);
                }
            }

            let running = engine.start().map_err(|e| e.user_message())?;
            let state = Arc::new(AppState {
                engine,
                _handle: Mutex::new(Some(running)),
                #[cfg(desktop)]
                shortcut: Mutex::new(None),
            });

            #[cfg(desktop)]
            {
                let accel = state
                    .engine
                    .config()
                    .global_shortcut
                    .unwrap_or_else(|| DEFAULT_GLOBAL_SHORTCUT.into());
                if let Err(e) = register_shortcut(app.handle(), &state, &accel) {
                    tracing::warn!("{e}");
                }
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
            }

            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            findly_call,
            file_path,
            platform_info,
            storage_status,
            request_storage_access,
            open_file,
            reveal_file,
            share_file,
            open_external,
            install_model,
            check_update,
            install_update,
            set_global_shortcut,
            show_main,
            hide_quick
        ])
        .run(tauri::generate_context!())
        .expect("error while running FINDLY");
}
