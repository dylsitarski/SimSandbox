# 2027-01-01 — Stiff methods: exact derivatives, a tolerance for each state

- **Who:** the owner and an agent (Claude Code)
- **Goal:** [ADR 0127](../decisions/0127-implicit-equations-and-steady-states.md), accepted by the owner in this session, its stiff-method part first

## Done

- Step 3 for `backward_euler` and `trbdf2`, as its [As built](../decisions/0127-implicit-equations-and-steady-states.md#as-built) says. Tests: `crates/simsandbox-eq/tests/stiff.rs`, and every instruction's derivative against differences in `simsandbox-expr`'s `program/along.rs`.
- [Speed before and after](../design/performance.md#exact-derivatives-in-the-stiff-methods-2027-01-01).

## Decided

- Nothing beyond the ADR's choices; what was settled while building is in its As built.

## Left open

- The results pinned for macOS and Windows of "chain of 10, trbdf2" (`crates/simsandbox-cli/tests/platform-hashes.json`): only Linux could be pinned here. CI fails on the other two until the lines it prints are put in.
- The ADR's steps 1, 2 and 4.

## Notes for the next session

- Accepting any correction that stops shrinking is wrong: TR-BDF2 on the trace at dt 0.1 then ends at 6.08e-10 instead of 8e-13, as its first stage has no solution. `rounded` in `implicit.rs` tells rounding from that by halving the last correction down to neighbouring numbers.
- It is asked only once every correction is small beside the largest state. Asked earlier, it took the jump of `exp(x)*1e6`, whose stage has no solution, for rounding.
- A test that needs TR-BDF2 on the trace must start near the balance (`y0 = 1e-12`).
