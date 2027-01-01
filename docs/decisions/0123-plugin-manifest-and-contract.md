# 0123 — The plugin package: its manifest, its contract and how a model names it

- **Status:** Accepted (owner, 2026-12-30, with the four recommendations at the end). Its four steps are [built](#built). For plugins that run a program, [ADR 0126](0126-plugin-processes.md) amends points 5 and 9
- **Date:** 2026-12-29
- **When accepted:** views may be made from data ([ADR 0015](0015-pluggable-views.md)); point 6 replaces a suggestion of [ADR 0122](0122-plugins-packages-webassembly-processes.md)

## Context

[ADR 0122](0122-plugins-packages-webassembly-processes.md) decided that plugins are packages, with WebAssembly for shared code and a separate process for existing codes. Its spike left gaps: errors while solving, view settings, changed modules going unnoticed, and one type for all plugin blocks. This ADR settles those, the manifest, and what plugin code is given.

What the code says today:

- Block types are registered once, before any model is read, by plain functions (`BlockFactory` is a `fn`). A plugin's types are known only from the model that names it.
- Studies and run hashes call the built-in registry themselves, so types passed in from outside would not reach a plugin used inside a study.
- A block's default method comes from its **type**. A plugin block that is a type of its own therefore gets one without further work.
- `Rollback`, the capability meant for blocks whose state the kernel does not own, is used by nothing.

## Options considered

**How a model names a plugin**

| Option | Pros | Cons |
| --- | --- | --- |
| Each block names a file (the spike) | nothing new in the file | the path repeated in every block; no types of its own; views need the same again |
| Installed on the machine, named in the model | one copy for all models | a shared model does not open elsewhere; versions clash |
| **The model lists its plugins, folders in its project, each under a short name** | the model and its folder are complete; plugin blocks and views are types like any other | a copy in each project |

**What plugin code is given**

| Option | Pros | Cons |
| --- | --- | --- |
| A fixed list of arguments (the spike) | simplest | anything added later breaks every plugin |
| **One structure, added to only at its end** | old modules keep working; the same for every function | one pointer to follow |
| The WebAssembly component model | typed interfaces, made by tools | needs extra tools for C; lists are copied more; still moving |

## Decision

### 1. A package is a folder

It holds `plugin.json`, the manifest, and whatever that names: a module, models, tests, a licence. It lies inside the model's project folder, so [ADR 0092](0092-what-a-model-file-may-read.md)'s rule covers it unchanged, and a model with its folder is complete.

### 2. A model lists its plugins

```json
{
  "format": 1,
  "plugins": {"sat": "plugins/satellite"},
  "blocks": [{"name": "vanguard", "type": "sat.sgp4", "params": {"e": 0.19}}],
  "controls": {"views": [{"type": "sat.orbit", "bind": {"x": "vanguard.r[0]", "y": "vanguard.r[1]", "z": "vanguard.r[2]"}}]}
}
```

- The short name is the model's own. What the package offers is `NAME.THING`: a block or a view by `type`, a model by `model` (`"model": "sat.tracking"`), as every other use of a model is written, so a study can run one too.
- A name that built-in types use (`eq`, `input`, `mech`, `plot` and so on) is refused.
- **Each model file has its own list;** the models defined in it see it. A model used inside another brings its plugins with it, and two files may use the same short name for different packages.

### 3. The manifest says everything but the code

```json
{
  "format": 1,
  "name": "satellite",
  "version": "1.0.0",
  "summary": "Satellite orbits by SGP4.",
  "license": "MIT",
  "code": {"wasm": "satellite.wasm", "contract": 1},
  "blocks": {
    "sgp4": {
      "summary": "Position and velocity from mean orbital elements.",
      "reference": "Vallado et al., AIAA 2006-6753",
      "params": [{"name": "e", "unit": "", "default": 0.186, "range": [0, 0.9], "description": "Eccentricity"}],
      "outputs": [{"name": "r", "unit": "km", "size": [3]}, {"name": "v", "unit": "km/s", "size": [3]}],
      "method": {"name": "sgp4", "speed": "realtime", "accuracy": "quantitative"}
    }
  },
  "views": {
    "orbit": {
      "summary": "A globe with the orbit around it.",
      "slots": [{"name": "x"}, {"name": "y"}, {"name": "z"}],
      "camera": true
    }
  },
  "models": {"tracking": "tracking.ssbx.json"},
  "tests": [
    {
      "model": "tests/vanguard.ssbx.json",
      "source": "Vallado et al., AIAA 2006-6753, test case 00005",
      "expect": [{"signal": "vanguard.r[0]", "t": 0, "value": 7022.46529266, "tolerance": 1e-6}]
    }
  ]
}
```

- A view's slots take one signal each, or a list (`"many": true`), as built-in slots do.
- Blocks declare what built-in types do: ports, parameters with roles, port groups, states, pictures. `check`, `describe`, the card and Definitions show them **without running the code**.
- **A block is one of three kinds**, by what it declares:
  - `states` and no `method`: equations, integrated by SimSandbox and solved together with their neighbours;
  - `states` and a `method`: it steps itself;
  - no `states`: a formula.
- An output lists the inputs it reads at the same instant (`reads`), as built-in blocks do. `check` looks for unlisted ones by changing each input in turn, which can miss some.
- Unknown fields are errors, as in model files. The manifest gets a JSON Schema.

### 4. The contract: one structure of numbers

```c
#include "simsandbox_plugin.h"

SIMSANDBOX_BLOCK(spring)
void spring_init(const call *c)    { c->x[0] = c->p[2]; c->x[1] = 0; }
void spring_rhs(const call *c)     { c->dx[0] = c->x[1];
                                     c->dx[1] = c->u[0] - c->p[0]*c->x[0] - c->p[1]*c->x[1]; }
void spring_outputs(const call *c) { c->y[0] = c->x[0]; }
```

- `call` holds the time, the step, the random stream, and pointers to parameters `p`, inputs `u`, state `x`, rates `dx` and outputs `y`, each flat and in the manifest's order. New fields are added at the end only; anything else is contract 2, and SimSandbox keeps running contract 1.
- A header for C and C++ and a small file for Rust are provided. The header has the kernel's own random draws, so a plugin's randomness replays as an agent's does.
- **Failing:** a function calls `simsandbox_fail(c, "reason")`, and the block fails with that reason.
- **NaN:** its bits are made one form as values leave the plugin.

### 5. State is the kernel's, or the whole memory is saved

- By default a block keeps nothing between calls. `check` repeats steps in a fresh copy and fails, naming the first step that differs.
- Code that cannot hand over its state declares `"memory": "saved"`. The kernel then saves the module's memory with each of its snapshots and puts it back on rewind. This replaces the unused `Rollback` capability. Such a block cannot give equations, and its memory (at least 64 KB, usually more) counts in the recording's budget.

### 6. What a model uses of a package is in its hash

The loader adds the module and the manifest's entry of each plugin block used to what a run file already records of the model's data files; a package's model counts as any used model file does. A changed module then shows as a changed model, while a reworded summary or a plugin listed and not used changes nothing. ADR 0122 suggested writing the module's hash in the manifest; hashing the file itself needs nothing from authors and cannot be forgotten.

### 7. Types belong to the model that names them

The loader builds a model's plugin types from its `plugins` list, on top of the built-in ones. Studies and used models load through the same path, so they need nothing passed to them. For this:

- block and view factories may hold data (`Arc<dyn Fn>`), and a view type's texts may be owned, not only `'static`;
- a view's name and its slots come from the manifest. Its options are the `style` values views already have, so **a view entry in the model file needs no new keys**.

### 8. A failure while solving has a reason

`Equations` gets one optional method, `failure()`, which the kernel asks of each block in a fused group after a step. If there is one, the step fails with it, like any block's step. Making `rhs` itself able to fail was the alternative; it would change every equation block and put a check in the innermost loop.

### 9. Limits

- A plugin may have 256 MB of memory unless the user allows more.
- A block's call can be stopped from the app at any time. Headless, one call may take 10 s unless `--plugin-time` says otherwise. A view's call may take 0.2 s, since it holds up the window.
- Stopping always ends in an error, never in a result, so it does not affect exactness.

### 10. Views

A view gets the area's size, light or dark with its text colour, its slots' recorded values and, if it asks for one, a camera that SimSandbox turns by dragging. It returns lines, filled shapes, discs and text. Views stay outside the model's hash and its results, as now. A plugin view computes its picture, unlike a scene ([ADR 0093](0093-scenes-from-primitive-layers.md) point 3).

### 11. Labels are earned

- A package's `speed` and `accuracy` are its author's words, and the labels' hover text says so.
- **`quantitative` needs a test** that compares with a known solution and names its source; without one, `check` says so and the block counts as `qualitative`. `verified` cannot be declared ([ADR 0061](0061-verified-is-earned-per-case.md)).
- A test is a model run, with expected values, a tolerance for each and their source, all in the manifest: a model file has no place for them, and the package's claims are then read in one file. `simsandbox plugin test FOLDER` runs them, the repeated steps of point 5, and `check` on every model in the package.

### 12. Processes: only their place is fixed here

A package for an existing code has `"code": {"process": …}` in place of `wasm`, and the same manifest. **Because the manifest travels with the model, a model whose program is missing still opens in full:** its blocks, ports and wires are shown and checked; only running it is refused, saying what to install. How a program is installed, allowed and spoken to is the process step's own ADR, with exactness levels ([ADR 0082](0082-exactness-is-labelled.md)).

### 13. Left out of contract 1

Tables and populations; sizes chosen in the model (a grid of `n` cells); events; Jacobians; views that send input. Each can be added at the end of the structure. Agent codes and grid codes of any size need the first two, so they come next.

## Order of building

1. **Packages without code:** the `plugins` list, the manifest, model types (`sat.tracking`), `plugin test`, `describe`, and the packages' blocks in the app's lists.
2. **Blocks in WebAssembly:** a new crate, `simsandbox-plugins`; the kernel changes of points 5 and 8.
3. **Views in WebAssembly.**
4. **A template and a guide for authors**, tried by writing a plugin from the guide alone.

The spike's plugins become examples and tests, and `spikes/wasm-plugin` with its workflow is removed. Each step ends usable from the file, the command line, Python and the app.

## Consequences

- Wasmtime joins the app, the command line and the Python package: up to about 13 MB each ([measured](../design/performance.md#compiled-routes-adr-0084-point-6-2026-11-13) on a program without Cranelift, which these already hold in part). Version 52 needs Rust 1.98, so the oldest Rust supported moves up from 1.97.
- Updating a plugin means replacing its folder in each project. A command to fetch packages, and a place to publish them, are not part of this.
- `Domain` stays as it is: an equation plugin is `Equations`, any other `External`. Its three unused entries (`RigidBody`, `Fields`, `Ml`) went with step 2, which settles that part of what [ADR 0098](0098-the-kernel-holds-the-contract.md) left. ADR 0122 thought the list would have to open.
- Documents to update when built: the [block contract](../architecture/block-contract.md), the [headless guide](../guides/headless.md), the JSON Schema, and [changing the file format](../guides/changing-the-file-format.md).

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): adds *plugin package*: nothing now carries code, or several blocks, views and models, as one thing. Removes none.

## Choices for the owner

All four were accepted as recommended on 2026-12-30.

1. **Each project holds its own copy of a plugin** (point 2). Recommended: it makes a shared model complete, at the price of copies to update.
2. **`quantitative` only with a cited test** (point 11). Recommended. The softer form shows the author's word with no test required.
3. **Contract 1 without tables and variable sizes** (point 13). Recommended: a smaller contract to get right first. If the codes you want to bring are agent models or grids, they should be in it from the start.
4. **Up to 13 MB more, and Rust 1.98, for everyone, the Python package included** (Consequences). Recommended: a model that opens in the app should open everywhere.

## Built

**Step 1, packages without code** (2026-12-30): `crates/simsandbox-file/src/packages.rs` (the manifest and how names resolve), `crates/simsandbox-session/src/plugins.rs` (describe and test), used as the [guide](../guides/plugins.md) says.

- A plugin's model resolves to its file when it is needed, so wires, studies, parameters, clocks and editing treat it as any used file. The tests compare the two bit for bit (`crates/simsandbox-session/tests/plugins.rs`).
- A model defined in a file and moved to its own takes the plugins it names with it.

**Step 2, blocks in WebAssembly** (2026-12-30): `crates/simsandbox-plugins` (the module running in Wasmtime, its blocks as the kernel's, the checks, the limits, the header for C and C++ and the file for Rust), `crates/simsandbox-file/src/packages/blocks.rs` (the manifest's blocks). The [guide](../guides/writing-plugins.md#blocks) says how to write one; the tests are `crates/simsandbox-session/tests/plugin_blocks.rs`, on the three packages of `examples/plugins`.

- **Point 4:** the call also holds the lists' lengths. Its fields and their places are in `simsandbox_plugin.h`; `t` is the time everywhere, `dt`, `step` and `stream` mean something in `step` only.
- **Point 5:** a block with a saved memory lists at least one state, since a block without states is evaluated and not stepped, and cannot start from a saved `start`. What a module keeps in WebAssembly globals is not saved; `check` finds it.
- **Point 6:** the hash takes the manifest's entry without its words (summary, reference, descriptions, groups, pictures).
- **Point 7:** a used model's plugins join its user's list when the two are put in one file, under another short name where the name is taken. In place of a registry handed to each study, each load adds the types to a copy of the built-in ones, which is cheap to make.
- **Point 9:** in the app the simulation's thread has no limit and a button stops it; the window's own thread has 10 s, and stops a call it has waited 5 s for. One stop ends every plugin call running.
- **Point 11:** the package's test must run a model that uses the block, by the package's own folder, for `quantitative` to count.
- **Wiring:** a vector and a line of the same length now connect, so that a plugin's `[3]` feeds typed equations over an axis of 3.
- `code.process` is refused, saying it is not built yet.

**Step 3, views in WebAssembly** (2026-12-30): `crates/simsandbox-plugins/src/view.rs`, `crates/simsandbox-file/src/packages/views.rs` (the manifest's views). The [guide](../guides/writing-plugins.md#views) says how to write one; the tests are `crates/simsandbox-session/tests/plugin_views.rs`. `spikes/wasm-plugin` is removed.

- **Point 4:** a view's function is given the same structure as a block's, with one pointer more at its end to what only a view needs. SimSandbox adds the room for it to the module's memory, so an author reserves none.
- **Point 7:** view types belong to the model that lists the plugin, as block types do. Their texts are kept for as long as the program runs, once for each version of a manifest, in place of being owned.
- **Point 9:** the 0.2 s hold in the app only, where a view holds up the window; elsewhere a view has a block's limit. One that was stopped is not asked again until the user says so.
- **Point 10:** a slot may name a unit, and signals are converted to it; one that cannot be is refused. The camera is given as the three directions of space on screen, so an author needs no trigonometry. At most 8,192 samples of each signal are given, evenly spaced. A filled shape must be convex.
- A view keeps nothing between pictures: `plugin test` draws each in a fresh copy too, and compares.

**Step 4, a template and a guide for authors** (2026-12-31): `simsandbox plugin new FOLDER [c|rust]` and Python `new_plugin` write a plugin that works as it is (`crates/simsandbox-plugins/src/template.rs`, `template/`); [Writing a plugin](../guides/writing-plugins.md) goes on from there.

- **Compilers:** the guide gives Zig's compiler, from `pip`, for any system, and clang with a C library. Both were tried on Linux only.
- **Point 4:** what a C library asks of a system to print and to end the program is answered, so that existing code builds unchanged: what it prints is dropped, and ending fails the call. A module still gets no files, clock, network or randomness. `_initialize`, where C++ sets up its global objects, is called.
- **Tried by two fresh agents** with only the guide and the program: existing C with its variables in static arrays, and orbits in Rust with two blocks, a view and an offered model. Both worked, after 6 builds and 1. What they stumbled on is fixed in the guide or the program:
  - Inputs read as 0 in `init`, so a block started from 0 and every test passed. They now read as NaN, and `check` says why.
  - `plugin test` kept quiet about a test model whose view does not exist; it now passes on what `check` warns of.
  - `check` said ok to an unwired input in a model that also uses models; it now says what `run` would.
