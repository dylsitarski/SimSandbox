# 2026-12-31 — Plugins that run a program: the design

- **Who:** the owner and an agent (Claude Code)
- **Goal:** the ADR for plugin processes, item 1 of Next up

## Done

- [ADR 0126](../decisions/0126-plugin-processes.md) written as a proposal. No code changed.
- Exchanges with a Python process measured again, with numpy, a watching thread, several processes at once and the time to start: the table in its Context.

## Decided

- Nothing yet: the ADR's five choices wait for the owner.

## Left open

- The owner's review; then step 1 of its order of building.

## Notes for the next session

- A model runs its blocks' `init` when it is loaded (`Session::load_in`), also at every edit and in `check`. A program must not start there: `study::without_running_studies` is the pattern for a block that is built and gives NaN until it runs.
- `Simulator::point` and `go_on_from` carry a block's `Memory` to a newly built block after an edit, so what `save` returns must mean something to another instance of the block.
- The folders granted for reading are in the app's own storage, which the command line does not read: the allowed programs need a file of their own.
- The measuring programs were scratch and are not kept: a Rust program writing one frame and reading one, against `sys.stdin.buffer` in Python.
