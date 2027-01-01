# 2027-01-01 — Plugins that run a program, headless

- **Who:** the owner and an agent (Claude Code)
- **Goal:** step 1 of [ADR 0126](../decisions/0126-plugin-processes.md)

## Done

- ADR 0126 step 1: the manifest's `code.process` and `exactness`, allowing (`programs.rs`), the exchange (`process.rs`), the Python helper and template, the three kinds of block, `unavailable` in `check`, the exactness label in the command line, Python and the app's label line.
- The example `examples/plugins/rod`, tested against the exact solution.
- Guides: [plugins](../guides/plugins.md#plugins-that-run-a-program), [writing one](../guides/writing-plugins.md#a-plugin-in-python), headless.

## Decided

- The owner accepted ADR 0126 with its five recommendations. What the code settled is under [As built](../decisions/0126-plugin-processes.md#as-built).

## Left open

- Steps 2 to 4 of ADR 0126. In the app a model with such a block opens and does not run.
- Ran on Linux only in this session: CI runs the same tests on Windows and macOS, where ending a program with what it started, and finding Python, work differently.

## Notes for the next session

- Whether programs start is `computing` on the thread's `reading::Context`: false unless a command says so. The app's sessions are made by its edit check, on a thread of its own, and become the run, so step 2 must give such a session its programs when it is taken, not when it is built.
- `process::Program` takes an idle process at building and gives it back when dropped; `process::end_idle` must be called before SimSandbox ends, which the app does not do yet.
- `limits::stop` already ends programs, as the app's stop button will need.
- The tests in `plugin_programs.rs` allow packages through the context, never the user's settings; the command line's use `SIMSANDBOX_SETTINGS`.
