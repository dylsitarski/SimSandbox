# 2027-01-01 — Loops out of the kernel

- **Who:** the owner and an agent (Claude Code)
- **Goal:** fewer evaluations for steady states; [ADR 0127](../decisions/0127-implicit-equations-and-steady-states.md) step 4

## Done

- The solvers of `run.loops` are in `crates/simsandbox-eq/src/loops.rs`, given to the kernel through the registry: [as built](../decisions/0127-implicit-equations-and-steady-states.md#as-built).
- Steady searches solve each step to 1e-6, where it was 1e-3: they got stuck just past a fold.
- The evaluation counts of steady searches corrected: with exact derivatives, the default, not by differences.

## Decided

- The owner agreed to a looser tolerance (0.03) to save evaluations. It was not kept: it broke the steady example, and the test that came of it showed 1e-3 to be too loose as well. Searches cost 4 to 32% more evaluations than at 1e-3 on six of the seven systems, and 21% fewer on the Lorenz system.

## Left open

- The results pinned for macOS and Windows, as in an [earlier note](2027-01-01-stiff-methods-exact.md#left-open).
- The sample designs (`sampling.rs`) are still in the kernel ([ADR 0070](../decisions/0070-studies-are-blocks.md)).

## Notes for the next session

- The 356 starts compared with long runs hold none near a fold; agreement there says nothing about folds. Run the examples after any change to the search.
