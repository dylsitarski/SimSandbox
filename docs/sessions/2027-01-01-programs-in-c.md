# 2027-01-01 — Plugins' programs in C and C++

- **Who:** the owner and an agent (Claude Code)
- **Goal:** the `main` for C and C++ of step 4 of [ADR 0126](../decisions/0126-plugin-processes.md)

## Done

- `simsandbox_plugin.h` builds without WebAssembly: `SIMSANDBOX_MAIN(…)` is a program that answers SimSandbox's calls, with `simsandbox_keep` and `simsandbox_take` for a memory that is saved.
- A manifest can name a program beside it, `./solver`; on Windows `solver.exe` is found by that name.
- A section of the [guide](../guides/writing-plugins.md#a-program-in-c-or-c).

## Decided

- What the code settled is under [As built](../decisions/0126-plugin-processes.md#as-built), step 4.

## Left open

- The other half of step 4: someone with an existing Python code tries the guide.
- Run with GCC on Linux. With `python -m ziglang cc` the template also compiles for Windows (GNU) and macOS, strictly, but was not run there; Microsoft's compiler was not tried. CI runs `plugin_native.rs` with each system's GCC or clang once there is a pull request.

## Notes for the next session

- `plugin_native.rs` passes over its tests, saying so, where no compiler is found, but fails then in CI.
- The modules of the templates are the same bytes with the new header, so they were not built again.
