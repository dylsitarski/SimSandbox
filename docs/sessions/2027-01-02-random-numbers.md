# 2027-01-02 — Random numbers, `dt` and `mod` in typed equations

- **Who:** the owner and an agent (Claude Code)
- **Goal:** [ADR 0128](../decisions/0128-agents-in-typed-equations.md) accepted, and its step 1 built

## Done

- `uniform`, `normal`, `dt` and `mod`, with tests against known moments and a random walk's spread ([as built](../decisions/0128-agents-in-typed-equations.md#as-built), [reference](../reference/typed-equations.md#random-numbers)).
- The kernel's capability `Stepped` and `Model::set_step` ([block contract](../architecture/block-contract.md)).

## Decided

- ADR 0128 accepted by the owner with all its recommendations, and agents acting strictly in turn added to its order of work (step 5). Q26 is resolved.
- An undeclared `dt` in rates or in a block without states is refused, not a parameter of value 1.

## Left open

- Step 2 of the ADR, agents on grids.
- The ADR allows draws in the rules of maps only. The rules of a block with rates run between steps too, so the reason against noise in rates does not hold for them; nothing asked for it yet.

## Notes for the next session

- `symbolic/draws.rs` renames each draw in the syntax tree before axes are found. An expression parsed later than `declare` (starting values are, in `shaped.rs`) must go through `draws::name` or `draws::refuse` itself; one that does not is refused by `axes_of` and `lower`, not drawn wrongly.
- What a program reads of the draws is found from its steps (`per_step` in `program.rs`), so drawing costs only where a number is used.
- A block compiled again for another number of rows is a new `EquationSet`: `compiled_for` passes it the step.
- `compute_outputs` of `agents.grazers` loses what was eaten, so it must not be called for a new length of step: that is why `Stepped` says `reads_dt`.
