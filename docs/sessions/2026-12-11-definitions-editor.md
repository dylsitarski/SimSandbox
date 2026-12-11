# 2026-12-11 — Definitions as the block editor; the mechanism editor shows the selection; ADR 0116 finished

- **Who:** owner and an agent (Claude Code)
- **Goal:** decide where blocks are edited and how the mechanism editor stays focused; finish ADR 0116 with its docs; build ADR 0118 step 1.

## Done

- [ADR 0118](../decisions/0118-definitions-is-the-block-editor.md) written and accepted: a double-click opens a node's definition; Definitions is where a block is edited; the Inspector retires once empty; Controls and Definitions share the left dock as tabs.
- [ADR 0119](../decisions/0119-mechanism-editor-shows-the-selection.md) written and accepted, answering Q70.
- ADR 0116 step 6: the guide [Building a mechanism by sketching](../guides/building-a-mechanism.md), linked from the mechanisms reference and the headless guide, which now lists `ports` and `show`. ADR 0116's order of work is done.
- ADR 0118 step 1, as its Built section lists: the double-click, Show definition for every block, Enter its model for a study, the left dock's tabs, undo from any pane.

## Decided

- Owner: a double-click opens Definitions, and Definitions becomes the main place to edit within a block type, with equations and the other editors moved there (ADR 0118 points 1–2).
- Owner: Controls and Definitions are tabs of the left dock, not Definitions under Controls, which is too narrow (ADR 0118 point 6).
- Owner: the mechanism's information is not a tree grouping bodies with joints. Bodies may carry several joints, and loops must fit later.
- Owner, on the agent's recommendation: bodies and joints are selected apart in the editor, which shows only the selection. The file keeps one row per body and the joint it hangs by, which is exact for a tree. Joints that close loops will be rows of their own when loops are built (ADR 0119).

## Left open

- ADR 0118 steps 2–6, with step 4 as ADR 0119's.

## Notes for the next session

- Undo was handled in the Diagram tab's code, working only while the diagram was drawn; ADR 0118 step 1 moved it to `SimApp::shortcuts`.
- The Inspector is a third tab of the left stack (a deviation, in ADR 0118's Built section): Controls and the Inspector are no longer seen together by default.
- `simsandbox check FILE | head` panics on the broken pipe (`print_json` in `simsandbox-cli/src/main.rs`): harmless, but noisy.
- The guide's Python example was run as written (scratch files only). A body on a turning joint with its mass at the pin and no inertia is refused by `add_block`.
- Repeat copies every column, `start` included, so a chain whose first link starts turned curls into a spiral.
