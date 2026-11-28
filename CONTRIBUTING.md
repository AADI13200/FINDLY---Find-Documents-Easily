# Contributing

- `cargo fmt --all && cargo clippy --workspace -- -D warnings && cargo test -p findly-core` must pass.
- Frontend: `cd apps/desktop && npm run build` must pass (type-checks with `tsc -b`).
- Ranking changes need before/after `findly eval` reports in the PR.
- New file formats: implement `extract::Extractor`, register it in `Registry::default()`, add tests (including a corrupted sample), and bump `EXTRACTOR_VERSION` if existing output changes.
- Schema changes: add a new migration file. Never edit a released one.
- Never log file contents, and never add network calls to `findly-core` outside `embed::download`.
