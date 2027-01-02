# Open questions

_Last updated: 2026-12-29_

Decisions not yet made. When one is resolved, write an ADR, link it in the **Resolved** table and remove the row from **Open**.

## Open

| ID | Question | Options | Needed by | Notes |
| --- | --- | --- | --- | --- |
| Q69 | How one mechanism is mounted on another defined elsewhere (a pendulum model hung on a cart model) | (a) Not at all: one mechanism block per tree, built in one sketcher; (b) named mount frames a mechanism offers, one join between two mechanism nodes assembling them into one solver; (c) a used mechanism's bodies drawn into the sketcher of the one using it | When a model needs to compose mechanisms ([ADR 0116](decisions/0116-mechanism-sketcher.md) point 9) | ADR 0103 point 1 needs one solver per tree, so mounting must assemble, not exchange forces |
| Q63 | How a fused group of more than 128 states gets its Jacobian's structure exactly for implicit methods ([ADR 0104](decisions/0104-implicit-structure-independent-of-the-state.md)) | (a) Probed at three states (as built 2026-11-19), which can miss an entry and then not replay exactly from a fresh workspace; (b) the kernel's `GroupSolver` receives each member's declared structure plus the wires inside the group; (c) dense, whatever it costs | When a large fused group runs implicitly and is restored | Typed equations alone give theirs exactly; it is lost when they are fused |
| Q62 | Whether the hard-coded systems (`eq.lorenz`, `eq.coupled_oscillator`, `eq.pendulum` in `systems.rs`; `eq.heat_rod`, `eq.grass`, `eq.orbits` in `fields.rs`, about 850 lines) become typed definitions | (a) Keep them (as now); (b) add parameter ranges and descriptions (`param NAME [unit] = v in [min, max] "text"`) and named state outputs to the typed language, then register the oscillator, pendulum and grass under their old names as fixed typed definitions (their results are bit-identical; `check` gains a `code` entry and `describe` changes); (c) also convert Lorenz (needs one vector output from three states) and the heat rod (a different grid: L/51 with held ends against cell-centred L/50, so results change) through `upgrade` (ADR 0044) | Overdue: it was due before the plugin interface's "hello block", built 2026-12-30 without it | Review 2026-11-14, priority 4; investigated 2026-11-18 (session note 2026-11-15): coupled oscillator and pendulum typed equivalents match bit for bit over 20 s; orbits outputs a point set typed equations do not make. Owner's call; the Phase 2 gate comes first. |
| Q52 | How a study keeps each run's series, now that experiments are studies (ADR 0071) and `keep: "series"` is refused | (a) A 2D output per signal, runs × samples, on a common time grid; (b) a probe inside the studied model writing a file per run; (c) not at all: reduce, or run the model alone at that point | When someone needs whole runs of a study | Experiments kept them headless (`Results.series`) until 2026-11-04; nothing used them besides tests |
| Q43 | Re-reading a data file that changes while its model is open (`input.file`, ADR 0063) | (a) Read when the model is built only (as built 2026-10-30): reopen or edit to re-read; (b) re-read on Restart; (c) watch the file and offer to reload | When the owner reads files that change, e.g. another model's streamed probe | Step 5 (several models in one session) links models by probes directly, which may make this rare |
| Q42 | Whether probe CSV files write units in their header (`car.v [m/s]`) | (a) No (as now): reading one back needs `unit.COLUMN` settings; (b) yes: `input.file` reads them with no settings, but pandas column names carry the unit; (c) a sidecar file with units and field shapes | Before probe files are read back often | `input.file` already reads `name [unit]` headers (ADR 0048: units from the source when it has any). The session would need each recorded signal's unit |
| Q29 | When to add an MCP server and AI control of the running app | (a) With the headless interface; (b) after the node canvas, so an agent can build models in front of the user; (c) with the in-app AI assistant (Phase 3) | After Phase 1 item 5 | Raised 2026-10-22 with [ADR 0039](decisions/0039-ai-agent-access.md) |
| Q26 | Typed agent rules | (a) Per-agent update expressions with conditions for birth and death, using the equation parser; (b) a small rule language with neighbourhood queries; (c) agent types in Rust only, with Python blocks later | After the Phase 2 gate ([ADR 0060](decisions/0060-arrays-in-typed-equations.md)) | Raised 2026-10-19 with [ADR 0034](decisions/0034-agent-domain.md): the grazing sheep are a built-in type (`agents.grazers`) first, so the rule language is designed from real models. 2026-11-03 ([ADR 0070](decisions/0070-studies-are-blocks.md)): an agent type will be a model definition whose states and parameters are a table's columns, run as rows; the open part is the rule syntax. 2027-01-02: proposed in [ADR 0128](decisions/0128-agents-in-typed-equations.md) |

## Resolved

| ID | Question | Resolution |
| --- | --- | --- |
| Q37 | How users define their own views without rebuilding SimSandbox | [ADR 0122](decisions/0122-plugins-packages-webassembly-processes.md) (owner, 2026-12-29): WebAssembly plugins that return a list of shapes SimSandbox draws |
| Q28 | How users define their own blocks without rebuilding SimSandbox | [ADR 0122](decisions/0122-plugins-packages-webassembly-processes.md) (owner, 2026-12-29): plugin packages; WebAssembly for code in shared models, a separate process for existing codes, no Python in the app ([comparison](research/2026-12-29-plugin-interface.md)) |
| Q27 | How the app finds Python | It does not: [ADR 0122](decisions/0122-plugins-packages-webassembly-processes.md) keeps Python out of the app; a Python plugin is a process of the user's own Python |
| Q70 | How the mechanism editor shows what its sketch does not, compactly, with bodies and joints apart | [ADR 0119](decisions/0119-mechanism-editor-shows-the-selection.md) (owner, 2026-12-11): the selection only, a joint or a body selected apart; the file keeps one row per body and its joint; loop-closing joints will be rows of their own |
| Q68 | Whether bodies and joints become nodes of the diagram, joined by physical connections | [ADR 0116](decisions/0116-mechanism-sketcher.md) (owner, 2026-12-10): no; a mechanism stays one node and is built in a sketcher, its block's own editor. A draft with parts on the diagram was judged cluttered |
| Q67 | How the diagram becomes the main place a person builds a model | [ADR 0115](decisions/0115-parameters-are-set-inputs-are-wired.md) (owner, 2026-11-29): parameters set, inputs wired with defaults, nodes show the ports the model chooses; physical connections are Q68 |
| Q66 | Whether a study's points and a run's schedule may set values inside a used model by path | [ADR 0112](decisions/0112-experiments-may-reach-inside.md): yes, with pinned controls; marked as reaching inside, one step from exposing (owner, 2026-11-26) |
| Q65 | Whether encapsulated nesting organizes the interface | [ADR 0110](decisions/0110-encapsulated-models.md): structure first; what changes or feeds on a model goes through its interface, observing stays open, surfaces show one level (owner, 2026-11-25) |
| Q64 | The interface's direction and order | [ADR 0108](decisions/0108-interface-synchronized-projections.md): synchronized projections; the Overview opens first; free positions; legibility first (owner, 2026-11-20) |
| Q61 | Whether hobbyists are still the first audience | [ADR 0094](decisions/0094-the-full-audience.md) (owner, 2026-11-14): the full audience, hobbyists, researchers and engineers, none first; supersedes ADR 0009 |
| Q60 | Whether views built from primitive parts come before the Phase 2 gate | Owner, 2026-11-14: the primitives are designed first and only what the cart-pole needs is built before the gate; the design is [ADR 0093](decisions/0093-scenes-from-primitive-layers.md), accepted, that part built 2026-11-19 |
| Q59 | Whether a model file may read paths outside its own folder | [ADR 0092](decisions/0092-what-a-model-file-may-read.md) (owner, 2026-11-14): inside its project folder, and folders the user grants outside the file; built 2026-12-29 |
| Q56 | Whether SimSandbox is an equation sandbox that later hosts other solvers, or a host first | [ADR 0091](decisions/0091-equations-first-hosting-for-existing-codes.md) (owner, 2026-11-14): typed equations are the primary way to build models; hosting is for codes that exist |
| Q58 | Which engine runs models that use models | The merged simulator ([ADR 0090](decisions/0090-one-engine-for-nested-models.md), 2026-11-14, the owner leaving the choice to the agent), built 2026-11-14 |
| Q57 | Whether the Phase 2 gate starts before any further typed-equation feature | Yes (owner, 2026-11-14), as [ADR 0057](decisions/0057-phase-2-plan.md) orders; whether views from primitives come first is Q60 |
| Q55 | Whether typed equations run compiled phases (Cranelift in the process) now | Yes (owner, 2026-11-13): `simsandbox-compiled`, vector code, the interpreter as reference and fallback ([ADR 0084](decisions/0084-where-typed-equations-stop.md) As built); native code too, switching on when a toolchain is found ([ADR 0089](decisions/0089-native-code-for-typed-equations.md)) |
| Q54 | Where typed equations stop and wrapped libraries, FMI or other backends begin | [ADR 0084](decisions/0084-where-typed-equations-stop.md) (owner, 2026-11-08): blocks wrap anything; typed equations a causal language of exact, verified primitives; acausal physics from Modelica through FMI; speed from compiling our own program, the route measured 2026-11-13 (Cranelift; whether now: Q55) |
| Q53 | How a model or study runs or restarts when an event fires (activation) | [ADR 0088](decisions/0088-activation.md) (2026-11-13): an `activate` input on used models and studies with modes `rise` (default), `fall`, `change` and `while` (held outputs keep their last values); a `restart` input on used models; events within a step later, as a capability of the signal's source |
| Q51 | Whether `controls.plots` leaves the format | Removed (owner, 2026-11-04): no file relies on it, so nothing converts it; a stray `plots` is ignored like any unknown `controls` key |
| Q50 | Where repetition and recursion of structure belong | [ADR 0069](decisions/0069-repetition-in-blocks.md) (owner, 2026-11-02): in blocks (arrays extended); no self-use; Duplicate; `count` waits |
| Q49 | Whether nested models supersede subsystems | [ADR 0068](decisions/0068-one-kind-of-nested-model.md) (owner, 2026-11-02): one kind; subsystems become models defined in the file |
| Q48 | Making a new copy of a model used deep inside another used model | [ADR 0066](decisions/0066-models-nest-as-blocks.md) step 4c (owner, 2026-11-02): the using file replaces the deep use's file by path (`files`); editing the file in between, or copying every file on the way down, offered too |
| Q47 | Showing used models and subsystems in place, as outlined groups | [ADR 0066](decisions/0066-models-nest-as-blocks.md) step 4d (owner, 2026-11-02): "Expand in place" per node, one level at a time, after 4c |
| Q46 | Ports of used models crowd their nodes | [ADR 0066](decisions/0066-models-nest-as-blocks.md) step 4b (owner, 2026-11-02): declared `outputs` in model files; a node shows inputs, declared outputs and what is wired; the rest from a searchable list by path; parameters as a tree in the Inspector; nested inputs hidden unless wired |
| Q45 | Define compositions like models, so models nest | [ADR 0066](decisions/0066-models-nest-as-blocks.md) (owner, 2026-11-02): one recursive kind of model; uses of model files in `blocks`, on their own clocks by default or shared; links at any depth |
| Q44 | Suggestions in ADR 0065 beside the owner's choices | [ADR 0065](decisions/0065-several-models-with-own-clocks.md): all accepted by the owner (2026-11-02): links through input blocks, parameter values and clocks per use without asking, "Save as a new model file…", local copies keep their own clock, rewinding one use alone later |
| Q41 | Whether rewind's state recording becomes a node | Yes: rewind is off without a recorder node, which holds the snapshots' settings; the rewind bar is hidden until one is added; subsystem replay later ([ADR 0064](decisions/0064-recorder-node.md)) |
| Q40 | How views choose what they draw from, and what the implicit probe records | Probes have outputs wired into views, filters and models; views mix sources, paired at common times; the implicit history records only what is wired ([ADR 0063](decisions/0063-probes-on-wires.md)) |
| Q39 | How simulations use several cores without losing exact replay | Runs are exact on several cores, with fixed-order sums ([ADR 0062](decisions/0062-probes-recording-and-replay.md), [ADR 0077](decisions/0077-sums-in-fixed-chunks.md)); code that is not exact comes as blocks labelled so, not as a per-run fast mode ([ADR 0082](decisions/0082-exactness-is-labelled.md), 2026-11-08) |
| Q38 | How often large grids are recorded | Probes: canvas nodes recording chosen values at chosen times within a budget, thinning by default; snapshots on their own budget ([ADR 0062](decisions/0062-probes-recording-and-replay.md)) |
| Q35 | Whether and how to speed up typed equations | A compact instruction list over whole arrays; machine code only if measurements call for it ([ADR 0060](decisions/0060-arrays-in-typed-equations.md)) |
| Q17 | Implicit and IMEX methods for stiff systems | One-step L-stable methods, `backward_euler` and `trbdf2`, Newton with a sparse finite-difference Jacobian ([ADR 0060](decisions/0060-arrays-in-typed-equations.md)) |
| Q36 | How views and devices send input to a running model | Input blocks, an input track recorded at step boundaries, replay after rewind, an optional default schedule in `run.inputs` ([ADR 0058](decisions/0058-inputs-live-scheduled-replayed.md)); runs saved as run files ([ADR 0059](decisions/0059-run-files.md)) |
| Q34 | How the app declares model parameters and writes formulas | `= expression` in any value field, "+ parameter" in the Model group ([ADR 0056](decisions/0056-formulas-and-parameters-in-the-app.md)) |
| Q33 | Whether popped-out tabs need deferred viewports | Yes: popped-out tabs draw on their own ([ADR 0055](decisions/0055-open-nodes-subsystem-values-deferred-windows.md)) |
| Q32 | Whether which nodes are open on the diagram is saved | Saved as `controls.open` ([ADR 0055](decisions/0055-open-nodes-subsystem-values-deferred-windows.md)) |
| — | Rust core or Julia-first core | [ADR 0001](decisions/0001-rust-core.md) |
| — | Shape of the Block contract | [ADR 0002](decisions/0002-layered-block-contract.md) |
| — | Desktop-only or browser | [ADR 0003](decisions/0003-desktop-first.md) |
| — | "One model, three modes" or per-method classification | [ADR 0004](decisions/0004-method-classification.md) |
| — | Where project knowledge lives | [ADR 0005](decisions/0005-repository-as-source-of-truth.md) |
| — | License | [ADR 0006](decisions/0006-apache-2-license.md) |
| Q5 | Algebraic loops in fused groups | [ADR 0040](decisions/0040-feedthrough-and-algebraic-loops.md) |
| Q1 | Model file format | [ADR 0007](decisions/0007-json-model-files.md) |
| Q3 | Desktop UI approach | [ADR 0008](decisions/0008-native-egui-ui.md) |
| Q2 | First audience for the prototype | [ADR 0009](decisions/0009-hobbyists-first.md) |
| Q6 | Pacing of the live simulation loop | [ADR 0010](decisions/0010-live-loop-pacing.md) |
| Q7 | Where run settings live | [ADR 0013](decisions/0013-run-section.md) |
| Q8 | Save the default view in `controls` | [ADR 0014](decisions/0014-view-in-controls.md) |
| Q9 | Visualization architecture for many outputs and model-specific pictures | [ADR 0015](decisions/0015-pluggable-views.md) |
| Q10 | Which draw-style options to expose | [ADR 0015](decisions/0015-pluggable-views.md) |
| Q11 | Which views a model offers | [ADR 0016](decisions/0016-model-curated-views.md) |
| Q4 | Symbolic equation parsing | [ADR 0017](decisions/0017-typed-equations.md) |
| Q12 | Equations without time or states | [ADR 0019](decisions/0019-equations-without-time.md) |
| Q13 | Merge time-series and phase-portrait views | [ADR 0018](decisions/0018-one-xy-plot.md) |
| Q14 | Methods for operations inside equations | [ADR 0020](decisions/0020-methods-for-approximations.md) |
| Q15 | Sweeps over several parameters | [ADR 0022](decisions/0022-two-parameter-sweeps.md) |
| Q16 | Reducing coupling error between co-simulated Blocks | [ADR 0023](decisions/0023-automatic-fusion.md) |
| Q18 | Heat map axes and coordinates | [ADR 0024](decisions/0024-heat-map-axes-and-coordinates.md) |
| Q19 | Settings whose meaning depends on the index | [ADR 0025](decisions/0025-index-aware-view-settings.md) |
| Q20 | Profiles of 2D grids | [ADR 0026](decisions/0026-profile-slices.md), superseded by [ADR 0029](decisions/0029-profile-cuts.md), then [ADR 0031](decisions/0031-cut-filters.md) |
| Q21 | Where run versus sweep is decided | [ADR 0027](decisions/0027-explicit-experiments.md) |
| Q22 | Unstructured sweeps | [ADR 0028](decisions/0028-sweeps-as-samples.md) |
| Q23 | A simpler way to choose profile cuts | [ADR 0031](decisions/0031-cut-filters.md) |
| Q24 | Pipeline of filters versus views doing their own transforms | [ADR 0030](decisions/0030-filters-and-native-visualization.md), amended by [ADR 0032](decisions/0032-filters-as-a-graph.md) |
| Q25 | Filters and views on the node canvas | [ADR 0032](decisions/0032-filters-as-a-graph.md) |
| Q31 | How data from outside sources enters a model with units | [ADR 0048](decisions/0048-units-of-external-data.md): units declared where data enters; `units.convert` for fixed factors; typed equations to scale by a reference quantity |
| Q30 | Parameters shared by several blocks | [ADR 0043](decisions/0043-subsystems.md): declared parameters with formulas |
