# 2027-01-01 — Implicit equations and steady states: the design

- **Who:** the owner and an agent (Claude Code)
- **Goal:** the next item while [ADR 0126](../decisions/0126-plugin-processes.md)'s step 4 waits for someone to try the guide

## Done

- [ADR 0127](../decisions/0127-implicit-equations-and-steady-states.md), proposed: [ADR 0019](../decisions/0019-equations-without-time.md) had decided only that these come. Nothing is built.

## Left open

- The owner's answers to the ADR's five choices.

## Notes for the next session

- The ADR's measurements are from Python prototypes outside the repository, with derivatives by differences; only the self-wired Kepler block was run in SimSandbox. The evaluations counted will differ when built; which state is found should not, and the tests are to check it.
- "The state a run settles at" was taken from RK4 runs of 60 to 400 s, compared within 1e-3.
- `implicit.rs` has what `steady` needs (structure, colouring, `I − c·h·J` factorised). The harder part is that a block with this method depends on its inputs at the same instant, also within a fused group: see `OutputPlan` in `loops.rs`.
