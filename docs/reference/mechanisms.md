# Mechanisms (`mech.planar`)

To build one step by step, see [building a mechanism by sketching](../guides/building-a-mechanism.md).

A tree of rigid bodies in the plane, each hanging from its parent (or the ground) by a joint that turns, slides or is welded. One block holds one tree; its state is the joints' coordinates and rates. The decisions are [ADR 0103](../decisions/0103-rigid-body-engine.md) (the solver) and [ADR 0105](../decisions/0105-mechanism-file-form.md) (this form); `simsandbox describe mech.planar` prints this page.

## The `bodies` rows

A block of type `mech.planar` lists its bodies in `bodies`, one object per body, parents before children:

| Column | Unit | Default | Meaning |
| --- | --- | --- | --- |
| `name` | | required | The body's name: letters, digits, `_`; unique in the block |
| `parent` | | required | `ground`, or a body listed before this one |
| `joint` | | required | The joint's name, unique among bodies and joints |
| `kind` | | required | `revolute` (turns), `prismatic` (slides along the joint frame's x axis) or `fixed` (welded) |
| `at` | m | `[0, 0]` | The joint's point in the parent's frame (the world's for `ground`) |
| `turn` | rad | `0` | The joint frame's rotation from the parent's |
| `mass` | kg | required | 0 or more |
| `centre` | m | `[0, 0]` | The centre of mass in the body's frame |
| `inertia` | kg·m² | `0` | The moment of inertia about the centre of mass |
| `damping` | N·m·s (revolute), N·s/m (prismatic) | `0` | Viscous friction in the joint |
| `stiffness` | N·m (revolute), N/m (prismatic) | `0` | A spring in the joint toward `rest` |
| `rest` | rad or m | `0` | The spring's rest coordinate |
| `start` | rad, rad/s or m, m/s | `[0, 0]` | The coordinate and its rate at the start |
| `limits` | rad or m | none | Hard stops `[lower, upper]` the joint cannot pass ([ADR 0117](../decisions/0117-joint-limits-and-located-events.md)); either may be `null`, no stop on that side |
| `restitution` | | `0` | The share of its speed a joint keeps, reversed, when it hits a stop: 0 stops it dead, 1 bounces it back as fast; only with `limits` |
| `shape` | | `point` | What the body looks like, drawn true to size and never simulated ([ADR 0116](../decisions/0116-mechanism-sketcher.md)): `point`, `rod`, `box` or `disc` |
| `end` | m | twice `centre` | A rod's far end in the body's frame; its near end is the joint |
| `width` | m | a twentieth of the rod's length | A rod's thickness |
| `size` | m | required for a box | A box's sides along the body's x and y, about the centre of mass |
| `radius` | m | required for a disc | A disc's radius about the centre of mass |

A body's frame has its origin at its joint and turns with it: at angle 0 it is the joint frame, so a pole with `centre: [0, 0.5]` stands up. A fixed joint takes no `damping`, `stiffness`, `rest` or `start`. Gravity is the parameter `g` along −y.

A shape's columns belong to it alone (`check` refuses a `radius` on a rod), and its sizes are more than 0. A shape changes no result: a body's dynamics are its mass, centre and inertia. **Mass from shape** writes a uniform body's numbers from its shape once, not linked: the centre where the shape is centred (a rod's middle), the inertia about it (a rod or box `m (a² + b²) / 12` with its length and width or its sides, a disc `m r² / 2`) and, given a density per area of the plane (kg/m²), the mass. Values set for those numbers beside the rows (`params`) go, so the row's are used. It is a button in the bodies table, `Model.mass_from_shape(block, body, density=None)` in Python and `Edit::MassFromShape` in the session.

### Stops

A joint with `limits` stops at them: the instant it reaches one is found within the step, the coordinate is set on it, and its rate becomes −`restitution` times what it was, by an impulse on that joint alone. The other joints answer through the mechanism's inertia: a cart stopped dead keeps its pole swinging, with the momentum the impulse leaves it. An impact slower than 10⁻⁴ m/s or rad/s stops dead, so bounces end. A joint at rest on a stop and pushed into it is held there by a force on that joint alone, until it is pulled away. A slider's limits are where its body's origin stops, not its shape's edge: a cart 0.4 m wide with its origin at its centre and a stop at 2.4 m reaches 2.6 m. Each given bound is a parameter, `<joint>_lower` and `<joint>_upper`, and a given restitution `<joint>_restitution`; stops never reached change no result, bit for bit. The kernel finds the instant through the block capability `Events` ([block contract](../architecture/block-contract.md)).

A body that floats freely is three joints through massless bodies: two prismatic (along x, then turned π/2 along y) and a revolute one.

## Parameters

Every number of a row is a parameter of the block, the row's value its default: sliders, studies, `params` and wires work on them as on any parameter.

| Parameter | From |
| --- | --- |
| `g` | gravity, m/s², default 9.81 |
| `<body>_mass`, `<body>_inertia`, `<body>_centre_x`, `<body>_centre_y` | the body's columns |
| `<joint>_at_x`, `<joint>_at_y`, `<joint>_turn` | the joint's place |
| `<joint>_damping`, `<joint>_stiffness`, `<joint>_rest` | moving joints |
| `<joint>_angle0`, `<joint>_rate0` (revolute), `<joint>_position0`, `<joint>_speed0` (prismatic) | `start`; they act when the run starts again |
| `<joint>_torque` (revolute, N·m), `<joint>_force` (prismatic, N) | each moving joint: what drives it, default 0 |
| `<body>_fx`, `<body>_fy` (N), `<body>_torque` (N·m) | each body: a force at its centre of mass in world axes and a torque, default 0 |
| `<body>_end_x`, `<body>_end_y`, `<body>_width` (rod), `<body>_size_x`, `<body>_size_y` (box), `<body>_radius` (disc) | a body given a shape only: its sizes, in m, role `geometry` |

A number changed while the model runs acts from the next evaluation; the joints keep their coordinates.

Roles ([ADR 0109](../decisions/0109-parameter-roles-key-parameters-port-groups.md)): centres, joint points, turns and rests are `geometry`; masses, inertias, damping, stiffness and `g` are `property`; starts are `start`; forces and loads are inputs with defaults, not a role (ADR 0115). The outputs of the joints form the group `joints`, the rows `bodies`. Its node shows, unless the model's `show` says otherwise, the joints' coordinates and rates and whatever is wired; the forces, the energy and the rows are hidden until shown or wired (ADR 0115 point 5).

Forces and loads are inputs with default 0 ([ADR 0115](../decisions/0115-parameters-are-set-inputs-are-wired.md), which superseded ADR 0106's parameters): set like parameters while nothing is wired; a controller's output wired to `cartpole.slider_force` drives it, read at every evaluation, and inside a fused group at every stage; what nothing drives stays at its value. No output depends on a force at the same instant, so a controller wired from the joints back to a force makes no algebraic loop. Wired to typed equations, the block is solved with them as one ODE (fusion), so a controller acts within the step.

## Ports

| Port | Direction | Unit | Present |
| --- | --- | --- | --- |
| `<joint>_angle`, `<joint>_rate` | output | rad, rad/s | each revolute joint |
| `<joint>_position`, `<joint>_speed` | output | m, m/s | each prismatic joint |
| `energy` | output | J | always: kinetic, plus the potential of gravity (0 at the world's origin) and of the joints' springs |
| `x`, `y`, `angle`, `vx`, `vy`, `omega` | output over the rows `bodies` | m, m, rad, m/s, m/s, rad/s | always: each body's frame (its joint's point and angle) in the world and its origin's velocity; ids 0, 1, … in row order |

Its forces and loads are inputs with default 0 (above). The other numbers are parameters, which a wire does not feed: a model that must drive one lists it in the block's `inputs` ("Make it an input", ADR 0115).

A scene draws the bodies with one frame over the rows and a layer per shape in it:

```json
"frames": {"body": {"x": "cartpole.x", "y": "cartpole.y", "angle": "cartpole.angle"}}
```

## Its picture, `bodies`

The block offers a picture ([ADR 0114](../decisions/0114-block-types-bring-default-pictures.md)): the template `BLOCK/bodies` (`cartpole/bodies`), built from its rows. Each body is drawn in its frame as its shape, true to size: a rod (the scene's `rods` primitive) from its joint to its end, a box or a disc about its centre of mass, with a grey dot at the centre of mass and a larger one at the joint. A body without a shape is a stick from its joint to its centre of mass and a disc at the centre, as before shapes. Each slider's track is drawn under the bodies, along its axis through its zero, `track` long (5 m); with both stops it runs from one to the other instead, and each stop is a grey bar across it, bound to `<joint>_lower` and `<joint>_upper`. The frames are composed from the joints, bound by name to the block's coordinates (`hinge_angle`) and geometry parameters (`hinge_at_x`, `pole_centre_y`), so the picture follows the run and a slider. It offers each body's frame by the body's name (`rig/pole` when drawn as `rig`), and takes the parameters `track`, `colour`, `outline` (the line around each shape, `black`, so bodies that overlap are told apart), `width` and `size` (the stick's width in screen points and the disc's radius, 0.05 m, for bodies without a shape). The shapes' sizes are bound to their parameters by name, so a slider on `pole_width` changes the drawing.

## Its sketch

A mechanism's type names an editor, `mechanism` (`describe mech.planar` gives `"editor": "mechanism"`; typed equations name `equations`), and the Definitions pane opens it there ([ADR 0116](../decisions/0116-mechanism-sketcher.md)). The sketch is the mechanism at its start pose with its parameters' values now, true to size, y up: a grid with a scale bar; each body's shape tinted, outlined and named, or a line from its joint to a dot at its centre of mass when it has no shape; a centre-of-mass mark on each body; a pin for a turning joint, a square for a weld, a small block on a slider's dashed track, which runs between its stops when it has both; a bar across the track at each stop, and a dashed ray from a hinge's pin, capped, along the angle its body's x axis stops at; the ground hatched beside a slider's track or under a pin or weld on it, marking that joint fixed to the world; gravity's arrow and size at the top right.

`explain --definition BLOCK` gives it as `sketch` (`sketch_error` when the rows do not build): `bodies`, each with its `name`, `row`, `shape`, its `outline` in the world (a closed polygon, empty for a point), `centre`, `origin`, `angle` and `centre_local`; `joints`, each with its `name`, `kind`, `row`, `parent`, its point `at`, a slider's `track`, on the ground the `ground` line, its `zero` (where `at` puts it), its parent's `parent_origin` and `parent_angle`, its `turn`, its `start` coordinate and its `stops`, each `{"upper": false, "value": -2.4, "mark": [foot, end]}`; `gravity`; `bounds`; and `handles`, each `{"handle": "pin", "row": 1, "at": [x, y]}`.

### Editing by handles

Selecting a body (pressing it in the sketch, the tree, the table or a scene) shows its handles, and dragging one writes the column it stands for into the body's row, as one edit, undone like any other ([ADR 0116](../decisions/0116-mechanism-sketcher.md) point 4):

| Handle | Drawn as | Writes |
| --- | --- | --- |
| `pin` | a ring on the joint | `at`, where it joins its parent, in the parent's frame |
| `track` | an arrow at a slider's track's end | `turn`, the track's direction |
| `end` | a square at a rod's tip | `end`, in the body's frame |
| `corner` | a square on each corner of a box | `size`, about the centre of mass |
| `rim` | a square on a disc's rim | `radius` |
| `lower`, `upper` | a square at the end of a stop's bar or ray | that side of `limits`; a stop stays beyond the start and its other stop |
| (the body) | the body itself | the joint's `start` coordinate: turned about its pin or slid along its track (a welded body does not move), kept within its stops; the rate is kept |

Dragging any body selects it and moves its start. Hold Ctrl (⌘ on a Mac) to snap onto another body's handle, centre of mass or joint within a few points, else onto the grid. The drag is drawn as it goes; letting go writes it. Lengths are written to 0.1 mm and angles to 0.1 mrad. Values set beside the rows for that column (`pole_end_x` in the block's `params`) go, so the row's is used. A pin dropped on another body reattaches it (below). Damping, stiffness, rest and the masses have no handle: they are typed in the table. Headless, the same edit is `Edit::SketchDrag` in the session; an agent writes the rows instead. `simsandbox render FILE --out IMAGE.png --definition BLOCK` draws it with the names, whatever views the file writes. A block that is not a mechanism draws its own pictures at t = 0, if it offers any.

### Building by drawing

The tools above the sketch build the mechanism by drawing it ([ADR 0116](../decisions/0116-mechanism-sketcher.md) point 5). Each drawing is one edit, undone like any other, and adds one row:

| Tool | Drag | The new body |
| --- | --- | --- |
| **Rod** | from its joint to its far end | `shape: rod` with `end` |
| **Box** | from its centre (its joint) to a corner | `shape: box` with `size` |
| **Disc** | from its centre (its joint) to its rim | `shape: disc` with `radius` |
| **Track**, then a shape | along the track, then the body on it | sliding along the track: its zero at the track's middle, `limits` at its ends, its `start` where the body was pressed |

A body is joined to the body under the press (for a track, under the track's start), else to the ground. It turns there (`revolute`, named `pin1`, `pin2`, …). Hold Shift to make it slide along x (`prismatic`, `slide1`) or Alt to weld it (`fixed`, `weld1`). Its joint's `turn` keeps it as drawn on a parent that is turned at the start. Its name comes from its shape (`rod1`, `box1`, `disc1`). Its mass is 1 kg, and its centre and inertia are a uniform body's of its shape (Mass from shape). Its row goes after its parent and the bodies hanging from it, so the table stays in tree order. Rename and retype it in the table. Ctrl snaps the drag's ends to points and the grid. Esc drops a track waiting for its body and returns to Select.

- **Reattach:** with Select, drop a joint's pin on another body: the body hangs from that one there, keeping its angle at the start (`parent`, `at` and `turn`). Dropped on its own body or on a body hanging from it, the pin only moves, as a body cannot hang from itself. To hang a body from the ground again, set its parent in the table.
- **Remove** (the button, or Delete over the sketch) removes the selected body. When bodies hang from it, it asks whether to remove them too or hang them from its parent.
- **Closed loops are refused:** a rod whose far end lands on a joint would join two bodies at once. Closed loops are not supported yet ([ADR 0103](../decisions/0103-rigid-body-engine.md) point 5).

A mechanism with no bodies opens on the ground, ready for the first body. Headless, the edits are `Edit::SketchDraw` and `Edit::RemoveBody` in the session, and the geometry is `simsandbox_mech::drawing`. An agent writes the rows instead. `simsandbox-app FILE --view definitions --select BLOCK` opens on the sketcher.

A model that writes no views opens with it. To draw it in a scene of your own and grab a body with an `input.pointer` block `hand`:

```json
{"draw": "template", "name": "rig", "template": "cartpole/bodies", "bind": {"hand": "hand"}}
```

`check` lists it under `pictures` with its inputs, parameters and frames.

### Ports, Try and Repeat

[ADR 0116](../decisions/0116-mechanism-sketcher.md) points 6–8:

- **Ports from the sketch.** Below the sketch, each part lists its own ports ([ADR 0119](../decisions/0119-mechanism-editor-shows-the-selection.md)):
  - a selected joint, **Ports of JOINT**: its coordinate and rate (outputs) and its torque or force (an input);
  - a selected body, **Loads on BODY**: its `_fx`, `_fy` and `_torque` (inputs);
  - nothing selected, **Every body's pose**: the pose rows `x`, `y`, `angle`, `vx`, `vy` and `omega`, one checkbox for the six.

  **On the node** shows a port on the block's diagram node (ADR 0115's `show`, one `Edit::ShowPorts`). A wired port is always shown, so its box is ticked and greyed. Each shown joint port is tagged at its pin and each shown body load at the body's centre of mass (`hinge: angle · rate`); tags at one place stack. A weld has no joint ports. `explain --definition BLOCK` gives them as `ports`, one list per row of `{"names": [...], "input": bool, "joint": bool, "what": "..."}`, and the ports shown as `show`.
- **Try** runs the mechanism alone for 3 s: under gravity, its inputs at 0 (nothing is wired), its parameters at their values now, with the block's own method at 1/600 s steps. It plays at 60 frames a second, then the sketch returns to the start. **Stop** ends it early. Nothing is recorded: the model's run and history are untouched. A run that fails or blows up plays up to that point and says why. Headless, the same run is `simsandbox_session::definition::trial` (or `simsandbox_mech::trial::trial`), giving each body's pose per frame. `Sketch::moved` draws the sketch at those poses.
- **Repeat ×n** (beside Remove) copies the selected body n times (at most 1000). Each copy hangs from the one before on its own joint, which has the same columns. A rod's copy is joined at the previous rod's far end; any other shape's copy is joined at the original's `at`. Names are numbered from the original's with its digits dropped: `link1` gives `link2`, `link3`, …, and `pole` gives `pole1`, `pole2`, with joints `hinge1`, `hinge2`. The copies go after the original's subtree; bodies hanging from the original are not copied. It is one edit, `Edit::RepeatBody { block, body, n }`. In Python it is `Model.repeat_body(block, body, n)`, which returns the note (`"chain: repeated link1 49 times: link2 to link50"`).

## In the app

Double-click the block's node (or select it and open **Definitions**) to edit it there ([ADR 0118](../decisions/0118-definitions-is-the-block-editor.md)): what it does, with Plot, Draw bodies, Wire into it, On the node and Make an input; its sketch; under the sketch, what is selected in it; the table of all bodies, folded; then its parameters and inputs, key ones first.

Under the sketch is only what is selected ([ADR 0119](../decisions/0119-mechanism-editor-shows-the-selection.md)). Bodies and joints are selected apart: press a joint's pin (a slider's block, a weld's square) for the joint, and a body's shape for the body. A child's pin over its parent's is the child's. The sketch marks the selected part and shows only its handles.

- **A joint:** its name and the body it carries; its kind; the body it joins it to (`ground` or a body above); `at` and `turn`; and for a joint that moves, its `start`, damping, stiffness, spring's rest and stops (either left empty for none; clearing both removes the restitution too). Then its ports.
- **A body:** its name, the joint it hangs by, and ↑ ↓ to move its row; its mass, centre and inertia; its shape with its sizes, **Mass from shape** and an optional density for it. Then its loads. Remove and Repeat (above the sketch) act on a selected body.
- **Nothing:** the mechanism's own parameters (`g`, `track`), each applied as it is typed, and the pose rows' **On the node**.

**All bodies** is the table of every body: its name, its joint's name, the joint's kind and its parent. `…` selects that body; `+ body` adds a body on a turning joint hanging from the last one. Pressing on a body in a scene selects the block and that body (a joint's port, such as `slider_position`, selects the joint), and a view drawing the selected mechanism offers **definition**, which brings Definitions to the front. `explain --definition BLOCK` still gives every row, and the bodies and joints as a tree from the ground as `graph`. The live picture stays on the Stage's scenes.

Each change is one edit of the model (`Edit::SetMechanism`), undone like any other. Renaming a body or a joint renames the ports and parameters it makes, and the wires, sliders, scheduled inputs and views that name them. A port or parameter that goes (a body removed) takes its wires with it. A change that `check` refuses (a body moved above its parent, a welded joint that still has damping) waits as a draft with the error at its row and column; the running model stays. The numbers are also parameters, so a slider on `pole_mass` changes the value while the model runs, without editing the row.

## Methods

`method` as for equation blocks: `rk4` (the default), `dopri5`, `trbdf2`, `backward_euler`. RK4 is fourth order; Dormand–Prince controls its error and carries long chains through their whip; TR-BDF2 is second order and damps. None is labelled verified.

## What `check` refuses

At the row and column (`bodies[1].parent`): a name that is not a name, used twice, or `ground`; a parent not listed before the body; an unknown kind or column; a negative mass, inertia, damping or stiffness; numbers that are not finite; a fixed joint with a start, spring or limits; limits with the lower not below the upper, or a start outside them; a restitution without limits or outside 0 to 1. A joint whose bodies beyond it give it no mass or inertia to move. Any setting: a mechanism has none (files with the older `actuated` and `loaded` are read with them removed, ADR 0106). Two ports or parameters that the rows' names would make the same.

## Example: the cart-pole

```json
{
  "name": "cartpole",
  "type": "mech.planar",
  "bodies": [
    {"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1.0},
    {"name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute",
     "mass": 0.1, "centre": [0, 0.5], "inertia": 0.0083, "start": [0.1, 0]}
  ]
}
```

Outputs `cartpole.slider_position`, `cartpole.slider_speed`, `cartpole.hinge_angle`, `cartpole.hinge_rate`, `cartpole.energy` and the rows; inputs with defaults `cartpole.slider_force` (wired from a controller), `cartpole.pole_fx` and the rest; parameters `cartpole.pole_mass` and the rest. The example (`examples/cartpole.ssbx.json`) is three parts (ADR 0115): this mechanism, `control`, an LQR law in typed equations driving `slider_force`, and `grab`, a use of the model `grab_spring` defined in the file, a damped spring toward the pointer driving `pole_fx` and `pole_fy` while the pole is held. Its slider stops at ±2.4 m (`"limits": [-2.4, 2.4]`), which the LQR keeps the cart well inside: the run is the same bytes as without them.
