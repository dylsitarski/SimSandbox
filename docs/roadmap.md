# Roadmap

_Last updated: 2026-12-29_

Start with the equation sandbox: it exercises the whole Block contract, delivers all three pillars at small scale, and is useful on its own. Each gate is a working demo, not a feature count. If a gate fails, fix the Block contract before adding any new backend, because every later phase depends on it.

```mermaid
flowchart LR
  P0["Phase 0 · Foundations<br/>one equation, live"] -->|"Gate: Lorenz runs live<br/>on the desktop"| P1["Phase 1 · Composition<br/>connect and reuse"]
  P1 -->|"Gate: ODE + agents<br/>in one graph"| P2["Phase 2 · Breadth<br/>interactive, extensible"]
  P2 -->|"Gate: interactive cart-pole,<br/>replayed bit for bit"| P3["Phase 3 · Research<br/>trustworthy results"]
  P3 -->|"Gate: reproduce a<br/>published result"| V1((v1.0))
```

Tick items here as they land; the current focus and order of work live in [STATUS.md](STATUS.md).

## Phase 0 · Foundations

Goal: one equation, live. Gate: the Lorenz system runs live on the desktop with sliders.

- [x] Block and capability-trait contract
- [x] SI units and checked connections
- [x] Kernel: model graph, co-simulation master, snapshots and rewind
- [x] Equation backend: Euler, RK4, Dormand–Prince 5(4), fusion of equation Blocks
- [x] Speed/accuracy labels on every method
- [x] Headless CLI
- [x] Model file format (load and save)
- [x] Desktop app shell (egui + wgpu)
- [x] Auto-generated parameter panel (typed entry, optional sliders) and live plots
- [x] Symbolic equation entry

## Phase 1 · Composition

Goal: connect and reuse. Gate: an ODE model and an agent model run in one graph (the grazing model: grass regrowing by an ODE, sheep agents eating it). Order and scope: [ADR 0038](decisions/0038-phase-1-revised.md) (revising [ADR 0033](decisions/0033-phase-1-plan.md) and [ADR 0036](decisions/0036-python-blocks.md)); every item meets [ADR 0039](decisions/0039-ai-agent-access.md) (AI agents as first-class users).

- [x] Pluggable views with slots, derived signals and multi-view layout ([ADR 0015](decisions/0015-pluggable-views.md)), built during Phase 0
- [x] Pause, rewind and branch in the UI, built during Phase 0
- [x] 1. Simulation on a worker thread ([ADR 0035](decisions/0035-simulation-worker-thread.md)), sliders live only for real-time models ([ADR 0037](decisions/0037-when-parameter-changes-apply.md))
- [x] 2. Kernel support for populations: tables and variable-length point sets ([ADR 0034](decisions/0034-agent-domain.md))
- [x] 3. Agent domain with a first agent model (grazing)
- [x] 4. Direct feedthrough and algebraic loops in fused groups
- [x] 5. Headless interface for people and AI agents: Python API (PyO3) with results as numpy arrays; `simsandbox describe`, `check` and `render` ([ADR 0039](decisions/0039-ai-agent-access.md); built 2026-10-22, [ADR 0041](decisions/0041-headless-interface.md))
- [x] 6. Visual node canvas: Diagram tab, block positions in the file, edits, start from a reached state, headless diagram images ([ADR 0042](decisions/0042-node-canvas.md); built 2026-10-22). Its data layer for filters and views ([ADR 0032](decisions/0032-filters-as-a-graph.md), [ADR 0050](decisions/0050-data-layer-and-canvas-undo.md)) and undo followed on 2026-10-23
- [x] 7. Subsystems collapsed into reusable Blocks: defined in the file, used by name, flattened on load; declared parameters with formulas ([ADR 0043](decisions/0043-subsystems.md); built 2026-10-23)
- [x] 8. Shareable model files: ask before discarding unsaved changes; a stated rule for older files, tested with fixtures ([ADR 0044](decisions/0044-unsaved-changes-and-older-files.md); built 2026-10-23)

## Phase 2 · Breadth

Goal: interactive real-time models, and heavy physics without rebuilding SimSandbox. Gate: an interactive cart-pole. A typed-equation controller balances a rigid-body pole live; the user disturbs it by dragging and with keys; rewinding and running on with the recorded input reproduces the run bit for bit; the demo is also checkable headless; every backend added passes its verification tests. Order, scope and gate: [ADR 0057](decisions/0057-phase-2-plan.md). **Gate met 2026-11-20** (the owner): `examples/cartpole.ssbx.json`, an LQR controller in typed equations balancing a mechanism block's pole, grabbed in a scene, replayed bit for bit after a rewind and headless, its results pinned on Linux, Windows and macOS. The direction (agreed 2026-10-26) keeps a general game engine out of scope: no assets, audio, gameplay scripting or game export, and mature engines are wrapped, not written.

- [x] 1. Inputs: live, scheduled and replayed ([ADR 0058](decisions/0058-inputs-live-scheduled-replayed.md)), runs saved as run files ([ADR 0059](decisions/0059-run-files.md)). Input blocks and views that send input; every input recorded for exact replay; scheduled changes in the `run` section as input written in the file ([ADR 0042](decisions/0042-node-canvas.md)); headless input from a file. Built 2026-10-26; checked by the owner in the window on 2026-10-27
- [x] 2. Typed equations with arrays and grid stencils ([ADR 0060](decisions/0060-arrays-in-typed-equations.md)), faster evaluation ([Q35](open-questions.md)), and an implicit method for stiff grids ([Q17](open-questions.md)); typed agent rules revisited ([Q26](open-questions.md)). Built 2026-10-27/28; implicit methods on large 2D grids made faster by [ADR 0087](decisions/0087-implicit-lu-on-the-matrix-pattern.md)
- [x] 2b. Probes: canvas nodes that record and save chosen values at chosen times, a memory budget, and exact runs on several cores ([ADR 0062](decisions/0062-probes-recording-and-replay.md), [ADR 0063](decisions/0063-probes-on-wires.md)); recompute on demand (Fill the past). Its fast mode gave way to exactness labels ([ADR 0082](decisions/0082-exactness-is-labelled.md)), to build with the first block that is not exact
- [x] 3. Rigid bodies and a 2D scene view whose bodies can be grabbed (the gate). The spike compared MuJoCo, Rapier and a native solver ([report](research/2026-11-19-rigid-body-spike.md)); jointed mechanisms are a native articulated-body block ([ADR 0103](decisions/0103-rigid-body-engine.md), [ADR 0105](decisions/0105-mechanism-file-form.md)), with Rapier for contacts to come. The scene view is the first use of views from primitive layers ([ADR 0093](decisions/0093-scenes-from-primitive-layers.md), [ADR 0101](decisions/0101-scene-primitives-are-parametric-meshes.md), [ADR 0102](decisions/0102-scene-bindings-may-name-parameters.md)), built as far as the cart-pole needs. Built 2026-11-18 to 2026-11-20; the gate met 2026-11-20. Left for when a model needs them: contacts (Rapier), closed loops, 3D bodies and scenes
- [ ] 4. One plugin interface for user-defined blocks and views, as decided in [ADR 0122](decisions/0122-plugins-packages-webassembly-processes.md), the WebAssembly spike done, packages of models, blocks and views in WebAssembly, and a guide for authors, built ([ADR 0123](decisions/0123-plugin-manifest-and-contract.md)); designed first for codes that already exist ([ADR 0091](decisions/0091-equations-first-hosting-for-existing-codes.md)); four small items come before it ([ADR 0120](decisions/0120-order-of-work-after-the-audit.md))

After the gate, in an order chosen then:

- [ ] ML Blocks (ONNX Runtime)
- [ ] FMI 3.0 import and export
- [ ] Fast GPU fluids (real-time method)
- [ ] Co-simulation master with adaptive steps, coupling-error estimates, iteration and rollback; run-ahead for models linked one way ([ADR 0090](decisions/0090-one-engine-for-nested-models.md) point 4)
- [ ] Acausal physics from Modelica through FMI import ([ADR 0084](decisions/0084-where-typed-equations-stop.md), replacing physical connections in the equation domain)

## Phase 3 · Research

Goal: trustworthy results. Gate: reproduce a published result end to end.

- [ ] First, a convergence check: a case earns Verified by rerunning at half the step (and twice the cells on grids) and showing the change as an error estimate; the label lasts until the model changes ([ADR 0061](decisions/0061-verified-is-earned-per-case.md)). First cases: the heat-rod examples
- [ ] CFD/FEM batch runs (OpenFOAM, FEniCSx)
- [ ] Uncertainty quantification (parameter sweeps are built, as studies: [ADR 0070](decisions/0070-studies-are-blocks.md), [ADR 0071](decisions/0071-sweeps-are-studies.md))
- [ ] Provenance reports
- [ ] Cluster execution
- [ ] Standalone player app and explorables gallery
- [ ] AI model assistant
