# Block contract

_Last updated: 2026-12-30_

Every simulation, from a pendulum to a CFD solver to a neural network, is wrapped as a **Block**. Blocks in the same domain are fused and solved together using that domain's native approach; different domains are coupled through an FMI-style step interface run by a co-simulation master. Rationale and rejected alternatives: [ADR 0002](../decisions/0002-layered-block-contract.md). Code: `crates/simsandbox-core/src/block.rs`.

## What a Block declares (`BlockSpec`)

| Field | Meaning | Implemented |
| --- | --- | --- |
| Domain | Equations, agents or external; decides how it is fused | Yes (`Domain`) |
| Ports | Typed inputs and outputs with SI unit and shape, e.g. `velocity: Vector(3) [m/s]`; an output may declare itself the coordinate of another along a grid axis (ADR 0024) | Yes, scalar, vector, grid and point-set signal ports (`PortSpec`) |
| Parameters | Named, unit-aware, with default, suggested range, description and an `initial_condition` flag (applies on restart); become entry fields and optional sliders ([ADR 0011](../decisions/0011-parameter-entry.md)). `ParamSpec::input` (`as_input`) makes one an input with a default: a wire may feed it, and while unwired it is set as a parameter is ([ADR 0115](../decisions/0115-parameters-are-set-inputs-are-wired.md)); a wire feeds no other parameter. `ParamSpec::shown` and `PortSpec::shown` (`hidden()`) say whether the type suggests a port for the block's node, where the model's `show` does not say (ADR 0115 point 5) | Yes (`ParamSpec`, `PortSpec`) |
| State | Named variables owned by the kernel as a flat `f64` slice, so snapshots and rewind work uniformly; a Block that keeps more offers it as a `Memory` | Kernel-owned state, yes |
| Tables | Named populations of rows (columns of `f64`, a stable id per row) that grow and shrink, owned by the kernel beside the fixed state and included in snapshots ([ADR 0034](../decisions/0034-agent-domain.md)). Declared as `BlockSpec::tables` (`TableSpec`), held as `Table` (`crates/simsandbox-core/src/table.rs`), filled by `Block::init_tables` and changed through `StepIo::tables`; ids restart at 0 on restart | Yes |
| Time semantics | Continuous with events (as in FMI 3.0); fixed-step, discrete-event and stateless as special cases | Declared (`TimeSemantics`); the master steps every `dt`, or to instants listed in advance: a block's `BlockSpec::instants` (recorded data's sample times) and a use's `clock: {"times"}` ([ADR 0067](../decisions/0067-experiments-and-time-from-data.md) step 4); events found during a run are not built. A block may say it never reads the time itself (`BlockSpec::reads_time` is `Some(false)`): a model of such blocks whose states are all maps iterates in the app instead of being paced ([ADR 0083](../decisions/0083-rounds-are-not-seconds.md)) |
| Method | The method being run, with speed and accuracy labels, and for an explicit method of fixed steps the largest step times decay rate it is stable at (`stable_to`) | Yes (`MethodSpec`, `MethodLabels`) |

A spec also says where the block's results are the same bits (`exactness`: anywhere, which is the default; on the same machine; or not promised, [ADR 0082](../decisions/0082-exactness-is-labelled.md)) and whether it needs a program outside SimSandbox (`program`, [ADR 0126](../decisions/0126-plugin-processes.md)). Such a block starts its program when it first computes on a thread that runs models (`reading::is_computing`); where the model is only looked at, its values are NaN and it does not step.

A spec is written with its builder: `BlockSpec::new(name, domain)` then `.input`, `.output`, `.port`, `.param` (`ParamSpec::new`), `.state`, `.table`, `.time`; `MethodSpec::new` gives the method and its labels. The smallest complete Block, a decay run by Euler's method, is the example on `Block` in `block.rs` (about 25 lines, run by its doc test) ([ADR 0098](../decisions/0098-the-kernel-holds-the-contract.md)).

## Model definition and methods

A Block separates **what** is simulated from **how** it is computed. The model definition (equations or rules, ports, parameters, state) is written once; one or more methods compute it, each with its own settings and labels ([method classification](method-classification.md)). Light models offer several methods, so switching RK4 for an adaptive solver is a setting (`OdeBlock::set_integrator`). Heavy models may offer only one. Surrogates and reduced-order models are additional, labelled methods.

## Traits

| Trait | Required | What the Block provides | What the kernel does with it | Implemented |
| --- | --- | --- | --- | --- |
| `Block` | Yes | Spec, method, `init`, `do_step`, `compute_outputs`; `init_tables` for Blocks with tables (default: nothing); `initial_params` for Blocks whose initial-condition parameters can reproduce a given state (default: none; equation Blocks map a state `s` to a parameter `s0`, [ADR 0042](../decisions/0042-node-canvas.md)) | Steps it as a co-simulated black box; each step's `StepContext` carries the step number and the Block's random stream (`random::stream(model seed, Block name)`, draws with `random::Draws`, ADR 0034) | Yes |
| `Equations` | No | `rhs` (dx/dt, writing every element of `dx`: integrators reuse their arrays) and `outputs`, both given the inputs; outputs may depend on inputs only as their ports declare (`PortSpec::feedthrough`, ADR 0040); `failure`, optional: why an evaluation failed, since neither can say so | Fuses it with other equation Blocks into one system, ordering feedthrough and solving loops at every evaluation; asks each member for a `failure` after a step, which then fails with it | Yes |
| `Memory` | No | What the Block keeps beside its state, as bytes: `save` and `restore` ([ADR 0123](../decisions/0123-plugin-manifest-and-contract.md) point 5); `beside` says what it holds elsewhere to go back, such as the calls made of a program ([ADR 0126](../decisions/0126-plugin-processes.md) point 5). Such a Block gives no `Equations` and takes no saved `start` | Saves it with every snapshot, counts it in the recording's budget, puts it back on rewind | Yes (plugins with a `memory`) |
| `Derivatives` | No | How rates and outputs change with the time, states, inputs and parameters, along four directions at once (`rhs_along`, `outputs_along`) | Exact Jacobians in the stiff methods ([ADR 0127](../decisions/0127-implicit-equations-and-steady-states.md#as-built)); later sensitivities, parameter fitting | Built: typed equations give it |
| `Unknowns` | No | Outputs found by a search that starts from the last solution ([ADR 0127](../decisions/0127-implicit-equations-and-steady-states.md#as-built)): which they are (`ports`), where to start from (`start_from`), and the parameters a start can be set by (`start_params`) | Hands the outputs at each step's beginning back as the start of every search within it; keeps those outputs with snapshots and when a changed model goes on. The Block keeps no state for it. Only in models that run in time | Yes (typed equations) |
| `Realtime` | No | Guaranteed worst-case step time | Admits it into real-time models | Trait only |
| `GeneratedCode` | No | For a block whose code SimSandbox makes from its equations, how they run now: `interpreted`, `compiled`, `native` ([ADR 0084](../decisions/0084-where-typed-equations-stop.md), [ADR 0089](../decisions/0089-native-code-for-typed-equations.md)); it changes as native code is built | `check` lists it (`code`) | Yes (typed equations) |
| `Pictures` | No | Pictures the block offers of itself, built from its configuration: each a name, a description and a template in ADR 0113's form as JSON text, offered as `BLOCK/NAME` with its inputs bound by name to the block's ports and parameters ([ADR 0114](../decisions/0114-block-types-bring-default-pictures.md)) | Views draw them as templates; `check`, the card and `describe` list them | Not yet (the mechanism's `bodies` is next) |
| `Events` | No | Guards, functions of its state and parameters that are 0 or more where it may be; a `jump` that changes its state when guards cross ([ADR 0117](../decisions/0117-joint-limits-and-located-events.md)) | Finds the first instant in a step a guard crosses from ≥ 0 to < 0 by regula falsi (Illinois) on the time, re-advancing from the step's start; applies the jump there and steps on; at most 32 per step (`events::advance_located`, for fused groups and a block's own stepping). A step without a crossing is the same bytes as without guards | Yes (2026-12-10: the mechanism's stops) |
| Editor (a name on the type's `TypeInfo`, not a trait) | No | The editor the type's blocks open in: `mechanism` for `mech.planar`, `equations` for typed equations ([ADR 0116](../decisions/0116-mechanism-sketcher.md) point 1). On the type, so a draft that does not build still opens in it | `describe` gives it as `editor`; `explain --definition` names it; the Definitions pane opens it | Yes (2026-12-10): the mechanism's sketch as a view, with handles; drawing to come |

Capabilities are discovered through `as_equations()`, `as_memory()`, `as_derivatives()`, `as_unknowns()`, `as_realtime()`, `as_generated_code()`, `as_pictures()` and `as_events()`, which default to `None`. What a block is, fixed once it is built, is data on its `BlockSpec`; what a domain needs of some blocks while they run is a capability, not a method of `Block` ([ADR 0098](../decisions/0098-the-kernel-holds-the-contract.md)). Users define their own Blocks without rebuilding as plugins in WebAssembly ([guide](../guides/writing-plugins.md#blocks), [ADR 0123](../decisions/0123-plugin-manifest-and-contract.md)): `Equations`, formulas or Blocks that step themselves, their state in the kernel. Out-of-process Blocks (OpenFOAM, Julia, Python) will implement the same traits ([ADR 0122](../decisions/0122-plugins-packages-webassembly-processes.md)).

## Coupling

```mermaid
flowchart TB
  subgraph EQ["Equation domain · fused into one ODE system"]
    motor["Motor model"] ---|solved together| pid["PID controller"]
  end
  subgraph RB["Rigid-body domain · one physics scene"]
    arm["Robot arm (MuJoCo)"]
  end
  subgraph MLD["ML domain · stateless inference"]
    policy["Vision policy (ONNX)"]
  end
  master["Co-simulation master<br/>step sizes, events, iteration or rollback, coupling-error estimate"]
  EQ <-->|FMI-style step interface| master
  RB <--> master
  MLD <--> master
```

- **Within a domain**, Blocks are merged into one problem, so tightly coupled equations have no coupling error. Implemented for equations:
  - **Fused groups in the master** ([ADR 0023](../decisions/0023-automatic-fusion.md), `crates/simsandbox-core/src/fusion.rs`): `Model::fuse(members, solver)` marks continuous equation Blocks to be advanced together. The members stay ordinary Blocks (ids, ports, parameters, states, snapshots unchanged); each step the kernel concatenates their states, builds one right-hand side from their `Equations` with connections inside the group resolved at every evaluation (inputs from outside are held over the step), and hands it to the group's `GroupSolver`, which the domain registers (`Registry::register_group_solver`; for equations, `GroupIntegrator`). Model files fuse automatically: connected continuous equation blocks with identical method settings form a group; `"fusion": "off"` turns this off and `"groups"` fuses chosen blocks with a chosen method.
- **Across domains**, each Block or fused group presents the step interface (set inputs, `do_step(dt)`, get outputs, save and restore state). Implemented: fixed step, Jacobi exchange. A parameter changed between steps (`Simulator::set_param`, the way input blocks are driven, [ADR 0058](../decisions/0058-inputs-live-scheduled-replayed.md)) marks its Block; the next step first recomputes that Block's outputs and exchanges them, so the change acts in that step rather than one step later. Planned: adaptive steps, events, iteration, rollback, coupling-error estimates.
- **Wires held over each step are marked** on the diagram and counted beside the labels ([ADR 0121](../decisions/0121-labels-where-results-are-read.md), `Model::held_wires`): between parts stepped apart, where the value changes within the step. Their coupling error is not estimated yet.
- **FMI 3.0 at the edges**: fused groups exportable as FMUs; FMUs importable as external Blocks (planned, Phase 2).

Measured effect (test `cosimulation_adds_coupling_error`): two coupled oscillators over 10 s stay within about 2×10⁻⁹ of the exact solution when fused with RK4, and drift by about 1×10⁻² when co-simulated with a 0.01 s communication step.

## Connections

| Kind | Rule | Implemented |
| --- | --- | --- |
| Signal (causal) | Output drives input; any domain; across domains through the master | Yes |
| Physical (acausal) | Across/through pairs (voltage–current, force–velocity); not planned in SimSandbox itself: acausal models are to come from Modelica through FMI import ([ADR 0084](../decisions/0084-where-typed-equations-stop.md)) | No |
| Field coupling | Always cross-domain, explicit mesh mapping, conservative interpolation where required | No |
| Checks | Direction, shape and unit checked at connect time: both ends need the same unit (dimension and scale); converting is a visible `units.convert` block ([ADR 0045](../decisions/0045-units-in-typed-equations.md)); each input connected at most once | Yes |

## Composition

- Models nest ([ADR 0066](../decisions/0066-models-nest-as-blocks.md), [ADR 0068](../decisions/0068-one-kind-of-nested-model.md)): a model file uses other models, defined in it (`models`) or in files of their own, with their input blocks and declared outputs as ports. Loading flattens each use on its user's clock into its blocks (`use/inner`), through internal subsystems (`crates/simsandbox-file/src/subsystems.rs`, never written in files), so Blocks never see nesting; parameters of the model and of each use reach block parameters through formulas (`ParamPlan`). Uses on their own clocks stay apart and are stepped by the kernel's clocks.
- A **study** is a block (`study`) whose definition is a model and a `sample`: its inputs are the model's input blocks, its outputs arrays with one value per run ([ADR 0070](../decisions/0070-studies-are-blocks.md)).
- **Models over sets of members** (array cells, agents, study points, later mesh cells) are rows with ids seen from outside as arrays; structure changes only between steps, through labelled transfers, and different structures meet only through explicit mapping blocks ([ADR 0070](../decisions/0070-studies-are-blocks.md) point 4).
- The saved model will be a JSON file naming each Block by a registered type ([ADR 0007](../decisions/0007-json-model-files.md)), with an optional `controls` section for sliders, playback speed, default plots and the opening view ([ADR 0012](../decisions/0012-controls-in-model-files.md), [ADR 0014](../decisions/0014-view-in-controls.md)).

## Current restrictions

- Snapshots and outputs ([ADR 0063](../decisions/0063-probes-on-wires.md)): a Block whose outputs have no feedthrough and no populations has them computed again on rewind (`compute_outputs` on the restored state), provided they come out the same bit for bit when the snapshot is taken; `compute_outputs` must therefore give what `do_step` leaves in the outputs, or the Block's outputs are simply kept.
- Outputs that copy the state ([ADR 0063](../decisions/0063-probes-on-wires.md)): an output may declare that its values are the Block's state from an offset (`PortSpec::from_state`, field `state`). Rewind snapshots then leave it out and restore it from the state. The kernel checks the copy bit for bit at every snapshot and keeps the output when it differs, so a wrong declaration costs memory, never exactness. Typed equations declare every state's output; fused groups shift the offsets; `eq.lorenz`, `eq.coupled_oscillator`, `eq.pendulum`, `eq.heat_rod` and `eq.grass` declare theirs.
- Direct feedthrough ([ADR 0040](../decisions/0040-feedthrough-and-algebraic-loops.md)): an output lists the inputs it depends on at the same instant (`PortSpec::depends_on`). The master evaluates such outputs in dependency order at every communication point, fused groups at every right-hand-side evaluation, and algebraic loops are solved as `run.loops` says (Newton by default). Ports of varying length (populations, rows) feed through too: the plan orders them along their wires and routes their frames into a block just before computing it; a loop through them is refused.
- Driven parameters ([ADR 0075](../decisions/0075-parameters-are-inputs-with-defaults.md)): in the kernel any parameter may be driven by an output (`Model::drive`); in a model file only those made inputs ([ADR 0115](../decisions/0115-parameters-are-set-inputs-are-wired.md)). An output lists the parameters it reads at the same instant (`PortSpec::depends_on_params`); one that lists none is taken to read every parameter unless it copies the state, which can report loops that are not there. Typed equations declare it exactly. A Block must read its parameters from the `params` it is given on each call (as the kernel passes them), not keep copies made in `init`, except for starting values, which are read only when it starts. A workspace test (`crates/simsandbox-session/tests/param_declarations.rs`) checks every registered type's declarations by perturbing each parameter.
- `Shape` supports scalars, vectors, grids (`Grid { nx, ny }`, row-major) and point sets (`Points { count, dim }`) and populations (`Population { dim }`: points whose number varies from step to step, [ADR 0034](../decisions/0034-agent-domain.md)). Population ports take no room in the fixed input and output arrays: they are `StepIo::population_inputs`/`population_outputs` (one vector per such port), routed like other connections, and connect only to populations of the same `dim`. Rows ports (`Rows { dim }`, [ADR 0079](../decisions/0079-tables-of-members.md) stage 1b) travel the same way, each frame a `table::RowsFrame`: the table's version, the rows' ids, then the values. Tensors (`Tensor { rank, dims }`, three to eight axes, [ADR 0081](../decisions/0081-shapes-are-lists-of-axes.md)) are flat like grids; meshes come with their domains.
