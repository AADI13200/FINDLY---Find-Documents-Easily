//! FINDLY platform services for Android.
//!
//! Android doesn't let Rust open other apps, ask for storage permission or use the
//! system's on-device text recognition, so a small Kotlin library (`android/`) does that.
//! Everything here is called from Rust; nothing is exposed to the webview.
//! On other platforms the functions return an error and the plugin does nothing.

use serde::{Deserialize, Serialize};
#[cfg(target_os = "android")]
use tauri::Manager;
use tauri::{
    plugin::{Builder, TauriPlugin},
    AppHandle, Runtime,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageStatus {
    /// "All files access" (Android 11+) or storage permission (Android 10 and older) granted.
    pub granted: bool,
    /// Shared storage root, usually `/storage/emulated/0`.
    pub root: String,
}

#[derive(Deserialize)]
struct OcrResult {
    text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PathArgs<'a> {
    path: &'a str,
    mime: Option<&'a str>,
}

#[derive(Serialize)]
struct UrlArgs<'a> {
    url: &'a str,
}

#[cfg(target_os = "android")]
struct Handle<R: Runtime>(tauri::plugin::PluginHandle<R>);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("findly-mobile")
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            {
                let handle = _api.register_android_plugin("app.findly.mobile", "FindlyPlugin")?;
                _app.manage(Handle(handle));
            }
            Ok(())
        })
        .build()
}

#[cfg(target_os = "android")]
fn call<R: Runtime, T: serde::de::DeserializeOwned>(
    app: &AppHandle<R>,
    command: &str,
    payload: impl Serialize,
) -> Result<T, String> {
    let handle = app
        .try_state::<Handle<R>>()
        .ok_or_else(|| "FINDLY Android services are not available".to_string())?;
    handle
        .0
        .run_mobile_plugin(command, payload)
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
fn call<R: Runtime, T: serde::de::DeserializeOwned>(
    _app: &AppHandle<R>,
    _command: &str,
    _payload: impl Serialize,
) -> Result<T, String> {
    Err("Only available on Android".into())
}

// Commands without a result resolve with nothing; accept any (or no) value.
type Empty = serde::de::IgnoredAny;

pub fn storage_status<R: Runtime>(app: &AppHandle<R>) -> Result<StorageStatus, String> {
    call(app, "storageStatus", ())
}

/// Opens Android's "All files access" screen (or the permission prompt on Android 10 and older).
pub fn request_storage<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    call::<R, Empty>(app, "requestStorage", ()).map(|_| ())
}

/// Opens a file in the user's chosen app via a content URI (FileProvider). FINDLY never executes it.
pub fn open_file<R: Runtime>(
    app: &AppHandle<R>,
    path: &str,
    mime: Option<&str>,
) -> Result<(), String> {
    call::<R, Empty>(app, "openFile", PathArgs { path, mime }).map(|_| ())
}

/// Shares a file through Android's share sheet.
pub fn share_file<R: Runtime>(
    app: &AppHandle<R>,
    path: &str,
    mime: Option<&str>,
) -> Result<(), String> {
    call::<R, Empty>(app, "shareFile", PathArgs { path, mime }).map(|_| ())
}

/// Recognises text in an image with ML Kit, entirely on the device.
pub fn recognize_text<R: Runtime>(app: &AppHandle<R>, path: &str) -> Result<String, String> {
    call::<R, OcrResult>(app, "recognizeText", PathArgs { path, mime: None }).map(|r| r.text)
}

/// Opens a web link in the browser (used to download app updates).
pub fn open_url<R: Runtime>(app: &AppHandle<R>, url: &str) -> Result<(), String> {
    call::<R, Empty>(app, "openUrl", UrlArgs { url }).map(|_| ())
}
