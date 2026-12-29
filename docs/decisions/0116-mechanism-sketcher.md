# 0116 — A mechanism is built in a sketcher, its block's own editor

- **Status:** Accepted; built 2026-12-10/11; what the pane shows and a pin selects amended by [0118](0118-definitions-is-the-block-editor.md) and [0119](0119-mechanism-editor-shows-the-selection.md)
- **Date:** 2026-12-08

## Context

[Q68](../open-questions.md) asks whether bodies and joints become nodes of the diagram, joined by physical connections. [ADR 0115](0115-parameters-are-set-inputs-are-wired.md) left it out (owner, 2026-11-29), to be visited once 0115 was built.

The owner's principle is that **one node does one digestible thing**, and its details are found by looking inside it: a deeper level of the diagram, or a block-specific editor.

**A mechanism today** is one `mech.planar` block ([ADR 0103](0103-rigid-body-engine.md), [ADR 0105](0105-mechanism-file-form.md)):

- Its bodies are rows of a `bodies` table. Each row holds the joint to the body's parent, and every number in it is a parameter.
- Since ADR 0115, the node shows only the ports the model chooses. The Definitions pane shows:
  - the block's picture;
  - its bodies as a tree (ADR 0115 step 5);
  - its table.
- **The picture is not true to size.** It draws each body as a segment from its joint to its centre of mass, plus a disc. A pole is shown at half its length, and a cart as a dot.
- **Bodies are built by typing rows.**

**The first draft of this ADR (2026-12-08)** made bodies, joints and a ground into nodes of the diagram. They were joined by a new acausal "physical connection" between frame ports, and assembled into one solver as fusion assembles equation blocks. The owner asked whether that would be cluttered and hard to use. It would:

- **It multiplies nodes without adding meaning.** The cart-pole's two bodies become five nodes and four joins, plus the controller's wires to joints. Each node does one thing, but there are too many, and no one of them is the mechanism.
- **A graph hides what a mechanism is about.** A mechanism is about where things are: where the hinge sits on the cart, how long the pole is, which way the slider runs, the pose it starts in. A graph shows only who is attached to whom. For a tree that is the least informative part, and the geometry stays in numbers.
- **Two kinds of line on one canvas.** Directed signal wires and undirected joins would share the diagram. People, Arrange, bundles, `explain` and connecting by intent would all have to tell them apart.
- **Frame diagrams are known to be hard.** Tools that build mechanisms this way (Modelica's MultiBody library, Simscape Multibody) are known for diagrams that are hard to read. In practice their mechanisms are often imported from CAD.
- **The physics does not need it.** One solver per tree is already what the block does. The problem is how a mechanism is shown and edited, so a new concept is not called for.

Mechanisms are spatial, so the editor for them should be too. 2D mechanism editors work this way: you draw bodies and pin them together, and the drawing is the model. Examples are Working Model 2D, Algodoo and linkage design tools.

## Options considered

| Option | Pros | Cons |
| --- | --- | --- |
| Bodies and joints as diagram nodes joined by physical connections (the first draft) | One thing per node; the usual form in acausal tools | Many nodes per mechanism; geometry hidden in numbers; a new connection concept; two kinds of line on the diagram |
| Keep the table, the tree and the picture as they are | Nothing to build | Bodies are built by typing rows; the picture is not true to size; the node's detail is a form, not a mechanism |
| **A sketcher: the mechanism drawn true to size in its block's editor, built and edited by drawing; the table kept beside it** | The drawing is the model; one node on the diagram; no new concept; the file form unchanged except for an optional shape | A sizeable editor to build (hit-testing, snapping, handles at every zoom) |

## Decision

**Q68 is answered no.** A mechanism stays one block and one node on the diagram. Its inside is a **sketcher**: the mechanism drawn true to size, built and edited by drawing. No physical connection is added.

1. **Block types may bring an editor.**
   - The Definitions pane ([ADR 0108](0108-interface-synchronized-projections.md)) is where a block's own editor lives. It already holds the equation sheet, the mechanism's table and the study's design.
   - Which editor opens is said by the block type, through a new optional capability, `Editor`. It names an editor the app knows (`equations`, `mechanism`, `study`).
   - The capability carries a name and no UI code, so the kernel stays free of the app.
   - Editors supplied by plugins are left to the plugin interface ([Q28](../open-questions.md), [Q37](../open-questions.md)).
   - Every editor is a front end to the file ([ADR 0111](0111-a-declarative-modelling-language.md)). It edits only what the file holds, `check` checks and headless tools reach.

2. **Bodies have a shape** (ADR 0105 amended, optional columns):
   - `shape`: one of `point` (the default, drawn as today), `rod`, `box` or `disc`.
     - A **rod** runs from the joint to `end` (pair, m, in the body's frame) and is `width` (m) thick.
     - A **box** is `size` (pair, m), centred at `centre`.
     - A **disc** has `radius` (m), centred at `centre`.
   - Every number is a parameter, as ADR 0105 point 3 says (`pole_end_x`, `cart_size_x`). Its role is geometry ([ADR 0109](0109-parameter-roles-key-parameters-port-groups.md)), and it is drawn, never simulated. Results do not change.
   - The default picture ([ADR 0114](0114-block-types-bring-default-pictures.md)) draws the shapes, so scenes show bodies true to size and grab them by their outline.
   - **Mass from shape** is one edit. It sets `centre`, `inertia` and, given a density, `mass` for a uniform rod, box or disc. It writes the numbers once; it does not link them, so nothing is computed behind the person's back.

3. **The sketcher shows the mechanism at its start pose**, in world coordinates, with a grid and a scale bar:
   - The ground is drawn as a hatched base.
   - A revolute joint is drawn as a pin, a prismatic joint as a track along its axis, and a fixed joint as a weld mark.
   - Bodies are drawn as their shapes, with their centres of mass marked.
   - Gravity is shown as an arrow.
   - **Selection is one selection** (as built 2026-11-26). Picking a body or joint selects its row in the table, its node in the tree and its body in scenes, and the reverse.

4. **Editing by handles.** Each drag is one `SetMechanism` edit, undoable, as table edits are now.
   - Drag a joint's pin to move `at`.
   - Drag a rod's end to change `end`; drag a box's corner to change `size`; drag a disc's rim to change `radius`.
   - Drag a body itself to change its joint's start coordinate: it turns about a pin or slides along a track.
   - Drag a track's arrow to turn its axis (`turn`).
   - Hold Ctrl to snap to the grid and to other points.
   - The numbers stay in the table beside the sketch, for exact values and the columns that have no handle (damping, stiffness, rest).

5. **Building by drawing.**
   - **Body tool:** drag out a rod, box or disc. If the drag starts on a body or on the ground, the new body is joined there by a revolute joint. A modifier makes the joint prismatic or fixed, and its kind can be changed afterwards. The tree is thus made by where things are drawn: a person never chooses a parent or a joint's sides.
   - **Track tool:** draw a line on a body or on the ground, then draw a body on it. That gives a prismatic joint along the line.
   - **Reattach:** drag a joint's pin onto another body. A body cannot be attached to its own descendants.
   - **Delete:** a body with children asks whether to delete them too.
   - **Not drawable yet:** attaching a body by a second joint would close a loop. That is refused, saying that closed loops are not supported yet (ADR 0103 point 5).
   - New rows go after their parent, so the table stays in tree order and results are fixed by the file. Names are made from the shape (`rod1`, `pin1`) and renamed in place.

6. **The interface from the sketch.**
   - Clicking a joint or body lists its ports: a joint's coordinate, rate and force; a body's pose and loads.
   - Each port has a checkbox, **On the node** (ADR 0115's `show`), so the diagram node shows what was ticked.
   - Shown ports get a small tag in the sketch.

7. **Try and Repeat.**
   - **Try** runs the mechanism alone in the editor: under gravity, its inputs at their defaults, for a few seconds, animated, then back to the start. It uses a scratch run that does not touch the model's run or history.
   - **Repeat ×n** copies a selected body n times, each joined to the previous copy at the same point, with names numbered. A 200-link chain is one gesture. The table stays explicit, with no generator in the file.

8. **Headless** ([ADR 0039](0039-ai-agent-access.md)):
   - The `shape` columns are in the schema, `describe` and `check`, and in Python's `add_block(bodies=...)`.
   - `simsandbox render FILE --definition BLOCK` draws the sketch as a PNG, at the start pose, with names.
   - Mass from shape is `simsandbox` and Python's `mass_from_shape(block, body, density=None)`.
   - Repeat is `Model.repeat_body(block, body, n)`.
   - An agent builds a mechanism by writing rows, as today, and checks it by rendering.

9. **The diagram is unchanged.** A mechanism is one node showing the ports chosen for it. Composing mechanisms is left open as [Q69](../open-questions.md): mounting one on another defined elsewhere (a pendulum model hung on a cart), perhaps by named mount frames that join whole mechanisms.

## Consequences

- **A mechanism is built where it can be seen.** The diagram stays one node per mechanism, the table stays for exact numbers, and the file form only gains optional columns. Older files are unchanged.
- **No concept is added**, and the first draft's physical connection is not built.
- **The editor capability opens a path.** Other block types can have editors shaped to them, such as a state chart or an electrical schematic. Physical networks, if they come (Q68's option (c)), would live inside such an editor rather than on the main diagram.
- **Costs:** an interactive editor in egui, with hit-testing and snapping at every zoom, tested through the app's test harness and by `render --definition` images.
- **The cart-pole example** gains shapes: a box for the cart and a rod for the pole. Its results stay the same bytes, and its picture becomes true to size.
- **Documents to update when built:**
  - the [mechanisms reference](../reference/mechanisms.md);
  - the [block contract](../architecture/block-contract.md) (the `Editor` capability);
  - the model file schema and the [headless guide](../guides/headless.md);
  - the [interaction design](../design/interaction.md) (the Definitions pane as a block's editor);
  - ADR 0105 (amended by point 2).

**Order of work:**

1. **Shapes.**
   - The `shape` columns, their parameters and checks.
   - The default picture drawn true to size.
   - Mass from shape.
   - `render --definition`.
   - The cart-pole's shapes.
   - Tests: shapes change no results (every example the same bytes), and each shape's mass properties match the formulas for a uniform rod, box and disc.
2. **The sketcher as a view.**
   - The `Editor` capability.
   - The sketch in the Definitions pane at the start pose.
   - One selection with the table, the tree and scenes.
3. **Editing by handles** (point 4).
4. **Building by drawing:** the body and track tools, reattach, delete, the refusal of loops (point 5).
5. **The interface from the sketch, Try, Repeat**, and Python's helpers (points 6–8).
6. Docs.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): none. `Editor` is a capability of block types, not a concept a person learns: a block's editor is where its details are. Shapes are columns of a mechanism's table.

## Built

- **Accepted by the owner on 2026-12-10.**
- **Step 1 (2026-12-10): shapes.**
  - **Shape columns** (`simsandbox-mech/src/rows.rs`):
    - `Row` gains `shape` (`point`, `rod`, `box`, `disc`), `end`, `width`, `size` and `radius`.
    - `Row::shape()` fills in the defaults: a rod's end is twice its centre of mass, and its width a twentieth of its length.
    - `check_shape` refuses a column of another shape, a box without `size`, a disc without `radius`, a rod with no length, and sizes not above 0.
  - **Parameters:** a body given a shape adds `<body>_end_x`, `_end_y` and `_width`, or `_size_x` and `_size_y`, or `_radius`, with role geometry (`block.rs`). A body without one adds nothing, so older files keep their parameters.
  - **Scene primitive `rods`:** two ends and a width in the scene's length unit, placed as a box along its ends (`scene/spec.rs`, `scene/eval.rs`). The schema lists it.
  - **Default picture:** `bodies` draws a rod with `rods`, a box with `boxes` and a disc with `discs`, each about the body's centre of mass. It also marks the centre of mass and the joint. Sizes are bound to their parameters by name. A body without a shape is drawn as before.
  - **Mass from shape:**
    - `rows::mass_from_shape` holds the formulas. A rod is a thin box, `m (L² + w²) / 12`; a box `m (w² + h²) / 12`; a disc `m r² / 2`. With a density per area, mass is density × area.
    - It is wired up as `Edit::MassFromShape`, which drops `params` set beside the rows for those numbers and applies the result as a `SetMechanism`; as Python's `Model.mass_from_shape`; and in the Inspector's bodies table, which also gives a row a shape and its sizes (`RowsEdit::Shape`).
    - The CLI has no editing commands, so point 8's `simsandbox` form is Python's.
  - **`render --definition BLOCK`** (`render::render_definition`): the block's own pictures alone, at t = 0. The model is loaded once to find them, then again with them as its only views, so their reads are recorded. A block without a picture, or no such block, is refused. Names are not drawn yet; they come with the sketcher (step 2).
  - **Cart-pole example:** the cart is a 0.4 × 0.2 m box and the pole a 1 m rod 0.04 m wide. Its run output is the same bytes as before, compared over the whole CSV. Its scene's own layers are unchanged.
  - **Tests:**
    - `simsandbox-mech/tests/shapes.rs`: shapes change no result, bit for bit over 2000 steps; parameters appear only with a shape; every refusal; the picture's layers and inputs; the formulas.
    - Scene: a rod is a box along its ends, grabbed only inside its width.
    - Session: the edit, with its density and refusals; `render_definition` drawn to the right proportions, and its refusals.
    - App: the table's shape and Mass from shape.
    - Python: `mass_from_shape` and a refused column.
  - **Outline (2026-12-10):** boxes, rods and discs take an optional `outline` colour, drawn as a closed line 1.5 points wide; the `bodies` picture outlines its shapes in black.
- **Step 2 (2026-12-10): the sketcher as a view.**
  - **Point 1, `Editor`:** a name on the type's `TypeInfo` (`.editor("mechanism")`, `.editor("equations")`), not a capability of a built block, so a draft that does not build still opens in its editor. `describe` gives it as `editor`; `definition()` gives the same name (a session keeps no registry, so the definition writes it by kind, and a test holds the two equal).
  - **Geometry** (`simsandbox-mech/src/sketch.rs`): `Sketch::new(name, rows, value)` builds the mechanism, takes its defaults with the values given, its start state and poses, and gives each body's outline in the world, centre, origin and angle, and each joint's point, a slider's track and, for a joint on the ground, the ground's line beside the track or under the pin (it marks the joint fixed to the world, not a floor). `body_at` finds the body on top under a point. `Mechanism` gains `param_names` and `start`.
  - **JSON:** `definition()` adds `editor` and `sketch` (or `sketch_error`) for a mechanism, with the parameters' values now.
  - **Painter** (`simsandbox-session/src/sketch_paint.rs`): `Fit` places the sketch in a rectangle true to size; `paint` draws the grid, scale bar, gravity, ground, tracks, shapes, centre-of-mass marks, pins, welds, slider blocks and names, one body marked; `show` is the headless form.
  - **App:** the Definitions pane draws the sketch in place of the live picture (which stays on the Stage), 300 points high; a press opens the body's row (`mech_open`), shared with the tree, the table and scenes' picks; the hovered body is named. A mechanism that does not build shows why and its picture.
  - **`render --definition`** draws a mechanism's sketch with names; other blocks keep their pictures.
  - **Not yet:** handles and drawing (steps 3–4); a body selected in the sketch is not marked in scenes.
  - **Tests (step 2):** `simsandbox-mech/tests/sketch.rs` (the cart-pole's outlines, track, ground and bounds; values in place of the rows; presses; a mechanism that does not build); the session's definition (editor equal to the registry's, the sketch); `render_definition` true to size by the bodies' tints; the app's presses in the sketch and the pane's drawing.
- **Step 3 (2026-12-10): editing by handles.**
  - **Handles** (`sketch.rs`): `Handle` (`pin`, `track`, `end`, `corner`, `rim`, `body`), listed with where each is in `Sketch::handles`. `grab` gives the nearest handle of the selected body within a tolerance, else the body under the press if its joint moves; handles of other bodies are not grabbed, as they are not drawn. `snap` (Ctrl) goes onto another handle, a centre of mass or a joint within the tolerance, else onto the grid the sketch draws (`Fit::grid_step`). `drag` writes the column into the rows and names the parameters set beside the rows that must go; lengths to 0.1 mm, angles to 0.1 mrad, angles wrapped to (−π, π].
  - **A body dragged** changes its joint's `start` coordinate by the angle swept about its pin or the distance along its track from the press, its rate kept; a welded body is refused.
  - **Edit:** `Edit::SketchDrag { block, handle, to }` remakes the sketch from the file (its rows and the numbers its `params` set), drags, drops those parameters and applies a `SetMechanism`: one edit, undone as one.
  - **App:** a drag on the sketch grabs at the press's origin, draws the mechanism with the drag applied as it goes (the values now but those the drag writes), keeps the fit still, and writes the edit on release; dragging a body selects it. Handles are drawn for the selected body: a ring on its pin, an arrow on its track's end, squares on its shape. The hovered handle's tip names the column it writes.
  - **Deviation:** handles show and grab only on the selected body, so a press on an unselected body selects and drags it rather than catching a handle not drawn.
  - **Not yet:** a headless drag (the CLI has no edit commands; Python can write rows); snapping a body's drag to angles.
  - **Tests:** `sketch.rs`'s handles (each shape's and joint's, the grab order, the JSON form), every drag's column and parameters, a disc's rim and a weld, snapping; the session's edit (its column, a parameter set beside it dropped, refusals); the app's drags through egui events (a handle dropped where let go, Ctrl onto the grid, a body selected and slid).
- **Step 4 (2026-12-10): building by drawing.**
  - **Geometry** (`simsandbox-mech/src/drawing.rs`): `Sketch::draw(rows, Draw)` adds a row for a rod (joint to far end), box (centre to corner) or disc (centre to rim), joined to the body under the press, else the ground. It is `Join::Pin`, `Weld` or `Slide`. A slide along a drawn track has its zero at the track's middle, stops at its ends (ADR 0117) and its start where pressed. Without a track it slides along x through the press. The joint's `turn` keeps the body as drawn on a parent turned at the start. Names come from the shape (`rod1`) and joint kind (`pin1`). The mass is 1 kg, with a uniform body's centre and inertia (`mass_from_shape`). The row goes after its parent's subtree.
  - **Reattach:** a `pin` handle dropped on another body re-parents the body there, keeping its start angle, and the rows are put back in tree order. `drawing::remove(rows, row, children)` removes a body with its subtree, or hangs its children from its parent.
  - **Session:** `Edit::SketchDraw { block, draw }` and `Edit::RemoveBody { block, body, children }`, each one `SetMechanism`. A mechanism with no rows has `Sketch::empty`, so the first body can be drawn.
  - **App:** tools Select, Rod, Box, Disc and Track above the sketch, with a hint line. A drawing shows the mechanism it will make as it goes, or a dashed line where it is refused. The track tool leaves a track waiting (dashed) and hands on to the last shape. Shift slides, Alt welds, Ctrl snaps, and Esc drops a waiting track. **Remove** and the Delete key ask before removing a body with children. `--view definitions` opens the pane.
  - **Deviations:**
    - A pin dropped on its own body or a descendant only moves (no refusal), since a cart's pin under its pole's foot is common.
    - Reattaching to the ground is done in the table: a pin dropped on empty space moves `at`, as in step 3.
    - The loop refused is a rod's far end landing on a joint, the one drawing that would join a body twice.
    - A drawn track becomes stops: the owner had just chosen hard stops, and a drawn track has ends.
  - **Tests:**
    - `simsandbox-mech/tests/drawing.rs`: the first body on the ground; a rod hanging from the cart, after its subtree; a box on a turned pole; a track and a box on it; refusals; reattach and its tree order; remove both ways.
    - The session's draw and remove.
    - The app's harness: rod with Shift and Alt, track then box, Esc, Delete and asking.
- **Step 5 (2026-12-10): the interface from the sketch, Try, Repeat and Python.**
  - **Ports** (point 6): `drawing::ports_of(row)` lists a body's ports, one checkbox each: its joint's coordinate, rate and drive, the body's `_fx`, `_fy` and `_torque`, and the six pose rows as one. `explain --definition` gives them as `ports` (per row) and the shown ports as `show`. The Definitions pane lists the selected body's ports below the sketch, each with **On the node** (one `Edit::ShowPorts`, the same as the Inspector's, now shared through `interface::port_states` and `show_edit`). A wired port stays shown, its box disabled. The sketch tags shown joint ports at the pin and shown body loads at the centre of mass.
  - **Try** (point 7, `simsandbox-mech/src/trial.rs`): `trial` builds the block from the rows, sets the parameters to their values now, and steps it with nothing wired. It keeps each body's pose every `keep` steps and stops at an error or a state that is not finite. `Sketch::moved` moves the sketch rigidly to those poses. The session's `definition::trial` runs 3 s at 1/600 s steps with the block's own method, keeping 60 frames a second. The app plays them, then returns to the start pose; **Stop** ends early. Nothing is recorded and the model's run is not touched.
  - **Repeat** (points 7 and 8): `drawing::repeat(rows, row, n)` adds n copies after the body's subtree, each hanging from the previous one; at most 1000 copies. Names are numbered from the name with its digits dropped. `Edit::RepeatBody` is one `SetMechanism`; Python has `Model.repeat_body(block, body, n)`; the app has **Repeat** with a ×n field beside Remove.
  - **Deviations:**
    - A rod's copy joins at the previous rod's far end, as a chain does. Any other shape's copy joins at the original's `at`: "the same point" read for shapes without an end.
    - Try uses the block's own method, not a scratch session: running the block directly is simpler, and it leaves the model's run and history untouched, as the point asks.
    - The six pose rows are one checkbox, as they are ports over the rows `bodies`, shared by every body, not one body's.
  - **Tests:**
    - `simsandbox-mech/tests/try_repeat.rs`: a free fall exact under RK4, with the moon's gravity, and `moved`; a pendulum and a welded disc; a refused row; a chain of rods and a 200-link chain; a repeated disc; refusals; the cart's ports and a weld's.
    - The session's `Edit::RepeatBody`.
    - Python's `repeat_body`.
    - The app's harness: Try plays without presses and ends; tags at the pin and centre; `show_edit` keeps what was shown.
- **Step 6 (2026-12-11): docs.** [Building a mechanism by sketching](../guides/building-a-mechanism.md), a guide: the cart and pole drawn, adjusted, tried and its ports chosen; a chain by Repeat; the same headless, its Python example run as written. The mechanisms reference and the headless guide link it. The order of work is done.
