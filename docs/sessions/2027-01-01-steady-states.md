# 2027-01-01 — Steady states

- **Who:** the owner and an agent (Claude Code)
- **Goal:** [ADR 0127](../decisions/0127-implicit-equations-and-steady-states.md) step 2

## Done

- The method `steady`: the search, the block, its options, several wired together as one system, within fused groups, labels, the example `examples/bistable-steady.ssbx.json`: [as built](../decisions/0127-implicit-equations-and-steady-states.md#as-built).
- Tests of the search against long runs of seven systems (`crates/simsandbox-eq/src/steady/tests.rs`); of blocks against known solutions (`crates/simsandbox-eq/tests/steady.rs`: the cubic up to its folds, a heated rod, a closed chain, a slow part beside a fast one, each way to fail, rewinding to the same bits); of whole models (`crates/simsandbox-session/tests/steady.rs`).

## Decided

- Nothing beyond the ADR's choices; what was settled while building is in its As built.

## Left open

- The ADR's step 4 (loops).
- `steady` for blocks with tables and for the built-in types.
- The app was not opened in a window: the method is in the menu its type lists, which the owner has yet to try.
- The results pinned for macOS and Windows, as in an [earlier note](2027-01-01-stiff-methods-exact.md#left-open).

## Notes for the next session

- `Ask::Together` in `loops.rs` is how the output plan asks for a set to be solved together; step 4's solver for loops could be asked the same way.
- A search's failures on the way (`Equations::failure`) must be taken before its end, or the next step reports them.
