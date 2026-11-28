# Installing FINDLY

## Windows 10 / 11

1. Download `FINDLY_x.y.z_x64-setup.exe` from the [releases page](https://github.com/findly-app/findly/releases/latest).
2. Run it. It installs for your user account only, so no administrator rights are needed. (`FINDLY_x.y.z_x64_en-US.msi` is available for managed deployments.)
3. Start FINDLY and click **Add folders**. Choose the folders you want to search, such as Documents, Downloads, Desktop or a project folder.
4. Start searching right away; results improve as indexing completes. The status at the bottom left of the sidebar shows progress.

**Optional:**
- *Settings → AI models → Download* adds semantic search (~135 MB, one-time download, then fully offline).
- Press **Ctrl+Shift+F** anywhere to open quick search. You can change the shortcut in *Settings → Keyboard shortcuts*.

**System requirements:** Windows 10 (1809+) or 11, 64-bit, 8 GB RAM recommended, and WebView2 (installed automatically if missing).

## Uninstalling

Use *Settings → Apps → FINDLY → Uninstall*. To remove the index as well, delete `%APPDATA%\app.findly.desktop`, or use *Settings → Storage & index → Delete index* before uninstalling. Your own files are never affected.

## macOS and Linux

Not yet distributed. The app builds from source on both: see the README's development quick start.
