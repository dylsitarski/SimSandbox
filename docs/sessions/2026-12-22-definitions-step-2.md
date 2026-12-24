# 2026-12-22 — ADR 0118 steps 2–3: a block's intent and parameters in Definitions; equations edited in place

- **Who:** owner and an agent (Claude Code)
- **Goal:** build ADR 0118 steps 2 (Definitions shows the selected block's intent, parameters and interface; the Inspector's selected section goes) and 3 (equations edited in place; continued 2026-12-23).

## Done

- ADR 0118 step 2, as its Built section lists: `block_intent` and `block_parameters` in `simsandbox-app/src/app/inspector.rs`, used by the Definitions pane; one heading per block; the read-only parameter list gone; the Inspector points to Definitions for one block of the model.
- The mechanisms and typed-equations references say where a block is edited now.
- ADR 0118 step 3 (2026-12-23), as its Built section lists: `equation_text` in `simsandbox-app/src/app/editors.rs` draws the block's equations in place; `error_at` marks a mistake's line and column; the window kept for New model and blocks inside used models.

## Decided

- The Inspector keeps its selected section for what Definitions cannot show yet (several blocks, blocks inside used models or studies, drafts), so nothing becomes unreachable before steps 5–6.
- The interface buttons stay with what the block does, at the top (recorded as a deviation in ADR 0118).
- The equation window stays for blocks inside a used model (a deviation in ADR 0118 step 3).
- The owner decided New model should not type equations: it opens an empty model, built on the diagram like any other. The equations block's default input became `input u = 0`, since a block added alone otherwise stayed a draft and Definitions could not show it.

## Left open

- ADR 0118 steps 4–6 (STATUS, Next up item 4); Definitions reaching inside used models, which would retire the equation window for their blocks.

## Notes for the next session

- The session started in a new container: the branch was intact on the remote, but the Python package was not installed (`maturin develop` and `pip install ".[test]"` in `python/` before running its tests).
- The equation text has a fixed id (`editors::EQUATION_TEXT`), so a test can focus it; only one is drawn at a time.
- The test helper `painted` (`simsandbox-app/src/app/tests.rs`) collects the text a frame paints, for checking what a pane shows and in what order.
