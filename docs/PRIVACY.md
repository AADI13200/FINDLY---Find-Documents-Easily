# Privacy design

The user-facing policy template is `apps/web/public/privacy.html`. This document lists the technical guarantees and where each is enforced in the code.

| Guarantee | Enforcement |
|---|---|
| Only user-chosen folders are read | `Engine::add_folder` → `paths::canonical_folder` (absolute, canonical, not a drive root); the scanner never leaves the root (`path.starts_with(root)` check) |
| Original files are never modified | Extractors only call read APIs (`File::open`, `fs::read`, zip readers); no write, rename or delete call targets user paths |
| Nothing in a file is executed | No macro, script or OLE evaluation; HTML scripts are stripped; OCR runs an external engine on the *image* with fixed arguments |
| No content leaves the device | The only HTTP client is `embed::download` (feature `download`, called only from the *Download model* button) plus the Tauri updater (user-initiated check) |
| No telemetry | None implemented; `PrivacyConfig::telemetry_enabled` is forced to `false` |
| Logs never contain file contents | Errors are mapped to `FindlyError::user_message()`; tracing records file ids and error kinds only |
| Users can remove data | Remove folder (cascade delete), remove file (plus an exclusion so it isn't re-added), clear history, delete the whole index (`repo::wipe` + `VACUUM`) |
| Sensitive metadata minimised | EXIF GPS coordinates are deliberately not stored |
| Optional cloud LLM | Not implemented. The config fields exist so any future feature is off by default and records explicit consent |
