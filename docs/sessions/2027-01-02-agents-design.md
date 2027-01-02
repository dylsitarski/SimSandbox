# 2027-01-02 — Agents in typed equations: the design

- **Who:** the owner and an agent (Claude Code)
- **Goal:** start agents as models ([ADR 0079](../decisions/0079-tables-of-members.md) stage 5); the trial of the plugin guide waits

## Done

- [ADR 0128](../decisions/0128-agents-in-typed-equations.md), proposed. Nothing is built.

## Decided

- Nothing yet.

## Left open

- The owner's answers to the ADR's five choices.

## Notes for the next session

- The prototypes were Python and Rust outside the repository. The one of `agents.grazers` used SimSandbox's own draws and gave its run for seed 1 (grass to 11 digits or more, the same count of sheep at 100 s), so the 0.6% between it and the proposed form comes from the order of things within a step, not from the draws.
- Two guesses were wrong on the way: that the three update orders would differ, and that the gap would halve with the step (it is as large at 0.05 s, and gone at 0.0125 s).
- The cost of changing rows is in `simsandbox_compiled::compile`, called for every number of rows from `compiled_for` in `symbolic/explicit.rs`.
