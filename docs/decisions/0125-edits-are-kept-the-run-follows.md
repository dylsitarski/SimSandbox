# 0125 — Edits are always kept; the run follows when the model works

- **Status:** Accepted (the owner, 2026-12-31, with the three recommendations at the [end](#decided-by-the-owner)); [built](#built) 2026-12-31
- **Date:** 2026-12-31
- **Amends:** [ADR 0042](0042-node-canvas.md) (edits and drafts), [ADR 0050](0050-data-layer-and-canvas-undo.md) (undo), [ADR 0056](0056-formulas-and-parameters-in-the-app.md) and [ADR 0066](0066-models-nest-as-blocks.md) step 4c (failing edits refused), [ADR 0059](0059-run-files.md) (what a run starts from)

## Context

The owner (2026-12-31): many changes need several blocks edited, and each alone breaks the model. The app refuses them one by one, so the change cannot be made, though it would work as a whole. This matters most in interactive models, where a person should be able to change things as the model runs.

[ADR 0042](0042-node-canvas.md) meant this to work: an edit that does not load is kept as a draft while the run goes on. That holds for edits on the canvas only. What the app did then, tried on three blocks in a row (`a.x → b.u`, `b.y → c.w`):

| Edit | Before |
| --- | --- |
| Remove a wire, add a block, change a mechanism | Kept as a draft, with one problem shown |
| Equations: rename the output `x`; give it another unit; add an input | **Refused**: "'a' has no port 'x'", "unit mismatch", "input 'b.v' is not connected" |
| A formula naming a parameter that is not declared yet | **Refused** |
| Anything inside a used model that stops the whole from loading | **Refused** |
| Update order, run settings | **Refused** |
| Equations applied while a draft waits | **The draft is dropped without a word** |
| Save while a draft waits | **The file is written without the draft** |

The last two lose work. Applying equations also clears the undo history. And an edit that does work restarts the run at t = 0, so a person changing an interactive model loses the state they were working with.

The cause is one: **the app has no model of its own, only the one that runs.** An edit is a request to replace the running model, so whatever cannot run cannot exist. The draft is an exception made for one pane.

## Options considered

| Option | Pros | Cons |
| --- | --- | --- |
| Group edits by hand: begin, change several blocks, apply | small to build | the person must know beforehand that an edit will need others; the usual case is finding out from the error |
| An edit mode that stops the run | simple; common in block-diagram tools | an interactive model is no longer changed while it runs |
| Work out and make the other edits automatically | one step where it guesses right | cannot know the intent (a new input: wired to what?); guesses change models unasked |
| **The document and the run are two things**: every edit goes into the document; the run follows whenever the document works | no edit is refused for what is still to come; nothing to plan; the run is never broken by editing | the two can differ, which must be plain to see |

Automatic edits are still useful as offers on top (point 7).

## Decision

### 1. The model on screen is the document, and it takes every edit

- The app holds one **document**: the model file and the used model files edited with it, as the person has left them. Every pane shows and edits it: the diagram, Definitions, equations, values, formulas, used models, run settings.
- **An edit is refused only if it cannot be written down**: a name already taken or not a name, a wire from an input to an input. That the model does not work is never a reason.
- Equations with a mistake in them are kept as typed. They enter the document when the field is left or with Ctrl+Enter, and Apply and Cancel go.

### 2. The run follows

- After each edit the document is checked. **If it works, the run takes it at once. If not, the run goes on with the last version that worked**, and takes the document when the last problem is solved. Changing `a`, then `b`, is then two edits; the run changes once, after the second.
- **Hold changes**, a switch beside Run: edits are collected and the run waits, though they work, until **Apply** (or the switch) is pressed. It is for edits that each work but belong together, such as a gain and what compensates it. "3 changes held · Apply".
- **Checking never holds the window.** On this machine a check takes under 5 ms for most built-in examples, 22 ms for the cart-pole and 133 ms for Gray–Scott. It moves to its own thread and a newer edit replaces a check under way.

### 3. Problems are shown where they are, all of them

- Each problem marks its place: the block, the port, the wire, the line of the equations. One line above the diagram counts them, "2 problems · the run uses the version before these edits", and lists them; a click goes to the place. `check` finds the errors of all blocks and wires already, except in models that use models, which it gains.
- **A wire whose end is gone or does not fit stays**, drawn broken, with the name it had, so that it can be dropped on the right port or works again when the port returns. Nothing is removed for the person.
- A block that cannot be built keeps the ports it last had, marked.

### 4. An interactive run goes on through an edit

- When a running model takes an edit, **it goes on from where it is**: the time stays, and each state that is in both versions (the same block, name, unit and size) keeps its value. New states start from their starting values; removed ones go. Renaming a block or a state in the app keeps its value.
- Blocks with a memory of their own keep it if the block itself is unchanged, else they start again.
- The curves before the edit stay for signals that still exist, with a mark at the edit.
- What cannot go on restarts and says why: other clocks, or a state's size changed. A paused run at t = 0 restarts, which is the same.
- **Restart** starts the new version from its beginning, as now.
- **It stays reproducible:** a saved run holds the state and time it went on from, and replays bit for bit from the last edit. What came before belongs to a version that is no longer there and is not in the file.

### 5. Values while the two differ

A slider or a typed value goes into the document, and into the run too where the run has the same parameter in the same unit. So tuning goes on while an edit is unfinished.

### 6. Undo, revert, save, open

- **One undo history for the document**, from every pane, equations included. Undoing an edit never depends on whether it worked.
- **Back to the running version** drops all edits since the run last followed; it can be undone.
- **Save writes the document as it is seen**, working or not, and says so if it does not run. A file that does not run opens, with its problems marked and nothing running, where it is refused today. Only a file that is not JSON of a known format is refused.

### 7. Offers for the usual cases

One button beside the problem, never by itself:

| Problem | Offer |
| --- | --- |
| An output or input is gone and one new one with the same unit has appeared | "Use `a.pos` for `a.x`": its wires, formulas, views and probes |
| A wire's units do not match, of one kind of quantity | Put a conversion in it; for a block with typed equations at the other end, change its input's unit |
| An input is not wired | Give it a value (an `input.value` wired to it) |
| A formula names an unknown parameter | Declare it |

### 8. Without the window

A file is a document already: an agent or a script writes several changes at once and then checks. `check` lists every problem with its path, also in models that use models, which is what they need from this. `render --diagram` draws a model that does not work with its problems marked.

## Built

**Step 1, the document (2026-12-31).** `DiagramTab` holds a `Document` (the model as edited, why it does not run, and the running model when they were last brought together) while the two differ. Every model edit goes through it: the canvas, equations, values and formulas in Definitions, used models, the update order, fusion, a schedule.

- **An edit is kept if it can be written down**, and the run takes the document as soon as it works.
- **What changes on the run meanwhile** (sliders, pins, places, views) is brought into the document before each use of it (`undo::follow`): the difference between the running model then and now, applied to the document. A value whose unit an edit changed is not carried over.
- **Values** set while they differ go into both (point 5), and are no undo step, as before.
- **Undo** covers all of it. Undoing back to what runs does not restart the run. **Back to the running version** can be undone.
- **Equations** enter the document when the text is left or with Ctrl+Enter, a mistake included; Save takes what is being typed.
- **Save** writes the document and says if it does not run. Such a file opens again since step 2.
- **Shown** (its place since step 2): the reason on the Diagram, in Definitions and once in the log; Definitions shows blocks as edited; the Overview says that it shows the running version.

Left out of it: the forms of filters, probes, the recorder and scenes still apply or refuse by themselves, keeping what is typed.

**Step 2, problems at their places (2026-12-31).**

- **What is wrong is decided only by the loader** (`simsandbox-file`'s `problems.rs`): it loads the model, notes the problem, sets aside the part that has it (a value, a wire, an output, else the block) and loads the rest again, until the rest works. So there is no second set of rules, and what only follows from another problem is not listed: an input whose wire is broken is not also "not connected". Each used model is looked through once on its own.
- What shows only once everything is built (an algebraic loop, a schedule) is said when nothing else is wrong, and has no place.
- **`ModelFile::as_written`** reads a file whether or not it makes sense. The app, `render --diagram` and edits use it; running still reads strictly.
- **On the diagram** (`Diagram::keep_broken`, `mark_problems`): a missing port stays on its node in red, a missing block is drawn beside what it was wired to, their wires dashed. Dropping such a wire on another port, or a new wire on its input, puts it right; deleting the missing block removes its wires. A block that cannot be built keeps the ports it had when it last could be, as long as the model stays open.
- **The list** stands above the diagram and in Definitions; a click opens the used model the problem is in and selects the block or wire. Point 3's "line of equations" is given in the text; the mark in the text itself is that of the equation editor.
- **A file that does not run opens** with nothing running, and starts when it first works. If it names files it may not read, that is asked first ([ADR 0092](0092-what-a-model-file-may-read.md)); a no leaves the model open before.
- **Checking is still on the window's thread.** Measured in the test build (optimized) on the 28 examples: under 25 ms each, except 108 ms for Gray–Scott and 58 ms for the cart-pole with four problems. Point 2's thread for it came with step 3.

**Step 3, going on through an edit (2026-12-31).**

- **The kernel** (`sim/going_on.rs`): `Simulator::point` gives where a run is, by the names of blocks, states and tables; `Simulator::go_on_from` starts another version there, or refuses with the reason. If nothing changed, everything is put back as it was, bit for bit; else changed blocks compute their outputs again and what is new starts.
- **The session** (`session/going_on.rs`): the running session passes on its point, recordings and probes (`pass_on`), and the new one takes over (`take_over`). Schedule events up to that time do not apply again; a value set on the run while the edit was checked is set on the new version, unless the edit set it.
- **A block is unchanged** if its entry is the same apart from its name, values, place, notes and starting values, and the files it reads are the same. Only then does it keep a memory of its own.
- **Renames are found, not noted** (`renames.rs`), by comparing the model before and after each edit: a block gone and one new with the same definition, if there is only one such pair; a state whose new name put for the old one gives the new equations. A rename in the same edit as another change of that block is therefore not seen, and its state starts.
- **A state in another unit** starts from its starting value; another size restarts the run. Besides these and other clocks, a new table or column in a block that has rows restarts it.
- **Curves** keep their samples under the new names; signals of another unit or shape are dropped. Plots over time mark the edit with a dashed line. Rewind goes back to the last edit and no further. A probe that records the same keeps its recording and goes on with its file.
- **A saved run** has `from` ([ADR 0059](0059-run-files.md)). Replaying it with a model other than its own applies only its input, with a warning.
- **Checking has a thread** (`checking.rs`). An edit waits 8 ms for it, so a small model has the edit in the same frame. One check runs at a time; the newest version is checked after it and what was found of an older one is dropped. The checked model is the one that runs, so nothing is loaded twice.
- **Hold changes** holds edits of the model and values, typed or slid; the panes show the held values. Problems are still looked for, and Apply waits until there are none. What is not an edit of the model applies at once: keys and pointers driving inputs, filters and views (unless model edits are held too), places, speed and step. A value counts as one change however often it is set. Opening another model turns it off.

**Step 4, the offers (2026-12-31).**

- **What is offered** (`simsandbox-session`'s `offers.rs`) is found with the problems, on the checking thread. Each offer is an edit of the model the problem is in, one undo step, made as if on the canvas; in a used model it asks where edits go, as any other. `Edit::MovePort`, `Edit::Convert` and `Edit::Feed` are new.
- **"Use `a.pos` for `a.x`"** only if exactly one port is new, on the same side, with the same unit and shape as the one that is gone had in the running version. In a file opened without running, or if the running version never had that port, "new" means that nothing names it, and the unit is that of the wire's other end. All that names the port at that level follows: wires, filters, views, probes, the model's outputs, the schedule. What a user of the model reads inside it by path (`car1/a.x`) does not, as when a block is renamed there.
- **A conversion** goes between the two blocks; what is right of there makes room. Changing the input's unit is offered only if the equations still balance with it and the input has no default, whose number would then mean something else.
- **A value** starts at 0 and its block is selected, to be set. For scalar inputs only.
- **A parameter** named alone (`= rate`) gets the value and unit the block's parameter had; in a longer formula it is 1, in the parameter's unit if the formula then balances, else without one.
- A button waits while a newer version is checked, so an offer always fits what is shown.

## Order of building

1. **The document:** every edit through one path, kept if it does not work; one undo history; Save writes it; no draft lost. This alone removes the refusals and both losses.
2. **Problems at their places**, all of them, broken wires kept; files that do not run open.
3. **Going on through an edit** (point 4), with Hold changes.
4. **The offers.**

Tests, among others: each row of the table in Context, made in any order and ending with the same file as making the edits at once; random sequences of edits undone back to the first file, bit for bit; a run continued through an edit that changes nothing gives the same bits as one not edited.

## Consequences

- The document and the run can differ for a while. Everything that shows run values (views, values on nodes) says which version it shows when they do.
- Most of the app reads the running model today; step 1 moves what is edited to the document and leaves what is watched on the run. It is the largest part of the work. The kernel gains only a start from given states at a given time.
- A formula with a typing mistake is no longer refused but marked. It cannot reach the run, so nothing wrong is computed.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): adds *the document*, the model as edited, which the running model follows; "model file" alone does not say that it may differ from what runs. Adds *held changes*. Removes *draft* (canvas edits, scenes), which becomes the document.

## Decided by the owner

Each as recommended (2026-12-31).

1. **Go on or restart when an edit is taken?** Recommended: go on from the present state, with Restart beside it. Restarting is simpler and always gives a run from t = 0, but loses the situation the person was working in.
2. **Take edits by themselves or on a button?** Recommended: by themselves as soon as the model works, with Hold changes for the rest. A button every time is more predictable but slows each small change.
3. **Save models that do not run?** Recommended: yes, as seen and saying so. Refusing would again make unfinished work something that can be lost.
