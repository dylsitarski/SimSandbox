# Interaction, parameters and visualization

_Last updated: 2026-10-26_

Because parameters, ports and state are declared metadata, most of the interface can be generated rather than hand-built. The desktop app implements run, pause, restart, rewind with branching, paced playback, live time-series, phase-portrait and 3D trajectory views, and the parameter panel and typed equations ([ADR 0017](../decisions/0017-typed-equations.md): "New model" opens an empty model to add blocks to; a block's equations edited as text in place in Definitions with **Edit text**, [ADR 0118](../decisions/0118-definitions-is-the-block-editor.md)), including discrete maps and formulas explored by sweeping a parameter ([ADR 0021](../decisions/0021-maps-formulas-and-sweeps.md)); everything else here is planned, in the order given in [STATUS.md](../STATUS.md).

## For fun

- Live parameter changes while the simulation runs, with no restart (kernel support exists: `Simulator::set_param`).
- Direct manipulation: drag bodies, paint obstacles into a flow, drop agents, inject a disturbance. Implemented for views that send the pointer (`plot.xy`, the pendulum view) into an `input.pointer` block bound in `controls.inputs` ([ADR 0058](../decisions/0058-inputs-live-scheduled-replayed.md)): pressing on the view sends `x`, `y` and `down` instead of panning, and the model says what a drag does (the "Drag the bob" example pulls the bob with a spring). A scene's layer grabs with an `input.pointer` it names (`"grab"`, [ADR 0093](../decisions/0093-scenes-from-primitive-layers.md)): pressing on one of its instances sends `x`, `y` in the scene's frame, `down` and `picked`, the instance's row id, until released (the "Grab the bob" example, `examples/pendulum-grab.ssbx.json`).
- Pause, rewind and branch from any point (implemented in the app: a rewind slider; snapshots also restore parameter values). Every change made during a run (keys, pointer, sliders, typed values) is recorded at a step boundary; after a rewind, running on replays it ("Replaying input" in the toolbar), and any new input from then on starts a new branch ([ADR 0058](../decisions/0058-inputs-live-scheduled-replayed.md)). Runs ▸ "Save run…" keeps a run beside the model, to replay from the Runs menu or headless, or to make the model's schedule ([ADR 0059](../decisions/0059-run-files.md)).
- Start from here (implemented): the current state becomes where the run starts, saved with the model, e.g. a steady state from which to study a transient ([ADR 0042](../decisions/0042-node-canvas.md)).
- Inputs from keyboard, gamepad and mouse; later sensors or MIDI. Implemented: two keys drive an `input.value` (to its range's ends while held, or at a `rate` per second), as in "Steer the car with keys"; keys typed into a field are not input. Gamepads come with the first demo that needs one.

## For learning

- Control panels generated from `ParamSpec` (implemented): a typed entry field with units for every parameter, and an opt-in slider with a user-set range (initially the suggested range), aimed at real-time models ([ADR 0011](../decisions/0011-parameter-entry.md)). Initial-condition parameters are marked ↻ and apply on Restart, or at once before the run starts. Slider choices and ranges, default speed, default plots and the opening view are saved with the model ([ADR 0012](../decisions/0012-controls-in-model-files.md)); window layout and plot zoom are app settings.
- Playback paced by wall-clock time with a speed control; slow models run in slow motion with the achieved speed shown ([ADR 0010](../decisions/0010-live-loop-pacing.md)).
- Linked views: change a parameter and see the time series, phase portrait and 3D view update together (implemented as three switchable views of the same run; side-by-side views are planned).
- Equation view beside the running model, highlighting the term being changed.
- Guided explorables: a model plus a short narrative and locked or unlocked parameters, shared as one file that opens in the app or the free player.

## For research

- Notebook integration (Jupyter) through the Python API.
- Export of raw results to CSV, HDF5, Parquet and VTK for fields.
- Batch experiment designer for sweeps and design of experiments.

## Visualization layer

Architecture: [visualization](../architecture/visualization.md) ([ADR 0015](../decisions/0015-pluggable-views.md)).

- 2D plots and phase space with GPU-accelerated plotting; 3D scenes and fields with native GPU rendering; graph views for networks and agents.
- Large CFD fields stream decimated data to the viewer and hand off to ParaView for heavy post-processing.

## Three ways to build, one model file

1. Visual canvas: drag and wire Blocks (the app's Diagram tab, [ADR 0042](../decisions/0042-node-canvas.md); positions are saved in the model file, and a run goes on through edits, [ADR 0125](../decisions/0125-edits-are-kept-the-run-follows.md)). Filters and views form a data layer on it, edited without a restart; Undo and Redo step through canvas edits ([ADR 0050](../decisions/0050-data-layer-and-canvas-undo.md)). The Controls (pinned values), inspector, diagram and views are dockable tabs that can be popped out into windows, arranged as the model file saves ([ADR 0053](../decisions/0053-docked-panes-inspector-and-node-values.md), [ADR 0054](../decisions/0054-controls-pane-pins-and-node-toggles.md)).
2. Code: a Python (later Julia) API that produces the same graph.
3. Natural language: an AI assistant drafts Blocks and equations; the result is ordinary, editable model code that passes the same unit and validation checks.

## One node, one thing

The diagram is where a person builds a model (owner, 2026-11-29; [ADR 0115](../decisions/0115-parameters-are-set-inputs-are-wired.md)). Each node does one digestible thing and shows only its interface.

- **A node shows what is fed and what is read:** the inputs and outputs the model chooses (**On the node…**), and every wired port. Values are not on nodes: they are in the Definitions pane (the selected block's, a selected view's, or with nothing selected the model's own), the Overview and the Controls ([ADR 0118](../decisions/0118-definitions-is-the-block-editor.md)). Every value row has a pin (📌) that puts it in the Controls. **Find** in the top bar finds a block, parameter or input by name and shows it in Definitions, at its row.
- **A wire feeds an input.** Parameters are set (by a person, a slider, a study, a schedule). A value that must be driven is made an input (**Make an input…**), keeping its value as its default.
- **Split a node that does two things.** The cart-pole's controller holds a balancing law and a grab spring: two parts, the spring a model used, so it can be used again.
- **Detail is inside:** a deeper level of the diagram (a used model, ADR 0110) or the block's own editor (the Definitions pane, ADR 0108). A double-click on a node opens it: a used model's level, any other node's definition ([ADR 0118](../decisions/0118-definitions-is-the-block-editor.md)). By default Definitions is a tab beside the Controls in the left dock, so it opens beside the diagram.

## Labels in the UI

Speed and accuracy labels appear on the model, on every plot and on every export, with the Block that sets each limit ([method classification](../architecture/method-classification.md)).
