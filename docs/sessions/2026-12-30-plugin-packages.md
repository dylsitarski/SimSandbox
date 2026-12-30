# 2026-12-30 — Plugin packages: models, then blocks

- **Who:** the owner and an agent (Claude Code)
- **Goal:** build steps 1 and 2 of [ADR 0123](../decisions/0123-plugin-manifest-and-contract.md) once accepted

## Done

- Plugins listed in a model, their models used by name, described and tested, from the file, the command line, Python and the app ([guide](../guides/plugins.md)).
- Blocks in WebAssembly, the same ways: `crates/simsandbox-plugins`, three example packages, the checks and limits.

## Decided

- [ADR 0123](../decisions/0123-plugin-manifest-and-contract.md) accepted with its four recommendations. Changed while building: a plugin's model is named by `model`, not `type`; the hash covers what is used, not the whole manifest; a test's expected values are in the manifest. What step 2 settled is in the ADR's Built section.

## Left open

- Step 3, views in WebAssembly ([STATUS](../STATUS.md#next-up), item 1). `spikes/wasm-plugin` has a working one; remove the spike and its workflow with it.
- **Stop the plugin** and the menu's blocks have not been tried in the window.
- **Add plugin…** has not been tried in the window: its folder dialog is not covered by tests, the edit behind it is.

## Notes for the next session

- A model's registry is `packages::types_of(registry, file)` (or `types_of_text`): use it before `registry.build` or `info` on a file's blocks. Cheap when the file lists no plugins.
- `wasmtime` and `simsandbox-compiled` pin one Cranelift between them: bump both together.
- `limits::stop()` ends every plugin call in the process, so tests that use it share one test function.
- A plugin's model is held in `BlockEntry` as `model` (`sp.damped`) with the package's folder in `package`, found as the file is read. `BlockEntry::model_file` gives the file; `definition_name` says whether `model` is one defined in the file. Use these two, not `model.is_some()`.
- Found, older than this work: see the unwired study input in STATUS's [known limitations](../STATUS.md#known-limitations).
