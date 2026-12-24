# 2026-12-23 — ADR 0118 step 6: filters, probes and the recorder in Definitions; the Inspector removed

- **Who:** owner and agent (Claude Code)
- **Goal:** install the Python package so its tests run here, then build ADR 0118 step 6, the last of its order of work.

## Done

- The Python package installed in the container (`python3 -m pip install "./python[test]"` from the repository root, as CI does); its tests pass. `cargo fmt` in `python/` fixed two formatting differences CI's check of that workspace reports.
- ADR 0118 step 6, as its Built section lists: a filter's, a probe's and the recorder's settings in Definitions (their windows and the Data window gone; **Data…** a menu); several blocks and blocks inside used models or studies in Definitions; the Inspector pane removed, an old arrangement's `inspector` read as Definitions; headless definitions of `probe:NAME`, `filter:NAME` and `recorder` (CLI and Python).
- 2026-12-24, the owner's follow-up: the Python install added to the environment's setup script (after the Xvfb packages, skipped without the checkout; unproven until a fresh container is built), and the Inspector's modules renamed: `src/params.rs`, `app/values.rs`, `app/values/intent.rs` (ADR 0118's Built section).
- Fixed on the way: the layout check dropped saved `overview` and `definitions` tabs with a warning.
- The app's `--window signals` option removed with the Data window.

## Decided

- Nothing new: ADR 0118 point 6 as accepted. The Inspector's view of every block's parameters at once is not kept; Find and the Overview are its replacement, as the ADR says.

## Left open

- The plugin interface (STATUS, Next up item 4; Q28, Q37).

## Notes for the next session

- Run the Python tests from the repository root (`python3 -m pytest python/tests`): inside `python/`, the source package shadows the installed one and `_native` is not found. Reinstall (`python3 -m pip install "./python[test]"`, a few minutes) after changing the crates it uses.
- `python/` is its own Cargo workspace: run `cargo fmt` and `cargo clippy --all-targets -- -D warnings` there too.
- The running model's probes and recorder are `Model::probes` and `Model::recorder` in the app (`live.rs`), not `file.controls`: the latter lagged in a test after a canvas edit.
