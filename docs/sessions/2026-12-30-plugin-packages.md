# 2026-12-30 — Plugin packages: models, blocks, views

- **Who:** the owner and an agent (Claude Code)
- **Goal:** build steps 1 to 3 of [ADR 0123](../decisions/0123-plugin-manifest-and-contract.md) once accepted

## Done

- Plugins listed in a model, their models used by name, described and tested, from the file, the command line, Python and the app ([guide](../guides/plugins.md)).
- Blocks in WebAssembly, the same ways: `crates/simsandbox-plugins`, three example packages, the checks and limits.
- Views in WebAssembly, each example with one: a globe turned by dragging (C++), a spring (C), a path (Rust). The spike `spikes/wasm-plugin` and its workflow removed.
- The owner opened the satellite and it did not move: formulas of the time were taken as having nothing in time, in the app, in studies and as used models. Fixed; the plugins' examples are now also run through the app in its tests.

## Decided

- [ADR 0123](../decisions/0123-plugin-manifest-and-contract.md) accepted with its four recommendations. Changed while building: a plugin's model is named by `model`, not `type`; the hash covers what is used, not the whole manifest; a test's expected values are in the manifest. What steps 2 and 3 settled is in the ADR's Built section.
- [ADR 0124](../decisions/0124-formulas-of-time-run-in-time.md): a block that reads the time runs in time.

## Left open

- Step 4, a template and a guide for authors ([STATUS](../STATUS.md#next-up), item 1).
- **Stop the plugin**, the menu's blocks and views, and turning a plugin's view have not been tried in the window.
- **Add plugin…** has not been tried in the window: its folder dialog is not covered by tests, the edit behind it is.

## Notes for the next session

- A model's registry is `packages::types_of(registry, file)` (or `types_of_text`): use it before `registry.build` or `info` on a file's blocks. Cheap when the file lists no plugins.
- A model's view types are `plugins::view_types(registry, file)`; in the app and `render`, `Views::of_model` sets them before `open` or `set_entries`.
- `wasmtime` and `simsandbox-compiled` pin one Cranelift between them: bump both together.
- `limits::stop()` ends every plugin call in the process, so tests that use it share one test function.
- A plugin's model is held in `BlockEntry` as `model` (`sp.damped`) with the package's folder in `package`, found as the file is read. `BlockEntry::model_file` gives the file; `definition_name` says whether `model` is one defined in the file. Use these two, not `model.is_some()`.
- Found, older than this work: see the unwired study input in STATUS's [known limitations](../STATUS.md#known-limitations).
