# 2026-12-31 — Editing several blocks at once: the design and step 1

- **Who:** the owner and an agent (Claude Code)
- **Goal:** changes that need several edits can be made in the app

## Done

- What the app did, tried through its own methods on a chain of three blocks: the table in [ADR 0125](../decisions/0125-edits-are-kept-the-run-follows.md)'s Context. Two ways to lose edits found.
- Step 1 built: what it does and leaves out is in the ADR's [Built](../decisions/0125-edits-are-kept-the-run-follows.md#built) section.

## Decided

- The owner accepted ADR 0125 with its three recommendations.

## Left open

- Steps 2 to 4 ([Next up](../STATUS.md#next-up)). Until step 2, a file saved while it does not run cannot be opened in the app.
- The owner to try it in the window.

## Notes for the next session

- `DiagramTab::settle` is the one place where an edited model reaches the run or waits; `DiagramTab::base` gives the document with what changed on the run since. A new kind of edit goes through `handle`, `edit_inside` or `change_file`.
- `SimApp::entry_of`, `level`, `diagram_of` and `definition_of` read the document; `Live::model` is what runs.
- `undo::canvas_state` must restore everything an edit can change: `undoing_any_edits_gives_the_first_file_again` tries random edits.
