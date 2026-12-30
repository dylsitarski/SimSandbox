# 0122 — Plugins: packages, WebAssembly for shared code, processes for existing codes

- **Status:** Accepted (owner, 2026-12-29); the spike is done, the interface itself not built
- **Date:** 2026-12-29

## Context

How users add blocks ([Q28](../open-questions.md)) and views (Q37) without rebuilding SimSandbox: item 4 of [ADR 0057](0057-phase-2-plan.md), for existing codes first ([ADR 0091](0091-equations-first-hosting-for-existing-codes.md)). The [comparison](../research/2026-12-29-plugin-interface.md) measures the options and says what a plugin must fit.

## Options considered

| Option | Pros | Cons |
| --- | --- | --- |
| **Packages; WebAssembly for shared code; a separate process for existing codes** | a stranger's model is safe to open; exact results; any existing code has a way in | two ways to run code; Wasmtime, about 13 MB |
| WebAssembly only | one way; every plugin safe | leaves out codes needing Python, MPI, a GPU or files, most of ADR 0091's purpose |
| A separate process only | least to build; any language | nothing safe to share; not exact; poor for views |
| Python in the app | quick to write | not safe; a crash takes the app; saves microseconds a step over a process |
| Native libraries | fastest | not safe; a build per system |

## Decision

1. **A plugin is a package:** a manifest, any models, pictures and tests, and optionally code. The manifest says what built-in types declare, so a plugin's block is shown and checked without running its code. Packages of models alone come first.
2. **Code in shared models is WebAssembly**, for blocks and views. It runs without asking, is offered nothing (no files, clock or randomness), and its memory and time are bounded.
3. **Existing codes run in a separate process**, of a package the user installed and allowed on that machine. A model never starts one by itself. A shared model may use one; where it is missing, the model opens with that block unavailable, saying what is missing.
4. **No Python in the app**, no route of its own for Julia, no native libraries: Python and Julia are processes speaking the same protocol. Embedding Python ([ADR 0036](0036-python-blocks.md), put off by [0038](0038-phase-1-revised.md)) is dropped.
5. **One contract for both ways**, written to fit WebAssembly, the stricter: state in the kernel, numbers in and out.
6. **Views are WebAssembly only** and return a list of shapes that SimSandbox draws.
7. **Order:** the spike; an ADR for the manifest and the contract, settling the list below; packages of models; WebAssembly; processes, with a Python helper.

## What the spike showed (2026-12-29)

`spikes/wasm-plugin` (removed 2026-12-30, its plugins now in [`examples/plugins`](../../examples/plugins); last in commit `d478812`): one block and one view in a shared model file, a second block solved with typed equations. No change to SimSandbox's own code was needed: both register as types beside the built-in ones.

| Asked | Found |
| --- | --- |
| Can existing code be used as it is? | Yes, for self-contained code. SGP4 (3,000 lines of C++, unchanged) gives its published results for 32 verification satellites, to 5 × 10⁻⁸ km, and an error for the 33rd, whose elements are impossible, as it should. Its printing and reading functions had to be replaced by empty ones, since a plugin has no files |
| The same bits on every system? | Yes: both models gave identical bits on Linux and Windows (x86-64) and macOS (Arm) |
| Does rewind hold? | Yes, bit for bit |
| Solved together with neighbours? | Yes: a plugin that gives its equations is fused with typed equations and gives the bits of the same block written as typed equations |
| How small is the smallest block? | 14 lines of C and 17 of manifest, comments and blank lines included; the module is 242 bytes |
| Does the sandbox hold? | A plugin that hangs is stopped after 2 s; one that crashes, writes outside its memory or asks for a function fails with a reason; more memory than allowed is refused |
| Can a plugin that hides state be found? | Yes: repeating each step in a fresh copy showed it at once. **And existing code that cannot hand over its state can still be rewound:** its whole memory can be saved and put back |

**Gaps in SimSandbox the next ADR must settle:**

- **Errors while solving:** `Equations` cannot fail, so a plugin that stops inside a fused group gives NaN and no reason.
- **View settings:** a view in a model file takes a scene's keys only; the spike put the plugin's name in its `selection`.
- **Run hashes:** a run file records a block's named files. The manifest is one; the module it names is not, so a changed module would go unnoticed. The manifest should hold the module's hash.
- **Methods belong to a type**, not to a block: all plugin blocks share one type in the spike, so a model must write `method` for one that gives equations. Each plugin block should be a type of its own (`satellite.sgp4`), which also lets `describe` and the app's lists show it.
- **Kernel leftovers** of [ADR 0098](0098-the-kernel-holds-the-contract.md), with `Domain`'s fixed list.

**Not tried:** tables and populations, random draws, text in a view, pointer input, the app's window, updating a plugin while a model is open, the process route.

## Consequences

- Q28 and Q37 are resolved. Exactness levels ([ADR 0082](0082-exactness-is-labelled.md)) are needed when processes are built, not before.
- The spike's own workflow went with it: CI now holds plugins to the same bits on the three systems.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): none yet; *plugin package* when built, since nothing now carries code or several models as one thing.
