# 0119 — The mechanism editor shows the selection; bodies and joints are selected apart; the file form is kept

- **Status:** Accepted (owner, 2026-12-11); built 2026-12-23 as [ADR 0118](0118-definitions-is-the-block-editor.md) step 4 (its Built section); the table of all bodies removed 2026-12-29
- **Date:** 2026-12-11

## Context

[Q70](../open-questions.md), raised by [ADR 0118](0118-definitions-is-the-block-editor.md) point 3: how the mechanism editor shows what its sketch does not, compactly and focused. Today the Definitions pane shows three things beside the sketch: the bodies as a tree graph, the bodies table and the selected body's ports ([ADR 0116](0116-mechanism-sketcher.md)).

The owner rejected a tree that groups each body with its joint (2026-12-11):

- bodies and joints are separate things, and a body may carry several joints;
- a tree cannot show closed loops, which a mechanism must be able to hold later ([ADR 0103](0103-rigid-body-engine.md) point 5).

The owner then asked whether bodies and joints should be separate in the file too.

In a mechanism without loops, every body but the ground hangs from its parent by exactly one joint. So the file's row of a body and the joint it hangs by ([ADR 0105](0105-mechanism-file-form.md)) is exact, not a simplification. The solver's coordinates are one per such joint (ADR 0103 point 1). What the form already allows:

- **A body with several joints:** each child names its parent, so any number of joints hang from one body (the cart carries the slider below it and the hinge above).
- **Several bodies on one pin:** that is several joints at one point, one per child, as the physics has it.

What it cannot hold is a joint that closes a loop: one joining two bodies that each already hang from something (a four-bar linkage, a chain's end pinned back to the cart). Such a joint adds no coordinate. It adds a constraint between two bodies.

## Options considered

| Option | Pros | Cons |
| --- | --- | --- |
| A. The selection only: a body's or a joint's own settings beside the sketch, selected apart, nothing listed | focused; joints are their own things where a person sees them; a loop's closing joint is one more pin to select | no list of every body at once (the table and Overview remain for that until ADR 0118 retires the Inspector) |
| B. Two lists, bodies and joints, each joint naming the two bodies it joins | everything visible; loop-ready | the clutter the owner wants gone |
| C. A graph, bodies as nodes and joints as edges | shows loops | a second diagram inside the editor; ADR 0116 moved away from parts drawn as nodes |
| D. Separate `bodies` and `joints` lists in the file, the tree found by the solver | uniform for loops | every file, Python helper, the sketcher's drawing and Repeat change; every body still needs exactly one tree joint, now harder to see; no gain until loops are built |

## Decision

1. **The editor shows the selection** (option A). Beside the sketch, Definitions shows only what is selected:
   - **A joint** (press its pin, a slider's block or a weld's square): its kind, where it joins, `turn`, `start`, stops, damping, stiffness and rest, and its ports (coordinate, rate, drive) with On the node.
   - **A body** (press its shape): its shape and sizes, mass, centre, inertia, Mass from shape, and its loads (`_fx`, `_fy`, `_torque`) with On the node.
   - **Nothing:** the mechanism's own parameters (`g`, `track`) and the six pose rows' On the node.

   The tree graph and the ports list go from Definitions. The bodies table stays until ADR 0118 retires the Inspector, then goes from the app. Headless keeps every row in `explain --definition`.
2. **The file form is kept:** one row per body and the joint it hangs by ([ADR 0105](0105-mechanism-file-form.md)). Bodies and joints are separate in the editor, not in the file.
3. **Loops, when built, add joints of their own:** a loop-closing joint will be a row in a new list, naming the two bodies it joins and its point on each, a constraint rather than a coordinate. That list's form is decided with closed loops (ADR 0103 point 5), not now.

## Consequences

- A press on a pin selects the joint; today it selects the body. Joint handles show when the joint is selected, body handles when the body is.
- Ports are split as their owners are: joint ports with the joint, loads with the body, the pose rows with the mechanism.
- No file changes, no conversion; the drawing tools, Repeat and Python are unchanged.
- ADR 0118's step 4 is this decision's work.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): none. A joint is already a concept (ADR 0105); it becomes selectable.

**Order of work:** as ADR 0118 step 4:

1. Selecting a joint apart from its body in the sketch, with its handles.
2. The joint's and the body's settings and ports beside the sketch; nothing selected shows the mechanism's.
3. The tree graph and ports list removed from Definitions.

**Built, the last of point 1 (2026-12-29):** the table of all bodies is gone from the app.

- What only it did has a home under the sketch: the names beside **carries** and **on**, and **select** beside **joins it to**, are links to that body or joint, for parts others cover in the sketch; the reason a change is refused is shown there (**Not applied: …**), whatever is selected.
- Its **+ body** went with it: bodies are drawn. A joint is put back on the ground with **joins it to**, which the joint's settings have had since ADR 0118 step 4 (ADR 0116 step 4 said only the table did it).
- Several blocks selected show a mechanism's parameters, without its bodies.
