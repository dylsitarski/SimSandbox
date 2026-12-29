# How users add blocks and views: the plugin interface compared (2026-12-29)

_Written at the owner's request for [Q28 and Q37](../open-questions.md). The owner accepted it the same day: [ADR 0122](../decisions/0122-plugins-packages-webassembly-processes.md), which also says what the spike showed._

## 1. Recommendation

**One package format and one contract, with two ways to run code:**

1. **Packages first, without code:** a model with its card, pictures and tests, installed and found by name.
2. **WebAssembly for code that travels in shared models**, blocks and views alike. It is the only route here that can run a stranger's code without trusting it, and it can keep results exact.
3. **A separate process for code that already exists** (Python, Julia, C++, Fortran, licensed tools), installed and allowed by the user on each machine. A shared model never starts one by itself.

**Not recommended:** Python inside the app, Julia as a route of its own, and native libraries loaded into the app.

Two things differ from the recommendation of 2026-10-26 in Q28:

- **Python moves out of process.** Running it inside the app saves only microseconds per step (section 3) and costs an embedded interpreter and crashes shared with the app.
- **The process route is part of the plan, not an afterthought.** [ADR 0091](../decisions/0091-equations-first-hosting-for-existing-codes.md) says plugins are for existing codes first, and most of those will not compile to WebAssembly. WebAssembly alone would miss the stated purpose.

## 2. What a plugin must fit

These are already decided, so they judge the options:

| Requirement | From |
| --- | --- |
| State lives in the kernel, so rewind, replay and saved runs work | [ADR 0036](../decisions/0036-python-blocks.md), [0038](../decisions/0038-phase-1-revised.md) |
| Loading a model evaluates no code from it; opening one never calls a compiler | [ADR 0111](../decisions/0111-a-declarative-modelling-language.md), [0082](../decisions/0082-exactness-is-labelled.md) |
| A model reads only what it was granted | [ADR 0092](../decisions/0092-what-a-model-file-may-read.md) |
| Each block states whether its results are exact, exact on this machine, or approximate | [ADR 0082](../decisions/0082-exactness-is-labelled.md) |
| Existing codes first, not a second way to write equations | [ADR 0091](../decisions/0091-equations-first-hosting-for-existing-codes.md) |
| Usable headless and by agents: `describe`, `check`, `run`, `render` | [ADR 0039](../decisions/0039-ai-agent-access.md) |
| Blocks and views share one interface | [ADR 0057](../decisions/0057-phase-2-plan.md) |

The Block contract suits this well: parameters, inputs, state and outputs are flat lists of numbers, which cross any boundary unchanged. Tables and populations are lists too, but vary in length, so their layout must be fixed.

## 3. The options

| | WebAssembly | Separate process | Python in the app | Native library | More typed equations |
| --- | --- | --- | --- | --- | --- |
| **Safe to open from a stranger** | Yes: sees only what it is handed | No: runs as the user | No | No | Yes |
| **Can crash or hang the app** | No; a hang can be stopped | No; the process can be killed | Yes | Yes | No |
| **Languages** | Those that compile to it: Rust, C, C++, Zig and others | Any | Python | Those with a C interface | Ours |
| **Existing codes** | Self-contained ones; not those needing MPI, a GPU, files or numpy | Any | Python ones | Many | None: rewrite |
| **Works on Windows, macOS and Linux** | One file for all | Needs the tool installed on each | Needs a matching Python | A build for each | Yes |
| **Exact results** | Yes, with the rules in section 4 | Not promised | Not promised | Not promised | Yes |
| **Draws views** | Yes, as a draw list | Possible; slower and not sandboxed | Possible | Possible | No |
| **Author needs** | A compiler | A small helper library | Python | A compiler for each system | Nothing |
| **SimSandbox takes on** | Wasmtime, about 13 MB ([measured](../design/performance.md#compiled-routes-adr-0084-point-6-2026-11-13)) | A small protocol, and starting and stopping processes | Embedding and shipping Python | `unsafe` code, which the workspace forbids outside the compiler crate | Language growth, bounded by [ADR 0084](../decisions/0084-where-typed-equations-stop.md) |

**Julia** (Q28's option c) is a case of the separate process, not another interface: a Julia helper would speak the same protocol. The same holds for the gRPC bridge planned in [solver backends](../architecture/solver-backends.md); plain pipes do for one machine.

### Speed, measured

Time per step, copying the state in and out each time, as the kernel must. The small block is a cart-pole (4 states, RK4); the grid is one diffusion step. Best of seven rounds on a 2.30 GHz Xeon on Linux, 2026-12-29; the code is in [`spikes/plugin-routes`](../../spikes/plugin-routes/README.md).

| Route | Small block | Grid 128 × 128 | Grid 512 × 512 |
| --- | --- | --- | --- |
| Built-in Rust (no copy) | 0.09 µs | 10 µs | 0.30 ms |
| WebAssembly, vector code | 0.08 µs | 18–26 µs | 0.62 ms |
| … that can be stopped (epochs) | 0.08 µs | 19–20 µs | 0.65 ms |
| … that can be stopped (fuel) | 0.08 µs | 20–28 µs | 0.66 ms |
| … with every NaN made the same | 0.28–0.31 µs | 46 µs | 1.1 ms |
| WebAssembly, no vector code | 0.09 µs | 35–48 µs | 0.89 ms |
| Python in process (numpy for grids) | 2.6 µs | 78 µs | 1.7 ms |
| Separate process, Rust | 23 µs | 115 µs | 2.6 ms |
| Separate process, Python (numpy for grids) | 6 µs | 140 µs | 3.0 ms |

- **WebAssembly costs nothing for a small block** and about 2× built-in Rust for a grid, roughly half of that being the copy.
- **A process costs 6–23 µs per exchange**, plus copying. At 1000 steps a second that is 0.6–2.3% of real time: fine live for a few blocks, poor for many small ones. Why the Rust process was slower than the Python one on the small block was not looked into; read it as a range.
- **Python in process gains 3 µs on the small block** over the Python process, and is under 2× faster on grids. That does not pay for its costs.
- One Linux machine only. Compiling the test module took about 20 ms, once per load unless cached.

## 4. How it would work

**A package** is a folder holding a manifest, any models, pictures and tests, and optionally code. The manifest carries what built-in types already declare (ports, units, parameters with roles, methods with labels, a summary), so Definitions, the card and `describe` show a plugin's block like any other **without running its code**. The [interface report](2026-11-20-interface-report.md#7-plugins-in-this-picture-q28-q37) set this out.

**One contract, whatever runs it:** set the start state; take a step; compute outputs. Numbers in, numbers out, with the random seed handed in. Optionally the equations themselves, so that an ODE plugin can be fused and solved together with its neighbours instead of exchanging values once per step ([held wires](../decisions/0121-labels-where-results-are-read.md)).

**Rules that keep the promises:**

- **Nothing remembered between steps outside the state.** A module's own memory could hide some and silently break rewind. `check` would run some steps, repeat them in a fresh copy of the plugin, and fail if the bits differ. This catches mistakes, not every case. An existing code that cannot hand over its state is labelled so, and rewind restarts it.
- **Exactness in WebAssembly.** Arithmetic is the same on every machine; what may differ is [listed by Wasmtime](https://docs.wasmtime.dev/examples-deterministic-wasm-execution.html): the bits inside a NaN, relaxed vector instructions, whether memory can grow, and what the host offers. So: offer no clock, files or randomness; fix the memory limit; switch relaxed vectors off. In the test all 100,000 steps matched built-in Rust's bits, on one machine.
- **NaN is a choice.** Making every NaN identical costs 3.5× on the small block. The cheaper rule: set NaNs to one form as values leave the plugin. What remains is a plugin that inspects a NaN's bits inside itself, which ordinary code does not do.
- **Stopping a hung plugin.** Epochs go by the clock and fuel by [counting instructions](https://docs.wasmtime.dev/examples-interrupting-wasm.html). Epochs suffice where stopping always ends the run with an error; a limit that is part of the result needs fuel.
- **Permission.** WebAssembly runs without asking. A process runs only if its package is installed and the user allowed it on this machine; `check` names it, and a model using it opens with that block marked unavailable. A process is not a sandbox: allowing one is trusting it, like installing a program.
- **Labels must be earned.** A plugin's speed and accuracy are its author's claim until its package's tests pass here ([ADR 0061](../decisions/0061-verified-is-earned-per-case.md)); the views would say which.

**Views (Q37)** run in WebAssembly only. A view gets its signals and returns a list of lines, shapes, meshes and text, which SimSandbox draws in the window and headless. This is how scenes are drawn already ([ADR 0101](../decisions/0101-scene-primitives-are-parametric-meshes.md)). Pointer input goes back through the same recorded route as grabbing, so replay holds. Custom shaders and window controls are left out at first.

**FMI** is a neighbour, not a replacement. It is the standard for exchanging simulation components, and importing FMUs is already on the roadmap. Ordinary FMUs hold native code, so they belong behind the process route and its permission. A [WebAssembly form of FMI 3.0](https://github.com/modelica/fmi-ls-wasm) exists as a draft that calls itself "not normative". Worth following, too early to build on. FMI has no views, pictures or accuracy labels, so our manifest is needed either way.

## 5. Choices for the owner

1. **Accept the direction:** packages, WebAssembly, a separate process, and no Python inside the app? This would settle Q28 and Q37 in an ADR after the spike.
2. **Which code route first?** Recommended: **WebAssembly**. It is the stricter of the two, so a contract that fits it also fits a pipe, while the reverse may not hold; and views need it. The case for the process first: it is less work, and reaches Python users and existing codes sooner. If those are the people you want next, choose it; the contract must then still be written to fit WebAssembly.
3. **Is it acceptable that a shared model using a process plugin does not run for someone who lacks it?** Recommended: yes, saying plainly what is missing. The alternative is to allow only WebAssembly in shared models.

## 6. Order of work, if accepted

1. **The spike** [ADR 0057](../decisions/0057-phase-2-plan.md) asks for, still to be made (section 3 is a measurement only): one block and one view in WebAssembly in a shared model file. It should include:
   - a small existing C code, to test ADR 0091's purpose;
   - the smallest possible "hello block", since a trivial built-in block took about 50 lines at the [review](2026-11-14-code-review.md);
   - replay compared between Linux, Windows and macOS in CI.
2. **The ADR** settling Q28 and Q37: the manifest, the contract, permissions, versions. It also takes up what [ADR 0098](../decisions/0098-the-kernel-holds-the-contract.md) left in the kernel; the fixed list of domains has to open for plugins. Exactness levels ([ADR 0082](../decisions/0082-exactness-is-labelled.md)) are needed once processes are admitted.
3. **Packages of models**, then **WebAssembly**, then **the process route** with a Python helper; Julia and FMI after, on the same protocol.

**What would change the recommendation:** the C code proving impractical to build for WebAssembly, or replay differing between systems. Either would put the process route first and leave WebAssembly to views.

**Not looked into:** where packages are published and how they are signed; the browser; GPU code in plugins; how the toolchains feel to an author.
