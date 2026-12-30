# 2026-12-30 — Plugin packages of models

- **Who:** the owner and an agent (Claude Code)
- **Goal:** build step 1 of [ADR 0123](../decisions/0123-plugin-manifest-and-contract.md) once accepted

## Done

- Plugins listed in a model, their models used by name, described and tested, from the file, the command line, Python and the app ([guide](../guides/plugins.md)).

## Decided

- [ADR 0123](../decisions/0123-plugin-manifest-and-contract.md) accepted with its four recommendations. Changed while building: a plugin's model is named by `model`, not `type`; the hash covers what is used, not the whole manifest; a test's expected values are in the manifest.

## Left open

- Step 2, blocks in WebAssembly ([STATUS](../STATUS.md#next-up), item 1).
- **Add plugin…** has not been tried in the window: its folder dialog is not covered by tests, the edit behind it is.

## Notes for the next session

- A plugin's model is held in `BlockEntry` as `model` (`sp.damped`) with the package's folder in `package`, found as the file is read. `BlockEntry::model_file` gives the file; `definition_name` says whether `model` is one defined in the file. Use these two, not `model.is_some()`.
- Found, older than this work: see the unwired study input in STATUS's [known limitations](../STATUS.md#known-limitations).
