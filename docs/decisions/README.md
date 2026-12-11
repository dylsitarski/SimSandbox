# Decision records

Architecture decision records (ADRs) capture one significant decision each: the context, the decision and its consequences. They are the project's memory of *why*.

## Index

| ADR | Title | Status | Date |
| --- | --- | --- | --- |
| [0001](0001-rust-core.md) | Rust core | Accepted | 2026-10-15 |
| [0002](0002-layered-block-contract.md) | Layered Block contract | Accepted | 2026-10-15 |
| [0003](0003-desktop-first.md) | Desktop-first | Accepted | 2026-10-15 |
| [0004](0004-method-classification.md) | Method classification instead of "one model, three modes" | Accepted | 2026-10-15 |
| [0005](0005-repository-as-source-of-truth.md) | Repository as single source of truth | Accepted | 2026-10-15 |
| [0006](0006-apache-2-license.md) | Apache-2.0 license | Accepted | 2026-10-15 |
| [0007](0007-json-model-files.md) | JSON model files with a block-type registry | Accepted | 2026-10-16 |
| [0008](0008-native-egui-ui.md) | All-native desktop UI with egui and wgpu | Accepted | 2026-10-16 |
| [0009](0009-hobbyists-first.md) | Hobbyists are the first audience | Superseded by 0094 | 2026-10-16 |
| [0010](0010-live-loop-pacing.md) | Pace the live loop by wall-clock time | Superseded by 0035 | 2026-10-16 |
| [0011](0011-parameter-entry.md) | Typed parameter entry; ranges are suggestions | Accepted | 2026-10-16 |
| [0012](0012-controls-in-model-files.md) | Exploration controls are saved in model files | Accepted | 2026-10-16 |
| [0013](0013-run-section.md) | Run settings are saved in a `run` section | Accepted | 2026-10-16 |
| [0014](0014-view-in-controls.md) | The opening view is saved in `controls` | Accepted | 2026-10-16 |
| [0015](0015-pluggable-views.md) | Pluggable views with slots; style options limited to encodings and readability | Accepted | 2026-10-16 |
| [0016](0016-model-curated-views.md) | Models choose the views shown; other fitting views stay one click away | Accepted | 2026-10-17 |
| [0017](0017-typed-equations.md) | A built-in expression parser for typed equations | Accepted | 2026-10-17 |
| [0018](0018-one-xy-plot.md) | One x–y plot replaces the time-series and phase-portrait views | Accepted | 2026-10-17 |
| [0019](0019-equations-without-time.md) | Typed models without time: formulas and discrete maps first | Accepted | 2026-10-17 |
| [0020](0020-methods-for-approximations.md) | Only approximating operations have a method choice | Accepted | 2026-10-17 |
| [0021](0021-maps-formulas-and-sweeps.md) | Maps, formula blocks and parameter sweeps | Accepted | 2026-10-17 |
| [0022](0022-two-parameter-sweeps.md) | Sweeps over two parameters | Superseded by 0028 | 2026-10-17 |
| [0023](0023-automatic-fusion.md) | Automatic fusion of equation blocks, with opt-out and explicit groups | Accepted | 2026-10-17 |
| [0024](0024-heat-map-axes-and-coordinates.md) | Heat map axes and coordinate fields | Accepted | 2026-10-18 |
| [0025](0025-index-aware-view-settings.md) | View settings that depend on the index | Accepted | 2026-10-18 |
| [0026](0026-profile-slices.md) | Profiles of 2D grids as slices | Superseded by 0029 | 2026-10-18 |
| [0027](0027-explicit-experiments.md) | Explicit experiments: sampling, run and reduction | Superseded by 0071 | 2026-10-18 |
| [0028](0028-sweeps-as-samples.md) | Sweeps recorded as samples | Accepted | 2026-10-18 |
| [0029](0029-profile-cuts.md) | Profiles as cuts in any direction | Superseded by 0031 | 2026-10-18 |
| [0030](0030-filters-and-native-visualization.md) | Filters feed views; native visualization grows with need | Superseded by 0032 | 2026-10-18 |
| [0031](0031-cut-filters.md) | Cuts as filters with simple modes | Accepted | 2026-10-18 |
| [0032](0032-filters-as-a-graph.md) | Filters stored as a graph, shown on the node canvas later | Accepted | 2026-10-18 |
| [0033](0033-phase-1-plan.md) | Phase 1 order and scope: agents first, grazing model, headless Python | Superseded by 0036 | 2026-10-19 |
| [0034](0034-agent-domain.md) | Agent domain: kernel-owned tables, update order per block, counter-based randomness | Accepted | 2026-10-19 |
| [0035](0035-simulation-worker-thread.md) | The simulation runs on a worker thread; pacing as before | Accepted | 2026-10-19 |
| [0036](0036-python-blocks.md) | Python-defined blocks in Phase 1, in process, state in the kernel; revised Phase 1 order | Superseded by 0038 | 2026-10-19 |
| [0037](0037-when-parameter-changes-apply.md) | Sliders apply while dragged for real-time models, on release otherwise | Accepted | 2026-10-22 |
| [0038](0038-phase-1-revised.md) | Phase 1 revised: user-defined blocks decided later; headless interface before the canvas | Accepted | 2026-10-22 |
| [0039](0039-ai-agent-access.md) | AI agents are first-class users: no window-only features; discover, check, run and render headless | Accepted | 2026-10-22 |
| [0040](0040-feedthrough-and-algebraic-loops.md) | Direct feedthrough per output and input; loops detected and solved by Newton (or as `run.loops` says); typed `input` lines | Accepted | 2026-10-22 |
| [0041](0041-headless-interface.md) | Headless interface: shared session crate, `describe`/`check`/`run --format json`/`render`, views rasterised on the CPU, Python package in its own workspace | Accepted | 2026-10-22 |
| [0042](0042-node-canvas.md) | Node canvas as a Diagram tab; per-block `at`; edits rebuild and restart (drafts until they load); "Start from here" saves a reached state as the start | Accepted | 2026-10-22 |
| [0043](0043-subsystems.md) | Subsystems defined in the file and flattened on load; declared parameters with formulas (resolves Q30); open and group on the canvas | Superseded by 0068 (subsystems); formulas stand, amended by 0056 | 2026-10-23 |
| [0044](0044-unsaved-changes-and-older-files.md) | Ask before discarding unsaved changes; older files convert on reading, are reported and tested; a new format version only when adding is impossible | Accepted | 2026-10-23 |
| [0045](0045-units-in-typed-equations.md) | Units in brackets in typed equations, every line checked; connections need the same unit; `units.convert` is the only conversion | Accepted, amended by 0049 | 2026-10-23 |
| [0046](0046-units-of-declared-parameters.md) | Declared parameters' units are checked; formulas balance and give their target's unit, computed in SI | Accepted | 2026-10-23 |
| [0047](0047-unit-vocabulary.md) | SI prefixes, common non-SI and exact US/imperial units; left-to-right grammar with groups; `a/b*c` and °C/°F refused | Accepted | 2026-10-23 |
| [0048](0048-units-of-external-data.md) | Outside data: units declared where it enters; `units.convert` for fixed factors; typed equations to scale by a reference quantity | Accepted | 2026-10-23 |
| [0049](0049-state-declarations-and-rate-units.md) | `state x [m] = 0` declares a state; a unit at the end of a line is its left side's (`dv/dt = F/m [m/s^2]`) | Accepted | 2026-10-23 |
| [0050](0050-data-layer-and-canvas-undo.md) | Filters and views on the canvas (model level), applied live; a filter on a block input offers "Promote and connect"; undo for canvas edits | Accepted, amended by 0051 | 2026-10-23 |
| [0051](0051-stateless-blocks-join-fused-groups.md) | Formula and conversion blocks join the fused group they connect, taking its method; never merging two methods | Accepted | 2026-10-23 |
| [0052](0052-canvas-for-every-node-place.md) | Every node's place is `canvas` (blocks and ports too); `at` still read and converted | Accepted | 2026-10-23 |
| [0053](0053-docked-panes-inspector-and-node-values.md) | Inspector, diagram and views as dockable tabs, poppable into windows; arrangement saved as `controls.layout`; an inspector and editable values on nodes next | Accepted; values on nodes superseded by 0115 | 2026-10-23 |
| [0054](0054-controls-pane-pins-and-node-toggles.md) | Pins decide a Controls pane (sliders only for pinned values); every selected block in the inspector; drafts editable; values opened per node; units with a slash | Accepted; amended by 0055 | 2026-10-23 |
| [0055](0055-open-nodes-subsystem-values-deferred-windows.md) | Open nodes saved as `controls.open`; older sliders gain pins on reading; values inside subsystems as every use's default; popped-out tabs as deferred viewports | Accepted; `controls.open` superseded by 0115 | 2026-10-24 |
| [0056](0056-formulas-and-parameters-in-the-app.md) | `= expression` in any value field makes a formula; "+ parameter" declares the model's parameters; failing edits are refused | Accepted | 2026-10-24 |
| [0057](0057-phase-2-plan.md) | Phase 2: interactive cart-pole gate; inputs, typed arrays and speed, rigid bodies and a scene view, one plugin interface; the rest after the gate | Accepted | 2026-10-26 |
| [0058](0058-inputs-live-scheduled-replayed.md) | Inputs: input blocks wired like any block; every change recorded as a track applied at step boundaries; replay after rewind; `run.inputs` schedules; headless tracks | Accepted; amended by 0059 | 2026-10-26 |
| [0059](0059-run-files.md) | Run files beside the model: recorded tracks and scenarios with the model hash, seed and settings; the model keeps an optional default schedule | Accepted | 2026-10-26 |
| [0060](0060-arrays-in-typed-equations.md) | Arrays in typed equations: 1D and 2D grids, whole-array equations with stencils and declared edges, an instruction-list evaluator, `backward_euler` and `trbdf2` with a sparse Jacobian | Accepted | 2026-10-27 |
| [0061](0061-verified-is-earned-per-case.md) | Verified is earned per case by a convergence check; no method declares it, exact ones included (conversions, inputs relabelled Quantitative) | Accepted | 2026-10-28 |
| [0067](0067-experiments-and-time-from-data.md) | Experiments over whole models: the opened file's `sample` runs the whole model per point (any model, by path, designs incl. `file`), final values by default, `reduce` and series opt-in, common seeds; models without states also run on their own data's sample times; nothing in time is one evaluation | Accepted; amended by 0070 | 2026-11-02 |
| [0068](0068-one-kind-of-nested-model.md) | One kind of nested model: subsystems become models defined in the file (`models`, used by `model`), ports as input blocks and declared outputs, default clock by `run.dt`, local copies as definitions, one editor; older `subsystems` converted (resolves Q49) | Accepted | 2026-11-02 |
| [0069](0069-repetition-in-blocks.md) | Repetition and recursion of structure belong in blocks: no self-use; arrays extended (array parameters, neighbours by index, network grids); Duplicate for a few copies; `count` on uses waits (resolves Q50) | Accepted | 2026-11-02 |
| [0070](0070-studies-are-blocks.md) | A study is a block (a model and a `sample` as its definition, inputs from the model's input blocks, arrays by run as outputs); a use always runs its model plain; arrays, agents and studies are models over sets of members (rows with ids, edges as tables, structure changed between steps by labelled transfers); a concept list kept in the overview | Accepted | 2026-11-03 |
| [0071](0071-sweeps-are-studies.md) | Sweeps and experiments are studies: the `sample` section, the default sweep and the app's sweep removed; study outputs shaped by their design (2D grids for two-parameter grids); studies run within their step in the app, with progress, given up for newer changes | Accepted | 2026-11-04 |
| [0072](0072-models-with-nothing-in-time.md) | Models with nothing in time (no states, tables, data, clocks or schedule) are evaluated in the app, not run: once and on every change, no clock or rewind | Accepted | 2026-11-05 |
| [0073](0073-ports-and-offered-outputs.md) | Offered outputs edited in the Inspector's Model section (block menus offer only inside a used model); a used model's port list holds only signals no declared output shows | Accepted | 2026-11-05 |
| [0074](0074-model-interfaces.md) | A model's interface: parameters (defaults in the model, values per use or study), inputs (signals, no defaults) and outputs, each exposed by a toggle where it is; studies take parameters; exposed things drawn apart | Accepted | 2026-11-05 |
| [0075](0075-parameters-are-inputs-with-defaults.md) | Parameters are inputs with defaults: every block's parameters may be wired (read when their owner reads them: each evaluation, at start, when a study runs); which outputs a driven parameter reaches is worked out for typed equations, declared by code blocks with a safe default, and checked by a test; activation left to its own ADR | Accepted; partly superseded by 0115 | 2026-11-05 |
| [0076](0076-headless-runs-keep-what-is-asked.md) | Headless runs keep what is asked for: outputs by name (`block.port`, `block`, a model or a path in it) and every n-th step and the last; the same bits; default unchanged | Accepted | 2026-11-06 |
| [0077](0077-sums-in-fixed-chunks.md) | Sums in fixed chunks: up to 4096 cells in order; past it chunks of 4096 in four lanes, added in order; several cores from 2^20 cells; the same bits on any machine; reductions run before a phase when they can | Accepted | 2026-11-06 |
| [0078](0078-adaptive-studies.md) | Adaptive studies: strategies are models (a map on a clock) that choose a study's points through its inputs; runs remembered by id; `solve`; refinement on ADR 0079's tables; strategies shipped as example models with helpers | Accepted | 2026-11-06 |
| [0079](0079-tables-of-members.md) | Tables of members: rows with stable ids in typed equations, edge tables, rules (`add`, `remove`, `split`, `merge`) between steps, transfers, ports with ids and a structure version; one structure for adaptive studies, AMR, unstructured meshes and agents, built in five stages | Accepted | 2026-11-06 |
| [0080](0080-named-axes.md) | Named axes: arrays of different sizes in one block; quantities over the axes they name or use, broadcasting by name, reductions along an axis, `on` to relabel, `solve(A, b)`; study results that are vectors per run (`at_samples`, `at_times`) | Accepted | 2026-11-07 |
| [0081](0081-shapes-are-lists-of-axes.md) | Shapes are lists of named axes: a port's shape is its axes (fixed lengths or a table's rows, with coordinates), today's shapes special cases; wires by lengths in order; recording, output and Python over any rank; views bind to axes by role, with pick, reduce and facet for the rest | Accepted | 2026-11-07 |
| [0082](0082-exactness-is-labelled.md) | Exactness is a labelled level per method (exact, exact here, approximate), a model taking its least exact block's, exact by default; what replay, rewind and remembered runs keep at each; speed within exactness first (fusion, cheaper formulas); model files need no outside compiler, outside code enters as blocks; replaces ADR 0062's fast mode | Accepted | 2026-11-08 |
| [0083](0083-rounds-are-not-seconds.md) | Rounds are not seconds: a model of maps that never read time, with a last round and nothing at a time, iterates in the app as fast as it can, stopping when a round changes nothing; a change starts it again from round 0; `Block::reads_time` | Accepted | 2026-11-07 |
| [0084](0084-where-typed-equations-stop.md) | Where typed equations stop (resolves Q54): blocks wrap anything; typed equations a causal language of exact, verified primitives; algorithms as models; acausal physics from Modelica through FMI; no outside compiler for model files; the WebAssembly spike compares compiled routes for our own program | Accepted | 2026-11-08 |
| [0085](0085-meshes-are-tables-of-cells.md) | Meshes are tables of cells (corner lists of any listed shape: triangles, quads, tetrahedra, hexahedra, prisms, d-simplices and d-boxes) over a table of points, with derived sides; refinement by newest-vertex bisection for simplices in any dimension and 2^d split for boxes; meshes from Gmsh and VTK; replaces ADR 0079's quadrilateral stage 3 | Accepted | 2026-11-09 |
| [0086](0086-views-by-axis-roles-and-mesh-views.md) | Views bind fields by axis roles (picked, reduced or faceted leftover axes; tensors and table rows drawn); meshes reach views through their ports and are drawn by wgpu in the window, by egui triangles headless | Accepted | 2026-11-12 |
| [0088](0088-activation.md) | Activation: a used model or study acts on an `activate` input (on its rise, fall or change, or while high, holding its outputs); a used model starts again on a `restart` input; events within a step later as a capability of the signal's source | Accepted | 2026-11-13 |
| [0089](0089-native-code-for-typed-equations.md) | Native code for typed equations: Rust generated from each phase, compiled with the user's toolchain when there is one, cached, checked bit for bit against the interpreter, a setting of the machine; switches on in the app when a toolchain is found | Accepted | 2026-11-13 |
| [0090](0090-one-engine-for-nested-models.md) | One engine for models that use models: the merged simulator; headless runs move to it, the parts runner is compared over every example, then deleted | Accepted | 2026-11-14 |
| [0091](0091-equations-first-hosting-for-existing-codes.md) | Typed equations are the primary way to build models; hosting (plugins, FMI, wrapped solvers) is for codes that exist | Accepted | 2026-11-14 |
| [0092](0092-what-a-model-file-may-read.md) | A model reads inside its project folder (a marker file, else its own folder) and folders the user grants outside the file | Accepted | 2026-11-14 |
| [0093](0093-scenes-from-primitive-layers.md) | Views from primitive parts: `plot.scene`, layers of primitives whose attributes are bound to constants, signals or a table's rows; named frames (poses from signals, chained) for relative coordinates and viewing from a moving frame; grabbing sends the pointer and the picked row as recorded input; 2D and four primitives before the Phase 2 gate | Accepted | 2026-11-14 |
| [0094](0094-the-full-audience.md) | The audience is hobbyists, researchers and engineers together; none comes first | Accepted | 2026-11-14 |
| [0095](0095-one-block-with-states-fuses-with-its-formulas.md) | One block with states is fused with the stateless blocks it is wired to (amends 0051); loops of equation blocks stepped apart are noted | Accepted | 2026-11-14 |
| [0096](0096-the-native-cache.md) | The native cache: trusted as the user's own and not loaded when others can write to it, libraries named by processor too, the 200 used most recently kept; every call of compiled code checked against its shape | Accepted | 2026-11-14 |
| [0097](0097-implicit-steps-relative-tolerances-and-fallback.md) | Implicit steps: tolerances and perturbations relative to the state, fresh Jacobians when a stage fails, a failed step leaves the state, structure probed beside the state; Dormand–Prince on rates that are not numbers | Accepted | 2026-11-14 |
| [0098](0098-the-kernel-holds-the-contract.md) | The kernel holds the contract: study designs, probe schedules and the hold block move to `simsandbox-file`; a block's fixed properties are `BlockSpec` data (`reads_time`, `instants`), what changes while it runs a capability (`GeneratedCode`); a `BlockSpec` builder | Accepted | 2026-11-17 |
| [0099](0099-cli-exit-codes-and-json-errors.md) | CLI: help to standard output; exit status 1 model or run failed, 2 usage, 3 input/output; `--errors json` writes every failure, warning and note as one JSON object per line; `check` lists every block's and wire's errors | Accepted | 2026-11-18 |
| [0100](0100-python-wheels-typing-and-dependency-checks.md) | Python wheels built and tested in CI (not yet on PyPI); `py.typed` and stubs held to `lib.rs` by tests; `connect` and `add_block` checked at the call; CI cache, minimum Rust, Python 3.10, `cargo deny` with every advisory failing unless ignored with a reason | Accepted | 2026-11-18 |
| [0101](0101-scene-primitives-are-parametric-meshes.md) | Scene primitives are parametric meshes (a generator, bounds and an exact containment test per primitive); one cached list of triangles and lines below every layer, painted by egui before the gate; grabbing tests primitives, not triangles; shape meshes come from models as tables of cells | Accepted | 2026-11-18 |
| [0102](0102-scene-bindings-may-name-parameters.md) | A scene binding may name a model parameter (`bob.L`); a signal of the same name wins; the session records the parameters views bind in the history every step, so a rewound or replayed run draws them as they were | Accepted | 2026-11-19 |
| [0103](0103-rigid-body-engine.md) | Rigid bodies: a native articulated-body solver (Featherstone's ABA, state `[q, q̇]` in the kernel, SimSandbox's integrators, fused with typed controllers) as the default for jointed mechanisms without contact; Rapier for contacts, its state an opaque snapshot; one engine per model for anything that touches; no typed-equations Featherstone function (the block covers it) | Accepted | 2026-11-20 |
| [0087](0087-implicit-lu-on-the-matrix-pattern.md) | Implicit methods factorise with our own LU on the pattern of A + Aᵀ, pivots on the diagonal, nested dissection or minimum degree, falling back to faer's LU with partial pivoting when a pivot is too small | Accepted | 2026-11-13 |
| [0104](0104-implicit-structure-independent-of-the-state.md) | Implicit methods on systems that do not give their Jacobian's structure: dense up to 128 states, else probed at the state and two offset states, so a run restored into a fresh workspace replays bit for bit | Accepted | 2026-11-19 |
| [0105](0105-mechanism-file-form.md) | The mechanism block's file form: `mech.planar` with a `bodies` field (one row per body and its joint: parent, kind, geometry, mass); every number a parameter named `<row>_<column>`; scalar ports per joint by kind, poses over rows, inputs only for listed joints and bodies | Accepted; shapes added by 0116 | 2026-11-20 |
| [0106](0106-mechanism-forces-are-parameters.md) | A mechanism's joint forces and body loads are parameters (default 0, driven by wires), not inputs; `actuated` and `loaded` removed (supersedes ADR 0105 point 4) | Superseded by 0115 | 2026-11-20 |
| [0107](0107-model-cards-and-agent-notes.md) | Model cards generated from the file; notes (purpose, assumptions, reasons) required only of agents, by `check --agent`; what an agent made is marked in the file | Accepted | 2026-11-20 |
| [0108](0108-interface-synchronized-projections.md) | The interface: one model in synchronized projections (Overview, Stage, Structure, Definitions, Inspector); the Overview opens first; free positions with a suggested layout; views made on the Stage; legibility first | Accepted | 2026-11-20 |
| [0109](0109-parameter-roles-key-parameters-port-groups.md) | Block metadata: a role per parameter (property, geometry, start, drive, tuning, numerics); key parameters are a model's pinned controls; wires between two blocks drawn as one bundle, port groups name it; typed equations' descriptions (`# …`) and roles (`as tuning`) | Accepted; `drive` role superseded by 0115 | 2026-11-21 |
| [0110](0110-encapsulated-models.md) | Encapsulated models: what changes or feeds on a model goes through its interface (inner values set by path become declared parameters; wires and links from inner outputs become offered outputs); observing inside stays open and is marked; the card, Overview and Inspector show one level | Accepted | 2026-11-25 |
| [0111](0111-a-declarative-modelling-language.md) | SimSandbox is a declarative modelling language with three front ends (app, file and CLI, Python), not a library: models are data, procedures live in blocks, features borrowed from programming languages become constructs of the file; one language reference | Accepted | 2026-11-25 |
| [0112](0112-experiments-may-reach-inside.md) | Experiments (a study's points, the run's schedule, pinned controls) may set values inside a used model by path, marked as reaching inside, one step from exposing; uses stay strict | Accepted | 2026-11-26 |
| [0113](0113-views-bind-to-interfaces.md) | Views bind to interfaces: a view may declare inputs, parameters and offered frames (a template); templates nest in frames, are encapsulated, swap and replicate over rows; a model's templates are offered to its users, bound by name through its outputs; view files applied to a model or a run; no model has to supply a view | Accepted | 2026-11-26 |
| [0114](0114-block-types-bring-default-pictures.md) | Block types bring default pictures: an optional `Pictures` capability offers templates built from the configured block, named `block/name`, bound by name to its ports and parameters; a model with no views opens with its blocks' pictures; the mechanism's `bodies` first | Accepted | 2026-11-27 |
| [0115](0115-parameters-are-set-inputs-are-wired.md) | Parameters are set, inputs are wired and may have defaults (built-in types offer them for what is expected to be driven; "Make it an input" for the rest); a node shows the ports the model chooses and no values; one node does one thing; older files convert | Accepted | 2026-11-29 |
| [0116](0116-mechanism-sketcher.md) | Q68 answered no: a mechanism stays one node; its block's own editor (an `Editor` capability) is a sketcher drawing it true to size, built and edited by drawing (bodies with shapes, pins, tracks, handles, Try, Repeat); the table kept beside it | Accepted | 2026-12-10 |
| [0117](0117-joint-limits-and-located-events.md) | Joint limits as hard stops: optional `limits` and `restitution` on revolute and prismatic rows; impacts as impulses through the mechanism's inertia, a joint held while pushed on its stop; the kernel locates events within a step for blocks that declare guards (`Events`); stops drawn and dragged in the sketcher | Accepted | 2026-12-10 |
| [0118](0118-definitions-is-the-block-editor.md) | A double-click opens a node's definition; Definitions is where a block is edited (its intent, its type's editor, parameters, interface), equations edited in place; the model's own definition with nothing selected; pins on every value and a search field; Controls and Definitions tabs of the left dock; the Inspector retired once empty; the mechanism's compact display left to Q70 | Accepted | 2026-12-11 |
| [0066](0066-models-nest-as-blocks.md) | Models nest: a model's blocks may be uses of model files, on their own clocks (default) or their parent's; links through probes at any depth; 128-bit exact ticks; rewind per clock with recorded link values | Accepted | 2026-11-02 |
| [0065](0065-several-models-with-own-clocks.md) | Several models with their own clocks: compositions reference model files as named uses; links only through probes into input blocks; clocks ordered in exact ticks; editing a used model asks: edit the original, copy locally or save as new | Superseded by 0066 | 2026-11-02 |
| [0064](0064-recorder-node.md) | Rewind is opt-in: a recorder node holds the replay state's settings; without one no snapshots are taken and the rewind bar is hidden | Accepted | 2026-10-29 |
| [0063](0063-probes-on-wires.md) | Probes on wires: probe outputs feed views, filters and models; the implicit history records only what is wired; views read several sources, paired at common times; probes link models | Accepted | 2026-10-29 |
| [0062](0062-probes-recording-and-replay.md) | Probes: canvas nodes that record and save chosen values at chosen times (thinning by default); snapshots on their own budget, with outputs; exact runs on several cores (its fast mode replaced by ADR 0082); built after Phase 2 item 2 | Accepted | 2026-10-29 |

## When to write one

Write an ADR when a choice is hard to reverse, affects more than one crate or document, or settles an item in [open questions](../open-questions.md). Small, local choices belong in code comments or the pull request.

## How

1. Copy [`0000-template.md`](0000-template.md) to the next number: `NNNN-short-title.md`.
2. Fill it in; keep it to one page. Status starts as `Proposed` if the owner has not agreed yet, otherwise `Accepted`.
3. Add a row to the index above (the docs check fails otherwise) and to the map in [`docs/README.md`](../README.md).
4. Update the documents the decision affects, and remove the item from open questions if it resolves one.

## Rules

- Accepted ADRs are not rewritten. To change a decision, write a new ADR and set the old one's status to `Superseded by NNNN`.
- Statuses: `Proposed`, `Accepted`, `Superseded by NNNN`, `Rejected`.
