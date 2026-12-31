# 2026-12-31 — Editing several blocks at once: the design and its four steps

- **Who:** the owner and an agent (Claude Code)
- **Goal:** changes that need several edits can be made in the app

## Done

- What the app did, tried through its own methods on a chain of three blocks: the table in [ADR 0125](../decisions/0125-edits-are-kept-the-run-follows.md)'s Context. Two ways to lose edits found.
- Step 1 built: what it does and leaves out is in the ADR's [Built](../decisions/0125-edits-are-kept-the-run-follows.md#built) section.
- Steps 2, 3 and 4 built, in the same section: the ADR is done.
- Found on the way and fixed: a rewind in a model on several clocks did not put back table rows as blocks had last taken them.

## Decided

- The owner accepted ADR 0125 with its three recommendations.

## Left open

- The owner to try it in the window.

## Notes for the next session

- `DiagramTab::settle` is the one place where an edited model reaches the run or waits; `DiagramTab::base` gives the document with what changed on the run since. A new kind of edit goes through `handle`, `edit_inside` or `change_file`.
- `SimApp::entry_of`, `level`, `diagram_of` and `definition_of` read the document; `Live::model` is what runs.
- `undo::canvas_state` must restore everything an edit can change: `undoing_any_edits_gives_the_first_file_again` tries random edits.
- `simsandbox_session::problems::problems` gives everything wrong with a model; `simsandbox_file::problems` is what sets aside and loads again. A new kind of error with a path that `set_aside` does not know ends the list there: add its part.
- `Diagram::new` still gives `dangling` wires; whoever draws calls `keep_ports`, `keep_broken`, then `mark_problems`, in that order.
- An edit reaches the run by `DiagramTab::settle`, `Check`, `checked`, then `Outcome::Apply`, `Session::pass_on` and `take_over`. In the app's tests an edit waits for its check; set `diagram.impatient` to test what happens meanwhile, and call `poll`.
- `Simulator::go_on_from` must restore whatever a block or the simulator keeps between steps: `an_edit_that_changes_nothing_gives_the_same_bits` tries every example. A new kind of kept state goes into `Point` and `RunFrom` too.
- A new offer goes into `offers.rs`: `Looking::of` picks by what the problem is of, and `ran` gives a block as it is in the running version.
- `Document::opened` marks a file opened without running: an empty model stands in for the run.
