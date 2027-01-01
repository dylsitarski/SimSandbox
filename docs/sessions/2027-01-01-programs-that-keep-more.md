# 2027-01-01 — Programs that keep more than their states

- **Who:** the owner and an agent (Claude Code)
- **Goal:** step 3 of [ADR 0126](../decisions/0126-plugin-processes.md)

## Done

- `"memory": "saved"` and `"replayed"` for plugins that run a program: through a rewind, an edit, a run file, and in `plugin test`. The Python helper has `BLOCK_save` and `BLOCK_restore`; the exchange has calls 5 and 6.
- Run files of models that are not exact hold where the run ended (`ended`), and a replay says how far from there it ends.
- The notes under the run controls in the app wrap onto a second line in a narrow window, where **Stop the plugin** could be out of sight.

## Decided

- What the code settled is under [As built](../decisions/0126-plugin-processes.md#as-built), step 3.

## Left open

- Step 4 of ADR 0126.
- The owner has not tried it in the window; the app was run in tests only.
- Run on Linux only in this session; CI runs the tests on Windows and macOS.
- Not tried with a real code that keeps its own history, only with small ones made for the tests.

## Notes for the next session

- What a program's block saves is short for one that is `replayed`: a place in the calls noted here. To put it in a file or another process it must go through `simsandbox_plugins::process::carried`, as `Session::run_file` does.
- `process::held` keeps a program alive between the session that passes a run on and the one that takes it.
- `BlockSpec::programs` (names and versions of plugins) replaces `program: bool`.
- `limits::stop` and `process::going_back` are for the whole process: the test that uses them in `plugin_memory.rs` holds a lock against the others.
- A rewind goes to the last snapshot at or before the time asked. Steps of 0.1 do not add up to 1.5 exactly, so a test asks for a little more.
