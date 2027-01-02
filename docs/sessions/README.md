# Session notes

One note per non-trivial working session (human or agent): what was done, what was decided, what is left open. Notes are history: write once, do not edit later. The current state of the project lives in [STATUS.md](../STATUS.md), not here.

## How

1. Copy [`_template.md`](_template.md) to `YYYY-MM-DD-short-title.md`.
2. Keep it short: a reader should understand the session in under two minutes.
3. Add a row below and an entry in the [documentation map](../README.md).

## Index (newest first)

| Date | Note | Summary |
| --- | --- | --- |
| 2027-01-02 | [Random numbers, `dt` and `mod` in typed equations](2027-01-02-random-numbers.md) | ADR 0128 accepted, its step 1 built |
| 2027-01-02 | [Agents in typed equations: the design](2027-01-02-agents-design.md) | ADR 0128 proposed, with update orders, changing rows and neighbour searches measured |
| 2027-01-01 | [Loops out of the kernel](2027-01-01-loops-out-of-the-kernel.md) | ADR 0127 step 4: `run.loops` solved by `simsandbox-eq`, damped where plain Newton fails; steady searches right closer to a fold |
| 2027-01-01 | [Steady states](2027-01-01-steady-states.md) | ADR 0127 step 2: the method `steady`, alone, wired together and beside moving blocks |
| 2027-01-01 | [Unknowns for implicit equations](2027-01-01-unknowns.md) | ADR 0127 step 1: `unknown`, the damped solver, the last solution kept |
| 2027-01-01 | [Stiff methods: exact derivatives, a tolerance for each state](2027-01-01-stiff-methods-exact.md) | ADR 0127 accepted and its step 3 built for `backward_euler` and `trbdf2` |
| 2027-01-01 | [Implicit equations and steady states: the design](2027-01-01-implicit-equations-design.md) | ADR 0127 proposed, with what each search finds measured |
| 2027-01-01 | [Plugins' programs in C and C++](2027-01-01-programs-in-c.md) | ADR 0126 step 4, in part: a `main` in `simsandbox_plugin.h` |
| 2027-01-01 | [Programs that keep more than their states](2027-01-01-programs-that-keep-more.md) | ADR 0126 step 3: saved and replayed memory, where a run ended in its run file |
| 2027-01-01 | [Plugins that run a program, in the app](2027-01-01-plugin-programs-in-the-app.md) | ADR 0126 step 2: the question in the window, runs that wait for a program, what programs print, stopping |
| 2027-01-01 | [Plugins that run a program, headless](2027-01-01-plugin-programs.md) | ADR 0126 accepted and its step 1 built: allowing, the exchange, the Python helper, the exactness label |
| 2026-12-31 | [Plugins that run a program: the design](2026-12-31-plugin-processes-design.md) | ADR 0126 proposed: programs allowed by their contents, numbers over pipes, rewinding and exactness; exchanges with Python measured |
| 2026-12-31 | [Editing several blocks at once: the design and its four steps](2026-12-31-editing-several-blocks.md) | ADR 0125 accepted, all of it built: every edit is kept, the run follows when the model works and goes on from where it is, problems are shown at their places with offers to put them right |
| 2026-12-30 | [Plugin packages: models, blocks, views](2026-12-30-plugin-packages.md) | ADR 0123 accepted; steps 1 to 4 built: plugins listed in a model, their models, WebAssembly blocks and views used, described and tested; `plugin new` and a guide for authors |
| 2026-12-29 | [ADRs compared with STATUS.md](2026-12-29-adr-status-audit.md) | What each ADR leaves unbuilt listed in STATUS.md; stale statements and status lines corrected; the bodies table removed; the work found placed (ADR 0120); four checks built; what a model may read (ADR 0092); Definitions edits blocks inside used models (ADR 0118); labels where results are read (ADR 0121) |
| 2026-11-25 | [Encapsulation and composition](2026-11-25-encapsulation.md) | The interface direction revisited: research note; ADR 0110 (encapsulated models) and ADR 0111 (a declarative modelling language) accepted |
| 2026-12-08 | [Exposure at the top level](2026-12-08-exposure-at-the-top-level.md) | Ports exposed by a click at the top level too; rings kept (ADR 0074 amended) |
| 2026-12-10 | [The mechanism sketcher, step 1](2026-12-10-mechanism-sketcher.md) | ADR 0116 accepted; bodies' shapes drawn true to size, Mass from shape, `render --definition` |
| 2026-11-20 | [The mechanism block](2026-11-20-mechanism-block.md) | ADR 0103 and 0105 built: `simsandbox-mech` (`mech.planar`), the `bodies` field, verification tests, the cart-pole example, Python's `bodies` |
| 2026-11-19 | [The vector registers after faer](2026-11-19-vector-registers-after-faer.md) | A 25× slowdown after implicit methods traced to faer's AVX kernels leaving the vector registers in use; cleared after factorising |
| 2026-11-19 | [Implicit structure and replay](2026-11-19-implicit-structure-replay.md) | Undeclared Jacobian structures dense when small, probed at three states when large (ADR 0104); restored implicit runs replay bit for bit |
| 2026-11-15 | [The equations' front end](2026-11-15-equation-front-end.md) | Review W6: the eight faults of typed equations fixed; the front end's restructuring |
| 2026-11-14 | [Code review](2026-11-14-code-review.md) | Whole-project review: report, work items W1–W13, questions Q56–Q59; no code changed |
| 2026-10-16 | [Kernel prep and ADRs](2026-10-16-kernel-prep-and-adrs.md) | Parameter access, snapshots include parameters, ADRs 0007–0013, model file format, desktop app shell, parameter panel, 3D view, saved views, ADR 0015, file dialogs, views steps 1–3, ADR 0016, typed equations, maps and sweeps, populations and agents, feedthrough, the headless interface and Python package |
| 2026-10-15 | [Project inception](2026-10-15-project-inception.md) | Market research, plan, core decisions, first commit, documentation system |
