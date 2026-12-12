# FINDLY for Android

FINDLY on Android searches the phone's own files, fully offline, with the same engine as the desktop app.

## How it works on a phone

- **File access:** Android has no folder picker that gives apps real file paths. FINDLY asks once for
  *All files access* (Android 11+) or storage permission (Android 10 and older), then you choose folders:
  Downloads, Documents, Screenshots, WhatsApp documents and images, or any path.
  FINDLY only ever reads the folders you choose.
- **Text in images:** Google ML Kit text recognition runs on the phone (the model is bundled in the APK; no network).
  Images over 16 megapixels are skipped to avoid running out of memory.
- **Opening and sharing:** files are handed to other apps through a content URI (FileProvider), read-only.
  "Show in folder" is replaced by **Share**.
- **Battery:** indexing defaults to the *Low* intensity on phones. Android pauses apps in the background,
  so indexing continues the next time FINDLY is open; the queue is never lost.
- **Not on Android yet:** semantic search model, global shortcut, quick-search window.

## Building

Run **Actions → Release Android app** on GitHub. It builds an APK for 64-bit ARM phones, signs it with the
keystore stored in the `ANDROID_KEYSTORE_BASE64` and `ANDROID_KEYSTORE_PASSWORD` secrets, and attaches it to
the `v<version>` release.

**Keep the keystore safe.** Android only installs an update over an existing FINDLY if both were signed with
the same keystore. If it is lost, everyone has to uninstall and reinstall (losing their index).

## Updates

Raise `"version"` in `apps/desktop/src-tauri/tauri.conf.json`, then run both **Release Windows update** and
**Release Android app**. On Android, FINDLY checks the latest GitHub release and shows a *Download* banner when
a newer APK is available. Opening the downloaded file installs it over the old version and keeps the index.

## Code map

- `apps/desktop/src-tauri/plugins/findly-mobile/`: Rust API and the Kotlin library (`FindlyPlugin.kt`) for storage
  access, opening/sharing files, ML Kit OCR and opening links. Called only from Rust; nothing is exposed to the webview.
- `apps/desktop/src-tauri/src/lib.rs`: desktop-only features behind `#[cfg(desktop)]`, Android behind `#[cfg(mobile)]`.
- `apps/desktop/src-tauri/tauri.android.conf.json`: single window and no desktop updater on Android.
- `apps/desktop/src/lib/layout.ts` and `components/PreviewPane.tsx`: the phone layout (menu drawer, full-screen previews, back button).
