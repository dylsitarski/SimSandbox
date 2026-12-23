# 2026-12-23 — ADR 0118 steps 4–5: the mechanism editor shows the selection; the model's own definition, pins and Find

- **Who:** owner with an agent (Claude Code)
- **Goal:** build ADR 0118 step 4, then step 5 (the model's, a view's and a draft's definition; pins on every value row; Find in the top bar). Step 4 is [ADR 0119](../decisions/0119-mechanism-editor-shows-the-selection.md)'s order of work: bodies and joints selected apart in the sketch, only the selected part's settings and ports beside it, the tree graph and the combined ports list gone.

## Done

- As [ADR 0118](../decisions/0118-definitions-is-the-block-editor.md)'s Built section, step 4, lists:
  - `Part` in `simsandbox-mech/src/sketch.rs`, with `Handle::part`, `joint_at`, `part_at` and `grab` by part;
  - `sketch_paint` marks the selected part and draws its handles only;
  - `part_panel` in `simsandbox-app/src/app/definitions.rs`, `part_details` in `mechanism.rs`;
  - `definition::part_of` replacing `body_row`.
- The mechanisms reference ("In the app", Ports) and the building-a-mechanism guide describe the selection.
- Step 5, as ADR 0118's Built section lists: `model_definition`, `view_definition` and `draft_definition` in Definitions; pins in the Overview (`overview::pin`) and on the mechanism's own values; Find (`app/find.rs`); `definition::model_definition` headless, with `explain --definition ""` and `Model.definition()`.

## Decided

- The table of all bodies stays in Definitions, folded, until ADR 0118 step 6 retires the Inspector (ADR 0119 point 1 keeps it until then); its opened row went, since the selected body's settings show under the sketch.
- Remove, Repeat and Delete act on a selected body; a joint is removed with its body (one row, ADR 0119 point 2).

## Left open

- ADR 0118 step 6 (STATUS, Next up item 4).
- The Python package was then installed in the container (`python3 -m pip install "./python[test]"` from the repository root, as CI does; run `pytest python/tests` from the root, since inside `python/` the source package shadows the installed one). All Python tests pass. `cargo fmt` in `python/` (its own workspace, which the root `cargo fmt --all` does not reach) fixed two formatting differences in `python/src/lib.rs` from earlier commits.
- No command-line flag selects a body or joint, so a screenshot shows the mechanism with nothing selected; the tests draw each part.

## Notes for the next session

- Removing `bodies_graph` from `definitions.rs` by cutting up to `body_ports` also cut `port_tags`, which sat between them; it was restored from git. Check what lies between two functions before cutting a span.
- The mechanism's own parameters are those `part_of` assigns to no body or joint, not inputs and not formulas. They apply as typed through `apply_changes`, like the Inspector's values, not as file edits.
- egui's context locks are not reentrant: `ctx.input(...)` inside `ctx.data_mut(...)` deadlocks (a test caught it in `go_to`). Read the clock first.
- A press on Find's list takes the keyboard from the field, so the list stays open while the pointer is over where it was drawn (its rect kept in egui's memory).
- Units in the panel come from `ParamRow::unit` as the session writes it (`g` is in `m/s^2`, not `m/s²`).
