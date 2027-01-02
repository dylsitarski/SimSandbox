# Documentation system

_Last updated: 2026-11-19_

This page is the map of every document in the repository and the rules for keeping them current. The repository is the single source of truth for SimSandbox ([ADR 0005](decisions/0005-repository-as-source-of-truth.md)).

## Principles

1. **One home per fact.** Each piece of information lives in exactly one document; others link to it.
2. **Typed documents.** Every document has a type (below) that fixes its purpose and when it must change.
3. **Decisions are immutable, status is living.** ADRs and session notes are append-only history; status, roadmap and architecture docs are kept current.
4. **Docs change with code.** A change that alters behaviour, architecture or plans updates the matching document in the same commit.
5. **Checked by CI.** `scripts/check_docs.py` fails the build if a document is missing from this map, a relative link is broken, or an ADR is missing from the decision index.

## Document types

| Type | Purpose | Changes when | Style |
| --- | --- | --- | --- |
| Entry point | Orientation and session protocol for agents and contributors | The workflow changes | Imperative checklist |
| Status | The current state of the project: done, in progress, next, limits. **Done recently** holds a week; older entries move to the status archive | Every working session | Short lists, dated |
| Vision | Why the project exists, pillars, scope and non-goals | Rarely; a change needs an ADR | Prose |
| Roadmap | Phases, gates and the task list for each phase | A task finishes or the plan changes | Checklists |
| Architecture | How the system is built and why it is shaped that way | The design changes | Spec, with diagrams as needed |
| Design | How users experience the product | UX plans change | Spec |
| Decision record (ADR) | One accepted decision, its context and consequences | Never edited after acceptance, except its Status line; superseded by a new ADR | Fixed template |
| Open questions | Undecided questions, each with options and an owner | A question is raised or resolved (resolution becomes an ADR) | Table |
| Risks | Known risks and mitigations | A risk changes | Table |
| Guide | How to do a recurring task | The task changes | Steps |
| Reference | The whole of one language or format as the code reads it, held to the code by a test | The code changes | Tables and examples that parse |
| Research | Background findings that informed decisions | New research | Prose with sources |
| Session note | What one working session did, decided and left open | Created once per session; not edited later | Fixed template |
| Changelog | User-visible changes per release | Any user-visible change | Keep a Changelog |

## Map

### Root

| Document | Type | What it covers |
| --- | --- | --- |
| [README.md](../README.md) | Entry point | Public front page: what SimSandbox is, how to build it |
| [AGENTS.md](../AGENTS.md) | Entry point | Reading order, working rules and session-close checklist for agents |
| [CLAUDE.md](../CLAUDE.md) | Entry point | Points Claude Code at AGENTS.md |
| [CONTRIBUTING.md](../CONTRIBUTING.md) | Guide | Branches, commits, pull requests, definition of done |
| [CHANGELOG.md](../CHANGELOG.md) | Changelog | User-visible changes |
| [python/README.md](../python/README.md) | Guide | The Python package's layout and checks |
| [spikes/compiled-routes/README.md](../spikes/compiled-routes/README.md) | Guide | The compiled-route comparison of ADR 0084: how to build and run it |
| [spikes/plugin-routes/README.md](../spikes/plugin-routes/README.md) | Guide | Times a block by each way a plugin could run (Q28): how to build and run it |
| [spikes/rigid-body/README.md](../spikes/rigid-body/README.md) | Guide | The rigid-body spike of ADR 0057 (Rapier against MuJoCo): how to get MuJoCo, build and run it |

### Project

| Document | Type | What it covers |
| --- | --- | --- |
| [STATUS.md](STATUS.md) | Status | Current state and next tasks |
| [status-archive.md](status-archive.md) | Status | Done entries older than a week, moved from STATUS.md; not edited |
| [vision.md](vision.md) | Vision | Purpose, three pillars, scope, non-goals |
| [roadmap.md](roadmap.md) | Roadmap | Phases 0–3, gates, task checklists |
| [open-questions.md](open-questions.md) | Open questions | Decisions not yet made |
| [risks.md](risks.md) | Risks | Risk register |
| [glossary.md](glossary.md) | Guide | Terms used across the project |

### Architecture and design

| Document | Type | What it covers |
| --- | --- | --- |
| [architecture/overview.md](architecture/overview.md) | Architecture | Layers, crate map, data flow, tech stack |
| [architecture/block-contract.md](architecture/block-contract.md) | Architecture | The Block contract, coupling, connections, composition |
| [architecture/method-classification.md](architecture/method-classification.md) | Architecture | Speed and accuracy labels, composition rules, earning Verified |
| [architecture/solver-backends.md](architecture/solver-backends.md) | Architecture | Planned domains and the engines each wraps |
| [architecture/visualization.md](architecture/visualization.md) | Architecture | Signals, pluggable views, slots, style layers, file representation, migration steps |
| [design/interaction.md](design/interaction.md) | Design | Interaction, parameters, visualization, ways to build |
| [design/performance.md](design/performance.md) | Design | Where run time goes, how to measure it, what was done and what is left |

### Decisions

| Document | Type | What it covers |
| --- | --- | --- |
| [decisions/README.md](decisions/README.md) | Decision record | Index of ADRs and how to write one |
| [decisions/0000-template.md](decisions/0000-template.md) | Decision record | Template |
| [decisions/0001-rust-core.md](decisions/0001-rust-core.md) | Decision record | Rust core |
| [decisions/0002-layered-block-contract.md](decisions/0002-layered-block-contract.md) | Decision record | Layered Block contract |
| [decisions/0003-desktop-first.md](decisions/0003-desktop-first.md) | Decision record | Desktop-first |
| [decisions/0004-method-classification.md](decisions/0004-method-classification.md) | Decision record | Method classification |
| [decisions/0005-repository-as-source-of-truth.md](decisions/0005-repository-as-source-of-truth.md) | Decision record | Repository as single source of truth; this documentation system |
| [decisions/0006-apache-2-license.md](decisions/0006-apache-2-license.md) | Decision record | Apache-2.0 license |
| [decisions/0007-json-model-files.md](decisions/0007-json-model-files.md) | Decision record | JSON model files with a block-type registry |
| [decisions/0008-native-egui-ui.md](decisions/0008-native-egui-ui.md) | Decision record | All-native desktop UI with egui and wgpu |
| [decisions/0009-hobbyists-first.md](decisions/0009-hobbyists-first.md) | Decision record | Hobbyists are the first audience |
| [decisions/0010-live-loop-pacing.md](decisions/0010-live-loop-pacing.md) | Decision record | Pace the live loop by wall-clock time |
| [decisions/0011-parameter-entry.md](decisions/0011-parameter-entry.md) | Decision record | Typed parameter entry; ranges are suggestions |
| [decisions/0012-controls-in-model-files.md](decisions/0012-controls-in-model-files.md) | Decision record | Exploration controls are saved in model files |
| [decisions/0013-run-section.md](decisions/0013-run-section.md) | Decision record | Run settings are saved in a `run` section |
| [decisions/0014-view-in-controls.md](decisions/0014-view-in-controls.md) | Decision record | The opening view is saved in `controls` |
| [decisions/0015-pluggable-views.md](decisions/0015-pluggable-views.md) | Decision record | Pluggable views with slots; which style options to expose |
| [decisions/0016-model-curated-views.md](decisions/0016-model-curated-views.md) | Decision record | Models choose the views shown; "More views…" for the rest |
| [decisions/0017-typed-equations.md](decisions/0017-typed-equations.md) | Decision record | Built-in expression parser; typed equation blocks |
| [decisions/0018-one-xy-plot.md](decisions/0018-one-xy-plot.md) | Decision record | One x–y plot replaces time-series and phase views; view presets |
| [decisions/0019-equations-without-time.md](decisions/0019-equations-without-time.md) | Decision record | Typed models without time: formulas and discrete maps first |
| [decisions/0020-methods-for-approximations.md](decisions/0020-methods-for-approximations.md) | Decision record | Only approximating operations have a method choice |
| [decisions/0021-maps-formulas-and-sweeps.md](decisions/0021-maps-formulas-and-sweeps.md) | Decision record | Maps, formula blocks, parameter sweeps, the index axis |
| [decisions/0022-two-parameter-sweeps.md](decisions/0022-two-parameter-sweeps.md) | Decision record | Sweeps over one or two parameters, results as grid fields |
| [decisions/0023-automatic-fusion.md](decisions/0023-automatic-fusion.md) | Decision record | Equation blocks fused automatically; opt-out and explicit groups |
| [decisions/0024-heat-map-axes-and-coordinates.md](decisions/0024-heat-map-axes-and-coordinates.md) | Decision record | Heat map `x`/`y` take the index or declared coordinate fields |
| [decisions/0025-index-aware-view-settings.md](decisions/0025-index-aware-view-settings.md) | Decision record | Slots and settings declare where they apply |
| [decisions/0026-profile-slices.md](decisions/0026-profile-slices.md) | Decision record | Profiles of 2D grids as slices |
| [decisions/0027-explicit-experiments.md](decisions/0027-explicit-experiments.md) | Decision record | Experiments: sampling × run × reduction, at model level |
| [decisions/0028-sweeps-as-samples.md](decisions/0028-sweeps-as-samples.md) | Decision record | Sweeps recorded as samples; grid structure as metadata |
| [decisions/0029-profile-cuts.md](decisions/0029-profile-cuts.md) | Decision record | Profiles as straight cuts in any direction; chosen horizontal axis; interpolation |
| [decisions/0030-filters-and-native-visualization.md](decisions/0030-filters-and-native-visualization.md) | Decision record | Sources → filters → views; native visualization not capped, grows with need |
| [decisions/0031-cut-filters.md](decisions/0031-cut-filters.md) | Decision record | Cut filters with modes: along x, along y, free lines |
| [decisions/0032-filters-as-a-graph.md](decisions/0032-filters-as-a-graph.md) | Decision record | Filters as a graph with named inputs; list first, canvas observer layer later |
| [decisions/0033-phase-1-plan.md](decisions/0033-phase-1-plan.md) | Decision record | Phase 1 order and scope: agents first, grazing model, headless Python, threading when needed |
| [decisions/0034-agent-domain.md](decisions/0034-agent-domain.md) | Decision record | Agent domain: populations as kernel-owned tables without capacity, variable point sets, update order per block, counter-based randomness |
| [decisions/0035-simulation-worker-thread.md](decisions/0035-simulation-worker-thread.md) | Decision record | The simulation runs on a worker thread: commands over a channel, a shared history, pacing unchanged |
| [decisions/0036-python-blocks.md](decisions/0036-python-blocks.md) | Decision record | Python-defined blocks in Phase 1 (superseded by 0038) |
| [decisions/0037-when-parameter-changes-apply.md](decisions/0037-when-parameter-changes-apply.md) | Decision record | Sliders apply while dragged for real-time models, on release otherwise |
| [decisions/0038-phase-1-revised.md](decisions/0038-phase-1-revised.md) | Decision record | Phase 1 order revised; how users define their own blocks decided later; headless Python API kept |
| [decisions/0039-ai-agent-access.md](decisions/0039-ai-agent-access.md) | Decision record | AI agents as first-class users: rules for discovery, checking, headless runs and rendering |
| [decisions/0040-feedthrough-and-algebraic-loops.md](decisions/0040-feedthrough-and-algebraic-loops.md) | Decision record | Direct feedthrough, algebraic loops and typed inputs |
| [decisions/0041-headless-interface.md](decisions/0041-headless-interface.md) | Decision record | Headless commands, CPU rendering of views, the Python package |
| [decisions/0042-node-canvas.md](decisions/0042-node-canvas.md) | Decision record | The node canvas, block positions, edits to a running model, starting from a reached state |
| [decisions/0043-subsystems.md](decisions/0043-subsystems.md) | Decision record | Subsystems, declared parameters and formulas |
| [decisions/0044-unsaved-changes-and-older-files.md](decisions/0044-unsaved-changes-and-older-files.md) | Decision record | Unsaved changes; the rule for older files and format versions |
| [decisions/0045-units-in-typed-equations.md](decisions/0045-units-in-typed-equations.md) | Decision record | Units in typed equations; explicit unit conversion blocks |
| [decisions/0046-units-of-declared-parameters.md](decisions/0046-units-of-declared-parameters.md) | Decision record | Units of model and subsystem parameters and their formulas |
| [decisions/0047-unit-vocabulary.md](decisions/0047-unit-vocabulary.md) | Decision record | The units files accept: prefixes, non-SI and imperial units, grammar |
| [decisions/0048-units-of-external-data.md](decisions/0048-units-of-external-data.md) | Decision record | How data from files and outside solvers gets its units |
| [decisions/0049-state-declarations-and-rate-units.md](decisions/0049-state-declarations-and-rate-units.md) | Decision record | `state` declarations; a line's unit belongs to its left side |
| [decisions/0050-data-layer-and-canvas-undo.md](decisions/0050-data-layer-and-canvas-undo.md) | Decision record | Filters and views on the canvas; promoting filters to blocks; undo |
| [decisions/0051-stateless-blocks-join-fused-groups.md](decisions/0051-stateless-blocks-join-fused-groups.md) | Decision record | Formula and conversion blocks join fused groups |
| [decisions/0052-canvas-for-every-node-place.md](decisions/0052-canvas-for-every-node-place.md) | Decision record | `canvas` names every node's place |
| [decisions/0053-docked-panes-inspector-and-node-values.md](decisions/0053-docked-panes-inspector-and-node-values.md) | Decision record | Dockable tabs and pop-out windows; saved arrangement; inspector and values on nodes |
| [decisions/0054-controls-pane-pins-and-node-toggles.md](decisions/0054-controls-pane-pins-and-node-toggles.md) | Decision record | Controls pane and pins; multi-selection and drafts in the inspector; values opened per node; unit display |
| [decisions/0055-open-nodes-subsystem-values-deferred-windows.md](decisions/0055-open-nodes-subsystem-values-deferred-windows.md) | Decision record | Open nodes saved; values inside subsystems; popped-out windows drawn on their own |
| [decisions/0056-formulas-and-parameters-in-the-app.md](decisions/0056-formulas-and-parameters-in-the-app.md) | Decision record | Formulas typed as `= expression`; declaring and removing model parameters in the inspector |
| [decisions/0057-phase-2-plan.md](decisions/0057-phase-2-plan.md) | Decision record | Phase 2 order, scope and gate |
| [decisions/0058-inputs-live-scheduled-replayed.md](decisions/0058-inputs-live-scheduled-replayed.md) | Decision record | Input blocks, the input track, replay after rewind, scheduled changes |
| [decisions/0059-run-files.md](decisions/0059-run-files.md) | Decision record | Run files: recordings and scenarios beside the model, with the model hash |
| [decisions/0060-arrays-in-typed-equations.md](decisions/0060-arrays-in-typed-equations.md) | Decision record | Arrays, grids, stencils and implicit methods in typed equations |
| [decisions/0061-verified-is-earned-per-case.md](decisions/0061-verified-is-earned-per-case.md) | Decision record | Verified only from a case's convergence check; exact methods are Quantitative |
| [decisions/0064-recorder-node.md](decisions/0064-recorder-node.md) | Decision record | Rewind off by default; the recorder node |
| [decisions/0065-several-models-with-own-clocks.md](decisions/0065-several-models-with-own-clocks.md) | Decision record | Compositions of model files with their own clocks, linked by probes |
| [decisions/0066-models-nest-as-blocks.md](decisions/0066-models-nest-as-blocks.md) | Decision record | Models nest as uses of model files with their own or shared clocks |
| [decisions/0067-experiments-and-time-from-data.md](decisions/0067-experiments-and-time-from-data.md) | Decision record | Experiments over whole models; time from data |
| [decisions/0068-one-kind-of-nested-model.md](decisions/0068-one-kind-of-nested-model.md) | Decision record | One kind of nested model: subsystems become models defined in the file |
| [decisions/0069-repetition-in-blocks.md](decisions/0069-repetition-in-blocks.md) | Decision record | Repetition and recursion of structure belong in blocks |
| [decisions/0070-studies-are-blocks.md](decisions/0070-studies-are-blocks.md) | Decision record | A study is a block; models over sets of members; the concept list |
| [decisions/0071-sweeps-are-studies.md](decisions/0071-sweeps-are-studies.md) | Decision record | Sweeps and experiments are studies; the sample section and the app's sweep removed |
| [decisions/0072-models-with-nothing-in-time.md](decisions/0072-models-with-nothing-in-time.md) | Decision record | Models with nothing in time are evaluated in the app, not run |
| [decisions/0073-ports-and-offered-outputs.md](decisions/0073-ports-and-offered-outputs.md) | Decision record | One place to offer outputs; one list of a used model's ports |
| [decisions/0074-model-interfaces.md](decisions/0074-model-interfaces.md) | Decision record | A model's interface: parameters, inputs and outputs, exposed where they are |
| [decisions/0075-parameters-are-inputs-with-defaults.md](decisions/0075-parameters-are-inputs-with-defaults.md) | Decision record | Parameters are inputs with defaults |
| [decisions/0076-headless-runs-keep-what-is-asked.md](decisions/0076-headless-runs-keep-what-is-asked.md) | Decision record | Headless runs keep what is asked for |
| [decisions/0077-sums-in-fixed-chunks.md](decisions/0077-sums-in-fixed-chunks.md) | Decision record | Sums in fixed chunks |
| [decisions/0078-adaptive-studies.md](decisions/0078-adaptive-studies.md) | Decision record | Adaptive studies |
| [decisions/0079-tables-of-members.md](decisions/0079-tables-of-members.md) | Decision record | Tables of members |
| [decisions/0080-named-axes.md](decisions/0080-named-axes.md) | Decision record | Named axes |
| [decisions/0081-shapes-are-lists-of-axes.md](decisions/0081-shapes-are-lists-of-axes.md) | Decision record | Shapes are lists of named axes |
| [decisions/0082-exactness-is-labelled.md](decisions/0082-exactness-is-labelled.md) | Decision record | Exactness is a labelled property; models need no outside compiler |
| [decisions/0083-rounds-are-not-seconds.md](decisions/0083-rounds-are-not-seconds.md) | Decision record | Rounds are not seconds: models that iterate run as fast as they can |
| [decisions/0084-where-typed-equations-stop.md](decisions/0084-where-typed-equations-stop.md) | Decision record | Where typed equations stop: a causal language of primitives; blocks wrap anything |
| [decisions/0085-meshes-are-tables-of-cells.md](decisions/0085-meshes-are-tables-of-cells.md) | Decision record | Meshes as tables of cells over points, any shape and dimension; refinement by bisection or 2^d split |
| [decisions/0086-views-by-axis-roles-and-mesh-views.md](decisions/0086-views-by-axis-roles-and-mesh-views.md) | Decision record | Views by axis roles (pick, reduce, facet); mesh views on wgpu with an egui path headless |
| [decisions/0087-implicit-lu-on-the-matrix-pattern.md](decisions/0087-implicit-lu-on-the-matrix-pattern.md) | Decision record | Implicit methods' own sparse LU on the matrix's pattern, faer's as fallback |
| [decisions/0104-implicit-structure-independent-of-the-state.md](decisions/0104-implicit-structure-independent-of-the-state.md) | Decision record | Implicit methods' Jacobian structure when a system does not give it: dense when small, probed at three states when large |
| [decisions/0105-mechanism-file-form.md](decisions/0105-mechanism-file-form.md) | Decision record | Accepted: the mechanism block's file form (bodies table, numbers as parameters, ports by joint kind) |
| [decisions/0106-mechanism-forces-are-parameters.md](decisions/0106-mechanism-forces-are-parameters.md) | Decision record | Accepted: a mechanism's forces and loads are parameters, not inputs |
| [decisions/0107-model-cards-and-agent-notes.md](decisions/0107-model-cards-and-agent-notes.md) | Decision record | Accepted: generated model cards; notes required only of agents; agents' parts marked |
| [decisions/0108-interface-synchronized-projections.md](decisions/0108-interface-synchronized-projections.md) | Decision record | Accepted: the interface's direction and order of work |
| [decisions/0109-parameter-roles-key-parameters-port-groups.md](decisions/0109-parameter-roles-key-parameters-port-groups.md) | Decision record | Accepted: parameter roles, key parameters, port groups, descriptions in typed equations |
| [decisions/0110-encapsulated-models.md](decisions/0110-encapsulated-models.md) | ADR | Encapsulated models: changes and what feeds a result through the interface only; reading inside marked; surfaces by level |
| [decisions/0111-a-declarative-modelling-language.md](decisions/0111-a-declarative-modelling-language.md) | ADR | SimSandbox is a declarative modelling language, not a library |
| [decisions/0112-experiments-may-reach-inside.md](decisions/0112-experiments-may-reach-inside.md) | ADR | Experiments may set values inside a used model, marked |
| [decisions/0113-views-bind-to-interfaces.md](decisions/0113-views-bind-to-interfaces.md) | ADR | Views bind to interfaces: templates, component pictures, view files |
| [decisions/0114-block-types-bring-default-pictures.md](decisions/0114-block-types-bring-default-pictures.md) | ADR | Block types bring default pictures |
| [decisions/0115-parameters-are-set-inputs-are-wired.md](decisions/0115-parameters-are-set-inputs-are-wired.md) | ADR | Parameters are set, inputs are wired; a node shows its interface |
| [decisions/0116-mechanism-sketcher.md](decisions/0116-mechanism-sketcher.md) | ADR | A mechanism built in a sketcher, its block's own editor |
| [decisions/0117-joint-limits-and-located-events.md](decisions/0117-joint-limits-and-located-events.md) | ADR | Joint limits as hard stops; events located within a step |
| [decisions/0118-definitions-is-the-block-editor.md](decisions/0118-definitions-is-the-block-editor.md) | ADR | Definitions is where a block is edited; a double-click opens it; the Inspector retires |
| [decisions/0119-mechanism-editor-shows-the-selection.md](decisions/0119-mechanism-editor-shows-the-selection.md) | ADR | The mechanism editor shows the selection; bodies and joints selected apart; the file form kept |
| [decisions/0120-order-of-work-after-the-audit.md](decisions/0120-order-of-work-after-the-audit.md) | ADR | Where the accepted work the 2026-12-29 audit found goes in the order |
| [decisions/0121-labels-where-results-are-read.md](decisions/0121-labels-where-results-are-read.md) | ADR | Labels on views and exports, what sets them, and held wires |
| [decisions/0122-plugins-packages-webassembly-processes.md](decisions/0122-plugins-packages-webassembly-processes.md) | ADR | How plugins run: packages, WebAssembly, separate processes; what the spike showed |
| [decisions/0123-plugin-manifest-and-contract.md](decisions/0123-plugin-manifest-and-contract.md) | ADR | The plugin manifest, contract and how a model names a plugin |
| [decisions/0124-formulas-of-time-run-in-time.md](decisions/0124-formulas-of-time-run-in-time.md) | Decision record | Formulas of the time run in time, in the app, studies and used models |
| [decisions/0125-edits-are-kept-the-run-follows.md](decisions/0125-edits-are-kept-the-run-follows.md) | Decision record | Edits that break the model for a while are kept; the run follows the document when it works |
| [decisions/0126-plugin-processes.md](decisions/0126-plugin-processes.md) | Decision record | Plugins that run a program: permission, the exchange, rewinding and exactness |
| [decisions/0128-agents-in-typed-equations.md](decisions/0128-agents-in-typed-equations.md) | Decision record | Agents written as typed equations over rows: draws, grids, neighbours |
| [decisions/0127-implicit-equations-and-steady-states.md](decisions/0127-implicit-equations-and-steady-states.md) | Decision record | Implicit equations and steady states: how they are written, which solution is taken; built |
| [decisions/0088-activation.md](decisions/0088-activation.md) | Decision record | Activation of used models and studies: `activate` modes and `restart` |
| [decisions/0089-native-code-for-typed-equations.md](decisions/0089-native-code-for-typed-equations.md) | Decision record | Native code for typed equations: generated Rust compiled where a toolchain exists |
| [decisions/0090-one-engine-for-nested-models.md](decisions/0090-one-engine-for-nested-models.md) | Decision record | One engine for nested models: the merged simulator |
| [decisions/0091-equations-first-hosting-for-existing-codes.md](decisions/0091-equations-first-hosting-for-existing-codes.md) | Decision record | Typed equations first; hosting for existing codes |
| [decisions/0092-what-a-model-file-may-read.md](decisions/0092-what-a-model-file-may-read.md) | Decision record | Reads confined to a project folder and granted folders |
| [decisions/0093-scenes-from-primitive-layers.md](decisions/0093-scenes-from-primitive-layers.md) | Decision record | Scenes as layers of primitives drawn from signals and tables, with frames |
| [decisions/0094-the-full-audience.md](decisions/0094-the-full-audience.md) | Decision record | The full audience: hobbyists, researchers, engineers |
| [decisions/0095-one-block-with-states-fuses-with-its-formulas.md](decisions/0095-one-block-with-states-fuses-with-its-formulas.md) | Decision record | Fusion of one block with states and its formulas; notes for loops stepped apart |
| [decisions/0096-the-native-cache.md](decisions/0096-the-native-cache.md) | Decision record | The native cache: trust, names by processor, size; checked calls of compiled code |
| [decisions/0097-implicit-steps-relative-tolerances-and-fallback.md](decisions/0097-implicit-steps-relative-tolerances-and-fallback.md) | Decision record | Implicit steps: relative tolerances, fresh Jacobians on failure, state kept on error |
| [decisions/0098-the-kernel-holds-the-contract.md](decisions/0098-the-kernel-holds-the-contract.md) | Decision record | The kernel holds the contract; fixed properties as data, the rest capabilities; a `BlockSpec` builder |
| [decisions/0099-cli-exit-codes-and-json-errors.md](decisions/0099-cli-exit-codes-and-json-errors.md) | Decision record | CLI help, exit statuses by kind of failure, `--errors json`, several errors per `check` |
| [decisions/0100-python-wheels-typing-and-dependency-checks.md](decisions/0100-python-wheels-typing-and-dependency-checks.md) | Decision record | Python wheels and typing, checks at the call, CI and `cargo deny` |
| [decisions/0101-scene-primitives-are-parametric-meshes.md](decisions/0101-scene-primitives-are-parametric-meshes.md) | Decision record | Scene primitives as parametric meshes, one drawing path, shape meshes from models |
| [decisions/0102-scene-bindings-may-name-parameters.md](decisions/0102-scene-bindings-may-name-parameters.md) | Decision record | Scene bindings naming parameters: the name rule, values over time recorded in the history |
| [decisions/0103-rigid-body-engine.md](decisions/0103-rigid-body-engine.md) | Decision record | Accepted: a native articulated-body solver for jointed mechanisms and Rapier for contacts; five options, the typed-equations function not taken; state for rewind, file form, rows, grabbing, tests |
| [decisions/0063-probes-on-wires.md](decisions/0063-probes-on-wires.md) | Decision record | Probe outputs, sources of views and filters, what is recorded |
| [decisions/0062-probes-recording-and-replay.md](decisions/0062-probes-recording-and-replay.md) | Decision record | Probes, saving, rewind memory and exact or fast runs |

### Guides

| Document | Type | What it covers |
| --- | --- | --- |
| [guides/development-setup.md](guides/development-setup.md) | Guide | Toolchain on Windows, macOS, Linux and WSL; commands |
| [guides/changing-the-file-format.md](guides/changing-the-file-format.md) | Guide | Adding to or changing the model file format without breaking older files |
| [guides/building-a-mechanism.md](guides/building-a-mechanism.md) | Guide | Building a mechanism by drawing it in its sketcher, trying it, choosing its ports; the same headless |
| [guides/headless.md](guides/headless.md) | Guide | Describe, check, run and render models from the CLI and Python, with the JSON formats |
| [guides/plugins.md](guides/plugins.md) | Guide | Using a plugin in a model |
| [guides/writing-plugins.md](guides/writing-plugins.md) | Guide | Writing a plugin: blocks, views, existing code, tests, what goes wrong |
| [guides/verification-policy.md](guides/verification-policy.md) | Guide | Rules and tests every numerical method must meet |
| [guides/adding-an-integrator.md](guides/adding-an-integrator.md) | Guide | Worked steps for adding a method to the equation domain |
| [guides/adding-a-block-type.md](guides/adding-a-block-type.md) | Guide | Making a model definition loadable from model files |

### Research and history

| Document | Type | What it covers |
| --- | --- | --- |
| [reference/typed-equations.md](reference/typed-equations.md) | Reference | The typed-equations language: statements, expressions, units, functions, limits; given by `describe eq.equations`; examples parsed by a test |
| [reference/mechanisms.md](reference/mechanisms.md) | Reference | Mechanisms (`mech.planar`): the `bodies` columns, the parameters and ports they make, methods, what `check` refuses; given whole by `describe mech.planar` |
| [research/market-landscape.md](research/market-landscape.md) | Research | Existing tools and the gap SimSandbox targets |
| [research/2026-11-14-code-review.md](research/2026-11-14-code-review.md) | Research | Whole-project review of 2026-11-14: vision, correctness, structure, performance, usability; work items W1–W13 |
| [research/2026-11-19-rigid-body-spike.md](research/2026-11-19-rigid-body-spike.md) | Research | The rigid-body spike of 2026-11-19: Rapier against MuJoCo on accuracy, rewind, determinism, speed, contacts, build; the recommendation and its risks; the follow-up with a native articulated-body solver, mechanisms as typed equations and Featherstone as a typed-equations function (estimated) |
| [research/2026-11-20-interface-report.md](research/2026-11-20-interface-report.md) | Research | The interface from concept to a legible model: the cart-pole's problems, paradigms of other tools, five architectures compared, synchronized projections recommended, order of work |
| [research/2026-11-25-encapsulation-and-composition.md](research/2026-11-25-encapsulation-and-composition.md) | Research | Whether the interface work adds housekeeping, how far models are encapsulated, properties from computer science (encapsulation, presentation by level, extension, replaceable parts, replication, contracts), and structure-first against the planned direction |
| [research/2026-12-29-plugin-interface.md](research/2026-12-29-plugin-interface.md) | Research | How users add blocks and views (Q28, Q37): WebAssembly, a separate process, Python in the app, native libraries; measured, with a recommendation and the choices for the owner |
| [sessions/README.md](sessions/README.md) | Session note | Index of session notes and how to write one |
| [sessions/_template.md](sessions/_template.md) | Session note | Template |
| [sessions/2026-12-30-plugin-packages.md](sessions/2026-12-30-plugin-packages.md) | Session note | ADR 0123 accepted; plugin packages of models, blocks and views in WebAssembly built, and a guide for authors (steps 1 to 4) |
| [sessions/2026-12-31-plugin-processes-design.md](sessions/2026-12-31-plugin-processes-design.md) | Session note | ADR 0126 proposed: plugins that run a program |
| [sessions/2027-01-02-random-numbers.md](sessions/2027-01-02-random-numbers.md) | Session note | ADR 0128 accepted and its step 1 built: random numbers, `dt`, `mod` |
| [sessions/2027-01-02-agents-design.md](sessions/2027-01-02-agents-design.md) | Session note | ADR 0128 proposed: agents in typed equations |
| [sessions/2027-01-01-loops-out-of-the-kernel.md](sessions/2027-01-01-loops-out-of-the-kernel.md) | Session note | ADR 0127 step 4: the solvers of algebraic loops |
| [sessions/2027-01-01-steady-states.md](sessions/2027-01-01-steady-states.md) | Session note | ADR 0127 step 2: the method `steady` |
| [sessions/2027-01-01-unknowns.md](sessions/2027-01-01-unknowns.md) | Session note | ADR 0127 step 1: unknowns for implicit equations |
| [sessions/2027-01-01-stiff-methods-exact.md](sessions/2027-01-01-stiff-methods-exact.md) | Session note | ADR 0127 step 3, for the stiff methods |
| [sessions/2027-01-01-implicit-equations-design.md](sessions/2027-01-01-implicit-equations-design.md) | Session note | ADR 0127 proposed |
| [sessions/2027-01-01-programs-in-c.md](sessions/2027-01-01-programs-in-c.md) | Session note | ADR 0126 step 4, in part: plugins' programs in C and C++ |
| [sessions/2027-01-01-programs-that-keep-more.md](sessions/2027-01-01-programs-that-keep-more.md) | Session note | ADR 0126 step 3: programs that keep more than their states, what run files record |
| [sessions/2027-01-01-plugin-programs-in-the-app.md](sessions/2027-01-01-plugin-programs-in-the-app.md) | Session note | ADR 0126 step 2: plugins that run a program, in the app |
| [sessions/2027-01-01-plugin-programs.md](sessions/2027-01-01-plugin-programs.md) | Session note | ADR 0126 step 1: plugins that run a program, headless |
| [sessions/2026-12-31-editing-several-blocks.md](sessions/2026-12-31-editing-several-blocks.md) | Session note | ADR 0125 and its four steps: where edits go in the app, how problems are found, drawn and put right |
| [sessions/2026-12-29-adr-status-audit.md](sessions/2026-12-29-adr-status-audit.md) | Session note | ADRs compared with STATUS.md and the code; the bodies table removed; the work found placed (ADR 0120); four checks built; what a model may read (ADR 0092); Definitions inside used models (ADR 0118); labels where results are read (ADR 0121); plugins decided and tried (ADR 0122) |
| [sessions/2026-11-20-mechanism-block.md](sessions/2026-11-20-mechanism-block.md) | Session note | The mechanism block built (ADR 0103, ADR 0105): `simsandbox-mech`, the `bodies` field, the cart-pole example |
| [sessions/2026-11-25-encapsulation.md](sessions/2026-11-25-encapsulation.md) | Session note | The interface direction revisited; ADRs 0110 (encapsulated models) and 0111 (a declarative modelling language) accepted |
| [sessions/2026-12-08-exposure-at-the-top-level.md](sessions/2026-12-08-exposure-at-the-top-level.md) | Session note | Ports exposed to models using this one by a click at the top level too (ADR 0074 amended) |
| [sessions/2026-12-22-definitions-step-2.md](sessions/2026-12-22-definitions-step-2.md) | Session note | ADR 0118 steps 2–3: a block's intent, parameters and interface in Definitions; equations edited in place |
| [sessions/2026-12-23-mechanism-editor-selection.md](sessions/2026-12-23-mechanism-editor-selection.md) | Session note | ADR 0118 steps 4–5: the mechanism editor shows the selection (ADR 0119); the model's own definition, pins and Find |
| [sessions/2026-12-23-inspector-removed.md](sessions/2026-12-23-inspector-removed.md) | Session note | ADR 0118 step 6: filters, probes and the recorder in Definitions; the Inspector removed; the Python package installed |
| [sessions/2026-12-11-definitions-editor.md](sessions/2026-12-11-definitions-editor.md) | Session note | ADR 0118 (Definitions as the block editor) and ADR 0119 (the mechanism editor shows the selection) accepted; ADR 0116 finished with its guide |
| [sessions/2026-12-10-mechanism-sketcher.md](sessions/2026-12-10-mechanism-sketcher.md) | Session note | ADR 0116 accepted; step 1: bodies' shapes, Mass from shape, `render --definition` |
| [sessions/2026-12-10-joint-limits.md](sessions/2026-12-10-joint-limits.md) | Session note | ADR 0117: joint limits as hard stops, events located within a step; the cart-pole's scene from its mechanism's picture |
| [sessions/2026-11-19-vector-registers-after-faer.md](sessions/2026-11-19-vector-registers-after-faer.md) | Session note | Why typed models slowed after implicit methods ran: faer's AVX kernels and `vzeroupper` |
| [sessions/2026-11-19-implicit-structure-replay.md](sessions/2026-11-19-implicit-structure-replay.md) | Session note | Implicit methods' undeclared Jacobian structure made independent of the state (ADR 0104) |
| [sessions/2026-11-15-equation-front-end.md](sessions/2026-11-15-equation-front-end.md) | Session note | Review W6: typed-equation faults fixed, front end restructured |
| [sessions/2026-11-14-code-review.md](sessions/2026-11-14-code-review.md) | Session note | Whole-project code review; report in research/ |
| [sessions/2026-10-16-kernel-prep-and-adrs.md](sessions/2026-10-16-kernel-prep-and-adrs.md) | Session note | Kernel prep for files and UI; ADRs 0007–0013; model file format; desktop app shell; parameter panel; phase and 3D views; saved views; ADR 0015 |
| [sessions/2026-10-15-project-inception.md](sessions/2026-10-15-project-inception.md) | Session note | Market research through the first commit |

## Conventions

- Living documents start with `_Last updated: YYYY-MM-DD_` under the title.
- File names are lowercase with hyphens; ADRs are `NNNN-short-title.md`; session notes are `YYYY-MM-DD-short-title.md`.
- Link with relative paths so links work on GitHub and locally.
- Diagrams: Mermaid in fenced code blocks (GitHub renders them), so they stay diffable.
- Code references use paths from the repository root, e.g. `crates/simsandbox-core/src/block.rs`.
