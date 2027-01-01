# 2027-01-01 — Plugins that run a program, in the app

- **Who:** the owner and an agent (Claude Code)
- **Goal:** step 2 of [ADR 0126](../decisions/0126-plugin-processes.md)

## Done

- The strip that asks (**Allow**, **Look at its files**), the run that waits for its program, edits that need one kept beside the run, **Printed**, the plugins allowed under **Files…**, stopping a program also as it starts, and ending all of them as the app closes.
- A program block starts its program when it first computes on a thread that runs models, not when it is built.
- A block starting again is given zeros, not the states of the run before (kernel, `Simulator::init_block`): what its start left unset kept the old value on a restart, in every kind of block.

## Decided

- What the code settled is under [As built](../decisions/0126-plugin-processes.md#as-built), step 2.

## Left open

- Steps 3 and 4 of ADR 0126.
- The owner has not tried it in the window; it was looked at in screenshots under Xvfb (the strip, and the example `rod` running).
- Run on Linux only in this session; CI runs the tests on Windows and macOS.

## Notes for the next session

- `reading::is_computing` is a flag of the thread. `parallel::each` and `Pool` hand it to the threads that share a step's work; any other thread that is to run a model must be given the context.
- `Session::unavailable` holds the plugins a model waits for. While there are any, `unevaluated()` is false, so that the worker does not try again and again; `look_for_programs` looks again.
- The app's tests keep the answers in a folder of their own (`programs::keep_settings_in`), one for the whole test process: those that allow something run one at a time (`app/program_tests.rs`).
- Signals are recorded only if a view reads them, so a test that reads a block's value in a model without a view asks `Session::outputs_of`.
- `limits::stop` is for the whole process. A `Live` that is dropped therefore does not stop plugins in tests, where others run theirs at the same time.
- `a_view_that_hangs_is_stopped_once` (`plugin_views.rs`) failed once while four test programs, clippy and the Python build shared four cores: its wait of 3 s took 6.06 s, over its bound of 6. It passed alone, with every core busy, and in the next full run. Nothing it uses was changed in this session; if it fails in CI, its bound is the first thing to look at.
