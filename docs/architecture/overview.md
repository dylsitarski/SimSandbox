# Architecture overview

_Last updated: 2026-11-25_

SimSandbox has five layers. Only the kernel and the model graph are new code; interfaces and backends are replaceable around them. The kernel never contains physics: it schedules Blocks, checks units, stores state and records provenance, which is what lets a CFD solver, an ODE and a neural network sit in one graph.

```mermaid
flowchart TB
  subgraph I["Interfaces"]
    canvas["Visual canvas"] --- py["Python / Jupyter"] --- ai["AI assistant"] --- views["Live views"]
  end
  subgraph M["Model graph"]
    graph["Blocks = model definitions + chosen methods,<br/>unit-aware ports, parameters, state; one plain-text file"]
  end
  subgraph K["Kernel · Rust, no physics"]
    sched["Co-simulation master"] --- units["Units and types"] --- state["State store"] --- prov["Provenance"]
  end
  subgraph B["Backend plugins · wrap mature solvers"]
    eq["Equations and ODEs"] --- phys["Physical networks"] --- rigid["Rigid body"] --- cfd["CFD and FEM"]
    agents["Agents and events"] --- ml["ML models"] --- fmi["FMI and external"]
  end
  subgraph R["Runtimes"]
    desk["Desktop app"] --- cli["Headless CLI"] --- cluster["Cluster or cloud"]
  end
  I -->|edit and drive| M -->|compiled into a schedule| K -->|step and exchange data| B -->|runs on| R
```

## Concepts

The user-visible concepts, kept few on purpose ([ADR 0070](../decisions/0070-studies-are-blocks.md)). An ADR that adds one says why these cannot express it; removing one is a gain.

| Concept | What it is |
| --- | --- |
| Block | A machine: typed input and output ports with units and shapes, parameters, kernel-owned state and tables, one labelled method. Every kind of physics, math and ML is a block type registered by a domain; so are input blocks, conversions and studies |
| Model | A graph of blocks in a file or a definition (`models`); used in another model it is a block of that model (a use), on its own clock or its user's, changed and fed on only through its interface ([ADR 0110](../decisions/0110-encapsulated-models.md)) |
| Document | The model as a person has edited it in the app. The run follows it whenever it works, and goes on with the last version that did meanwhile ([ADR 0125](../decisions/0125-edits-are-kept-the-run-follows.md)) |
| Held changes | Edits and values the document has and the run does not get until Apply, though they work: for changes that belong together ([ADR 0125](../decisions/0125-edits-are-kept-the-run-follows.md) point 2) |
| Connection | A wire from an output to an input, checked for direction, shape and unit |
| Parameter | A named, unit-aware value of a block, or declared by a model with formulas; set, not wired ([ADR 0115](../decisions/0115-parameters-are-set-inputs-are-wired.md)). An input may have a default, set as a parameter is while nothing feeds it |
| Study | A block whose definition is a model and a `sample`: it runs the model at each point and outputs arrays by run |
| Activation | When a part acts, from a signal on its `activate` input: once on a rise, fall or change, or while it is high, holding its results otherwise ([ADR 0088](../decisions/0088-activation.md); studies and used models, which also have `restart` to start again) |
| Members | A model over a set of members (array cells, agents, study points): rows with ids, collapsed by array functions; how they interact and how time passes are choices of the family |
| Plugin package | A folder with a manifest that a model lists under a short name: it carries models, blocks and views with their code (WebAssembly, or for blocks a program of the user's machine, [ADR 0126](../decisions/0126-plugin-processes.md)), as one thing ([ADR 0123](../decisions/0123-plugin-manifest-and-contract.md)) |
| Observer | Reads results without changing them, outside the model hash: probes (record), filters (derive) and views (show). It may read inside a used model by path, marked as reaching inside; what feeds a result reads only a model's outputs ([ADR 0110](../decisions/0110-encapsulated-models.md)) |
| Run settings | `run`: step, end, seed, scheduled inputs |

## The model language

The model file is a declarative language, and every interface is a front end to it ([ADR 0111](../decisions/0111-a-declarative-modelling-language.md), [vision](../vision.md#a-modelling-language-not-a-library)):
- the app reads and writes it;
- the CLI checks, runs and explains it;
- the Python package builds it.

Its rules:

- **A model is data.** Loading a file evaluates no code from it. Procedures live inside blocks (typed equations, block types from domains and plugins, wrapped codes), never in how blocks are composed.
- **Composition is declarative.** Nesting, interfaces and encapsulation ([ADR 0110](../decisions/0110-encapsulated-models.md)), and later extension, replaceable parts and replication, are constructs of the file, so every front end sees them and `check` holds them.
- **Its meaning is one.** The same file gives the same results through every front end, bit for bit on one platform.

Its semantics are spread over the ADRs; a single language reference is in [Next up](../STATUS.md#next-up).

## Crate map

| Crate | Layer | Status | Contents |
| --- | --- | --- | --- |
| `crates/simsandbox-core` | Kernel | Exists | `block.rs` (contract, labels), `units.rs`, `graph.rs` (model graph), `sim.rs` (master, snapshots), `table.rs` (populations of rows, ADR 0034), `random.rs` (counter-based random numbers), `parallel.rs` (independent units of work on several cores, used when worth it, ADR 0066 step 6), `registry.rs` (block types by name), `reading.rs` (the load context: which files a model may read, ADR 0092), `error.rs` |
| `crates/simsandbox-expr` | Backend support: expressions | Exists | Parser and evaluator for typed equations, parameter formulas and derived signals ([ADR 0017](../decisions/0017-typed-equations.md)); `program.rs`: expressions compiled to an instruction list over registers, scalars and arrays alike (stencils with edge conditions, reductions), which typed equations run; `cells.rs`: large arrays' cell-by-cell work in phases, on several cores and reading states and writing rates where the integrator keeps them ([ADR 0062](../decisions/0062-probes-recording-and-replay.md) step 3) ([ADR 0060](../decisions/0060-arrays-in-typed-equations.md)); `units.rs`: the dimension of an expression and evaluation in SI, shared by equations and formulas ([ADR 0045](../decisions/0045-units-in-typed-equations.md), [ADR 0046](../decisions/0046-units-of-declared-parameters.md)); depends on `simsandbox-core` for units |
| `crates/simsandbox-compiled` | Backend support: compiled typed equations | Exists | Large arrays' phases of cells compiled by Cranelift into the process, two cells at a time inside lines, the interpreter's bits; kept by what they compile, so rebuilding a model compiles nothing; `SIMSANDBOX_INTERPRET=1` turns it off ([ADR 0084](../decisions/0084-where-typed-equations-stop.md)). `native`: Rust generated from the phases, built with the user's toolchain, cached, checked bit for bit, used once checked ([ADR 0089](../decisions/0089-native-code-for-typed-equations.md)). `vector_state`: clears the vector registers' upper halves after faer's AVX kernels ([performance](../design/performance.md#the-vector-registers-after-faer-2026-11-19)). The only crate allowing unsafe code, in the modules that run compiled code, load libraries and clear the vector registers |
| `crates/simsandbox-eq` | Backend: equations | Exists | `ode.rs` (`OdeSystem`, `OdeBlock`), `integrators.rs`, `group.rs` (fusion), `loops.rs` (what solves algebraic loops), `systems.rs` (examples), `symbolic/` (typed equations. A definition is built in phases, each a function with a typed result the next reads, `parse.rs` running them in order: `statements.rs` reads every line once as a `Statement`; `declare.rs` (with `starts.rs`, `axes.rs`) what the lines declare; `shaped.rs` (with `shapes.rs`, `rules.rs`) which axes each quantity is over; `units.rs` each unit and every line balanced; `layout.rs` the registers; `program.rs` (with `lower.rs`) the programs; `functions/` the language's array functions, one `Function` per name (`Function::by_name`, the only place a name becomes one) and, by family, each one's shape, unit and lowering rules together, which the passes match exhaustively; `tables.rs` and `interface.rs` the tables, ports and parameters. `evaluate.rs` runs a set, `explicit.rs` is the block of maps, formulas and tables; the language is in the [reference](../reference/typed-equations.md), `eq.equations`), `input.rs` (input blocks, ADR 0058), `registry.rs` (file types) |
| `crates/simsandbox-mech` | Backend: mechanisms | Exists | Trees of rigid bodies in the plane ([ADR 0103](../decisions/0103-rigid-body-engine.md), [ADR 0105](../decisions/0105-mechanism-file-form.md), [reference](../reference/mechanisms.md)): `tree.rs` (spatial algebra; Featherstone's articulated-body algorithm, and the composite rigid-body algorithm with recursive Newton–Euler as its test oracle; poses, energy, momentum), `rows.rs` (the `bodies` rows read and checked), `block.rs` (`Mechanism`, an `OdeSystem` in the equation domain whose numbers are its parameters; `MechBlock`, which also writes the bodies' frames as rows; `mech.planar`) |
| `crates/simsandbox-plugins` | Backend: plugins | Exists | Blocks and views whose code is a plugin's: WebAssembly, in Wasmtime ([ADR 0123](../decisions/0123-plugin-manifest-and-contract.md)): `host.rs` (a module running: numbers in and out; printing dropped, no other imports; bounded memory and time), `block.rs` (its blocks as equations, formulas or steppers), `view.rs` (its views as view types), `checks.rs` (steps repeated, unlisted reads), `limits.rs`, `template.rs` (a new plugin to start from, its files in `template/`); for code that is a program ([ADR 0126](../decisions/0126-plugin-processes.md)) `programs.rs` (which may run on this machine) and `process.rs` (one running); `sdk/` is what plugins include |
| `crates/simsandbox-file` | Model graph: files | Exists | JSON model files, `controls`, JSON Schema ([ADR 0007](../decisions/0007-json-model-files.md)); `packages.rs`: plugin packages ([ADR 0123](../decisions/0123-plugin-manifest-and-contract.md)); `problems.rs`: everything wrong with a model, each at its place ([ADR 0125](../decisions/0125-edits-are-kept-the-run-follows.md)); `runs.rs`: run files and the model hash ([ADR 0059](../decisions/0059-run-files.md)); `subsystems.rs`: subsystems and declared parameters, flattened on load, formulas as a `ParamPlan` ([ADR 0043](../decisions/0043-subsystems.md)); `sampling.rs` (study designs), `schedule.rs` (when probes sample, ADR 0062) and `hold.rs` (a probe feeding its model, ADR 0063), moved from the kernel ([ADR 0098](../decisions/0098-the-kernel-holds-the-contract.md)); depends on `serde`, `serde_json`, `simsandbox-expr` |
| `crates/simsandbox-cli` | Runtime: headless | Exists | `simsandbox` binary: `run`, `check`, `describe`, `schema`, `render`, `start-from`, `upgrade`; exit status by kind of failure and `--errors json` ([ADR 0099](../decisions/0099-cli-exit-codes-and-json-errors.md), [guide](../guides/headless.md)) |
| `crates/simsandbox-session` | Interfaces: shared | Exists | The open model as every interface uses it ([ADR 0041](../decisions/0041-headless-interface.md)): `session/` (the simulator and the loaded model in `mod.rs`, coordinating parts each in a file of its own: `catalogue.rs` what a step yields and what views bind, `recording.rs` the shared history, `probes.rs` further probes and their filters, `rewind.rs` snapshots and the recorder, `inputs.rs` the input track, `going_on.rs` taking the place of another version's run; `Session`'s public methods are the same whichever part does the work), `probe.rs` (what further probes record, when and how long, [ADR 0062](../decisions/0062-probes-recording-and-replay.md)), `filters.rs`, `views.rs` (view tiles from `controls.views`), `problems.rs` (what keeps a model from running) and `offers.rs` (the usual ways to put it right, as edits, [ADR 0125](../decisions/0125-edits-are-kept-the-run-follows.md)), `diagram.rs` (the model graph, its automatic layout and the canvas's edits as file changes) and `diagram_paint.rs` (the diagram drawn with egui, for the window and headless images alike; no pointer or keyboard handling: the canvas that edits is the app's `canvas.rs`, [ADR 0042](../decisions/0042-node-canvas.md)), `describe.rs` (type catalogue and model checks as JSON), `run.rs` (headless runs, with probes, and the study runner), `runs.rs` (run files as the CLI, Python and the app use them: a run's model beside it, what to replay, checks, the runs kept beside a model), `study.rs` (the study block, ADR 0070), `render.rs` and `raster.rs` (views to PNG on the CPU), `examples.rs` |
| `crates/simsandbox-app` | Runtime: desktop | Exists | eframe + egui + wgpu ([ADR 0008](../decisions/0008-native-egui-ui.md)): `live.rs` (the open model on its worker thread: commands, published model and status, [ADR 0035](../decisions/0035-simulation-worker-thread.md)), `pacing.rs` (wall-clock pacing, [ADR 0010](../decisions/0010-live-loop-pacing.md)), `app/` (the window: `mod.rs` the app and its dock, a file per pane or concern: `files.rs`, `toolbar.rs`, `run_menu.rs`, `definitions.rs` (the Definitions pane), `values.rs` (the Controls, the values Definitions shows) and `param_rows.rs`, `find.rs` (Find in the top bar), `forms.rs` (study, search, file designs), `views.rs`, `diagram_tab.rs`, `editors.rs`, `data.rs` (a cut filter's form); questions and forms that cover the window in one `Modal`), `checking.rs` (checking it on a thread of its own), `diagram.rs` (the document, [ADR 0125](../decisions/0125-edits-are-kept-the-run-follows.md), and the Diagram tab: every edit of the model goes through it), `canvas.rs` (the node canvas: selection, dragging, wiring, menus, over `simsandbox-session`'s painting); the open model itself comes from `simsandbox-session` |
| `crates/simsandbox-agents` | Backend: agents | Exists | Agent block types on kernel tables ([ADR 0034](../decisions/0034-agent-domain.md)): `update.rs` (update orders and sharing), `grazers.rs` (`agents.grazers`) |
| `crates/simsandbox-views` | Interface: views | Exists | History of recorded signals, view contract and registry, built-in views (`values.rs`: numbers and tables), 3D projection ([visualization](visualization.md)) |
| `python/` (`simsandbox-py`) | Interface: Python | Exists | The `simsandbox` Python package: PyO3 extension over `simsandbox-session` plus a Python layer (`Model`, `Results`); its own Cargo workspace, built with maturin |
| further domain crates | Backends | Planned | e.g. `simsandbox-rigid`, `simsandbox-ml`, `simsandbox-fmi` |

Dependency rule: domain crates depend on `simsandbox-core`; the kernel depends on no domain crate. Runtimes and interfaces depend on whatever they host.

## Data flow of a run

1. A model file is parsed, the models it uses on its clock are expanded into their blocks (`use/inner`) and parameter formulas evaluated ([ADR 0043](../decisions/0043-subsystems.md), [ADR 0068](../decisions/0068-one-kind-of-nested-model.md)), and each block is built by name from a `Registry` that domain crates fill (`simsandbox_file::load`), or Blocks are added in code. Blocks start with default parameters, then the file's values are applied; connections are checked for direction, shape and unit (both ends the same unit; conversions are `units.convert` blocks, [ADR 0045](../decisions/0045-units-in-typed-equations.md)).
2. `Simulator::new` checks every input is connected, lets each Block initialise its kernel-owned state, computes initial outputs and copies them to inputs.
3. `Simulator::step(dt)` calls `do_step` on every Block with the inputs from the previous exchange (Jacobi), then exchanges outputs to inputs again.
4. `Simulator::set_param` changes a parameter between steps, and the block's outputs are refreshed at the start of the next step, so the change acts in that step; any finite value is accepted; the `ParamSpec` range is only a suggestion ([ADR 0011](../decisions/0011-parameter-entry.md)). `Simulator::model()` exposes Block specs and current parameter values to interfaces.
5. `Simulator::restart` re-initialises every Block from the current parameter values, so changed initial conditions take effect; a Block with a saved start (`Model::set_start`, a model file's `start` entry) then takes that state and those table rows instead ([ADR 0042](../decisions/0042-node-canvas.md)).
6. Snapshots copy time, all states, outputs and parameter values; `restore` rewinds to one, so a rewind also undoes parameter changes made after the snapshot. `Simulator::point` gives the same by name, and `go_on_from` starts another version of the model there ([ADR 0125](../decisions/0125-edits-are-kept-the-run-follows.md)).
7. Inputs ([ADR 0058](../decisions/0058-inputs-live-scheduled-replayed.md)): the session keeps an input track of events `(t, key, value)`, a schedule (the model's `run.inputs` or a run file's) and recorded live input, and applies the events due before each step through `set_param`. After a rewind, the recorded input ahead is kept and replayed; new live input drops it from that time on. Run files beside the model ([ADR 0059](../decisions/0059-run-files.md), `simsandbox_file::runs`) hold a run's events, seed, settings and the model's hash. Input blocks (`input.value`, `input.pointer` in `simsandbox-eq`) are stateless blocks whose outputs are their parameters.
8. Data files ([ADR 0063](../decisions/0063-probes-on-wires.md)): blocks read the files their settings name (`TypeInfo::file`, e.g. `input.file`) from the model file's folder, given as `BlockConfig::folder` or by the thread's load context (`reading.rs`: the folder, the project folder and the folders granted, [ADR 0092](../decisions/0092-what-a-model-file-may-read.md)). Every path a model names goes through `reading::find`, which refuses one outside them and notes it for `check`; code that loads models on a thread of its own takes the context along (`reading::current`, `reading::with`). The files' contents are part of a run's model hash (`Loaded::data`).
9. Models that use model files ([ADR 0066](../decisions/0066-models-nest-as-blocks.md)): `simsandbox_file::compose` walks the tree of uses and gives a flat list of clock domains (each one `Simulator`, built from one file's own blocks) and of probe links; `simsandbox_session::compose` runs them through exact 128-bit ticks (`simsandbox_core::clock`), stepping apart between instants and, at shared instants, in link order, with probes driving input blocks (`Simulator::refresh` applies them at once). The app runs them as one `Simulator` with clocks (`Model::set_clocks`, `compose::load_merged`): each block steps at its clock's instants and takes its inputs only then. A clock steps every `dt`, or to listed instants (`Clock::times`, in exact ticks): a model with no states reading data steps at its data's sample times (`Block::instants`, `simsandbox_file::data_times`), and a run only data drives ends at the last one ([ADR 0067](../decisions/0067-experiments-and-time-from-data.md) step 4). Since 2026-11-14 headless runs step that one simulator too (`simsandbox_session::compose::merged`, [ADR 0090](../decisions/0090-one-engine-for-nested-models.md)); the runner of separate simulators described here is deleted, and `load_composition`'s domains remain as what names the models, their clocks and links.

10. Activation ([ADR 0088](../decisions/0088-activation.md)): `Model::activate` registers a set of blocks (an activated use's) with the blocks giving its `activate` signal (and mode) and `restart` signal. Before each step of a clock, `Simulator::gate` compares each signal with its last level (kept in snapshots): an edge of `activate`, or a rise of `restart`, starts the set's blocks again at their clock's present time (as `restart` does for all); under `while`, low holds them: they are not stepped and outputs resolve without them. Fusion stops at an activated use's boundary.

Same-domain fusion: the master advances fused groups of equation Blocks as one system with one method; model files form them automatically ([ADR 0023](../decisions/0023-automatic-fusion.md)), with stateless equation Blocks (formulas, unit conversions) joining the group they connect ([ADR 0051](../decisions/0051-stateless-blocks-join-fused-groups.md)), also when it is one Block with states ([ADR 0095](../decisions/0095-one-block-with-states-fuses-with-its-formulas.md)). Blocks are matched by the method they run as built, options included (`RK4 (1 substeps)`), so a block that leaves its method out fuses with one that names the same default. See [block contract](block-contract.md).

## Tech stack

| Layer | Choice | Why |
| --- | --- | --- |
| Kernel | Rust, native ([ADR 0001](../decisions/0001-rust-core.md)) | Predictable real-time performance with no GC pauses; one binary per OS |
| Desktop UI | egui (eframe) for panels and node editor, wgpu for viewports ([ADR 0008](../decisions/0008-native-egui-ui.md)) | One process with direct GPU access |
| GPU | wgpu (Vulkan, Metal, DX12); CUDA inside specific backends | Full desktop GPU |
| Scripting and research API | Python via PyO3 | Where scientists and ML users already are |
| Equation and DAE backend | Rust-native ODE path now; Julia (ModelingToolkit, DifferentialEquations.jl) as an optional out-of-process plugin | Real-time stays in Rust; heavy DAE work can use Julia |
| Heavy solvers | OpenFOAM, FEniCSx, MuJoCo as local binaries or containers | The desktop app launches and manages them |
| Interop | FMI 3.0, ONNX, plugins ([ADR 0122](../decisions/0122-plugins-packages-webassembly-processes.md)) | Standards keep the ecosystem open |
| Model files | JSON with a block-type registry, a `run` section and an optional `controls` section ([ADR 0007](../decisions/0007-json-model-files.md), [ADR 0012](../decisions/0012-controls-in-model-files.md), [ADR 0013](../decisions/0013-run-section.md)) | Diffable, shareable, AI-generatable |
| Distribution | Desktop installer, headless CLI, containers | Same model file everywhere |
| Sharing | Standalone player app and recorded runs | Recovers most of the value of link-sharing |
