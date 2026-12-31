# 2026-12-31 — Editing several blocks at once: the design

- **Who:** the owner and an agent (Claude Code)
- **Goal:** changes that need several edits can be made in the app

## Done

- What the app does today, tried through its own methods on a chain of three blocks: the table in [ADR 0125](../decisions/0125-edits-are-kept-the-run-follows.md)'s Context. Two ways to lose edits found ([known limitations](../STATUS.md#known-limitations)).
- ADR 0125 proposed.

## Decided

- Nothing yet: the ADR waits for the owner, with three choices.

## Left open

- The owner's answer; then step 1, before the plugin processes.

## Notes for the next session

- Edits reach the model by four paths: `DiagramTab::handle` (keeps drafts), `DiagramTab::edit_inside` and `move_use` (refuse), `SimApp::apply_equations` (refuses, opens the file anew), `SimApp::rebuild` (refuses). `saved_text` writes the running session's file, never the draft.
