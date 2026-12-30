# Plugins

A plugin is a folder that a model lists and uses by a short name ([ADR 0123](../decisions/0123-plugin-manifest-and-contract.md)). It can hold models, and **blocks and views whose code is WebAssembly**, written in C, C++, Rust or another language that compiles to it.

## Using one

Put the plugin's folder beside the model, or anywhere in its project folder ([files a model may read](headless.md#files-a-model-may-read)), and list it:

```json
{
  "format": 1,
  "plugins": {"sp": "springs"},
  "blocks": [
    {"name": "stiff", "model": "sp.damped", "params": {"k": 9.0}},
    {"name": "coil", "type": "sp.coil", "params": {"k": 4.0}}
  ]
}
```

A plugin's models are used by `model`, its blocks by `type`, and its views in `controls.views` by `type` too:

```json
"controls": {"views": [{"type": "sp.picture", "bind": {"x": "coil.x"}}]}
```

- The short name (`sp`) is the model's own choice; a name that built-in types start with (`eq`, `input`, `mech` and so on) is refused.
- `sp.damped` is then used like any model file: wired, given parameters, studied, opened and edited. An edit of the original changes the plugin's file, for every model that uses it; the app asks first.
- `sp.coil` is a block type like the built-in ones: its ports, parameters, method, labels and pictures come from the plugin's manifest, and are shown even where its code is missing or fails.
- Models defined in the file see its plugins. A model file it uses lists its own.
- **In the app:** right-click the diagram, **Add plugin…**, and choose the folder. What it offers is then under **Add block › Plugins**. Save the model first.
- **In Python:** `m.add_plugin("springs", name="sp")`, then `m.add_model("stiff", model="sp.damped")` `m.add_block("coil", "sp.coil")` and `m.add_view("sp.picture", {"x": "coil.x"})`.
- **What it offers:** `simsandbox describe springs`, or `plugins` in a model's `check` report.

Changing a plugin's model or a block's code changes the hash of the models that use it, so a saved run says so. Changing a description does not.

### What its code can do

It is given numbers and gives numbers: no files, network, clock or randomness of the system, so opening a stranger's model is safe and a run gives the same bits on every machine. It can still take long or ask for much memory, so both are limited:

| Limit | Default | Change it |
| --- | --- | --- |
| Time of one call | 10 s headless; in the app as long as it needs, with **Stop the plugin** beside a step that runs long | `--plugin-time SECONDS` (0: no limit), or `SIMSANDBOX_PLUGIN_TIME` |
| Time of one picture of a view, in the app | 0.2 s, since the window waits for it; **Draw again** asks once more | |
| Memory of one block or view | 256 MB | `--plugin-memory MB`, or `SIMSANDBOX_PLUGIN_MEMORY` |

- Reaching a limit fails the step, or the picture, with a reason; it never changes a result.
- The app's window stops a call that keeps it waiting for more than 5 s, for example while an edit is applied.
- A block's speed and accuracy labels are its author's words, and the labels' hover text says so. `quantitative` counts only if the plugin has a test that uses the block and says where the expected values come from; else `check` warns and the block counts as qualitative.

## Making one

```text
springs/
  plugin.json
  damped.ssbx.json
  tests/free.ssbx.json
```

`plugin.json` is the manifest ([schema](../../crates/simsandbox-file/plugin.schema.json), also `simsandbox schema plugin`):

```json
{
  "format": 1,
  "name": "springs",
  "version": "1.0.0",
  "summary": "Springs with dampers.",
  "license": "MIT",
  "models": {"damped": "damped.ssbx.json"},
  "tests": [
    {
      "model": "tests/free.ssbx.json",
      "source": "Exact solution of the damped oscillator",
      "expect": [{"signal": "spring/mass.x", "t": 1.0, "value": -0.25807026, "tolerance": 1e-8}]
    }
  ]
}
```

- **Models** are ordinary model files. What a user can set, wire and read is what the model declares: its `params`, inputs and `outputs`. Leave out `run.dt` so that a wired use takes its user's step.
- **Tests** run a model file of the package and compare its outputs with values known from elsewhere. `t` is a time of the run, its last if absent. `source` says where the values come from.
- `simsandbox plugin test springs` (Python: `test_plugin("springs")`) checks every model and runs every test; exit status 1 if one fails.
- To open a test in the app when it uses files above its own folder, put `simsandbox.project.json` (`{"format": 1}`) in the package.

## Writing a block

Three examples are in [`examples/plugins`](../../examples/plugins), with [the script that builds them](../../examples/plugins/build.sh): a spring in C (`spring`), a random walk in Rust (`wander`), and SGP4, existing C++ code unchanged (`satellite`).

The manifest says where the code is and what each block is:

```json
"code": {"wasm": "spring.wasm", "contract": 1},
"blocks": {
  "spring": {
    "summary": "A mass on a spring, pushed by an input.",
    "inputs": [{"name": "push", "unit": "m/s^2"}],
    "outputs": [{"name": "x", "unit": "m"}],
    "states": ["x", "v"],
    "params": [
      {"name": "k", "unit": "1/s^2", "default": 4, "range": [0, 20]},
      {"name": "c", "unit": "1/s", "default": 0.3, "range": [0, 5]},
      {"name": "x0", "unit": "m", "default": 1, "range": [-2, 2], "role": "start"}
    ]
  }
}
```

The code reads and writes the lists in that order. `simsandbox plugin header` prints `simsandbox_plugin.h`, and `simsandbox plugin header rust` the file for Rust; each says how to compile:

```c
#include "simsandbox_plugin.h"

SIMSANDBOX_BLOCK(spring)
void spring_init(const call *c)    { c->x[0] = c->p[2]; c->x[1] = 0; }
void spring_rhs(const call *c)     { c->dx[0] = c->x[1];
                                     c->dx[1] = c->u[0] - c->p[0]*c->x[0] - c->p[1]*c->x[1]; }
void spring_outputs(const call *c) { c->y[0] = c->x[0]; }
```

| It declares | Kind | Functions |
| --- | --- | --- |
| `states`, no `method` | Equations: SimSandbox integrates them, together with the equations they are wired to | `init`, `rhs`, `outputs` |
| `states` and a `method` | Steps itself | `init`, `step`, `outputs` |
| no `states` | A formula | `outputs` |

- **`method`** is `{"name", "speed", "accuracy"}`: `realtime`, `responsive` or `batch`; `qualitative` or `quantitative`.
- **`"reads_time": false`** says of a formula that its outputs do not depend on the time. A model with nothing else in time is then evaluated once, not run. Left out, the block is taken to read it ([ADR 0124](../decisions/0124-formulas-of-time-run-in-time.md)).
- **An output that uses an input at the same instant** lists it: `"reads": ["push"]`. The kernel orders such blocks and solves loops through them.
- **`size`** makes a port several numbers: `[3]` for a vector, `[64, 64]` for a grid, the first axis varying fastest. A state may be `{"name": "q", "size": 4}`.
- **Failing:** `simsandbox_fail(c, "the reason")`, then return.
- **Random numbers:** `simsandbox_unit(c, id, purpose)` in `step`; the same in every run and after a rewind.
- **Keep nothing between calls** in variables of your own: a rewind would not undo it. Code that cannot give up its state says `"memory": "saved"` and names its `method`; its whole memory is then saved with each snapshot, at least 64 KB each time.
- **More numbers than fit** (1024 with the call itself): define `SIMSANDBOX_ROOM` before the header.

`plugin test` also repeats 20 steps of every block in a fresh copy, to find one that remembers more than it says, and changes each input, to find an output that reads it without listing it. `check` does the same for the blocks a model uses. Both see only what happens in those steps.

## Writing a view

A view is one more entry in the manifest and one function. The spring's is `coil` in [`spring.c`](../../examples/plugins/spring/spring.c); `satellite` has a globe turned by dragging, `wander` one in Rust.

```json
"views": {
  "ball": {
    "summary": "Where the ball is.",
    "slots": [{"name": "x", "unit": "m"}],
    "style": [{"name": "size", "default": 8, "range": [2, 30]}]
  }
}
```

```c
SIMSANDBOX_VIEW(ball)
void ball_draw(const call *c) {
  const view *v = c->view;
  const double *x = simsandbox_signal(c, 0, 0);   /* slot 0, its first signal: v->n samples */
  colour red = {0.9, 0.3, 0.2, 1};
  simsandbox_disc(c, red, v->width / 2 + 100 * x[v->n - 1], v->height / 2, c->p[0]);
}
```

- **Drawn with** `simsandbox_line`, `simsandbox_fill` (convex shapes), `simsandbox_disc`, `simsandbox_text` and `simsandbox_number`, later ones over earlier ones. Lengths are in points, y down.
- **Slots** take one signal each, or a list with `"many": true`; `"optional": true` lets one stay empty. **With a `unit`, signals are converted to it** and others are refused. Without one, they come as they are.
- **Samples** are those recorded, oldest first, at most 8,192 of them, evenly spaced. A value may be NaN.
- **`style`** holds settings a user may change, in `c->p`.
- **In space:** `"camera": true`, and a point lies at `v->right`·p, `v->up`·p on screen, `v->toward`·p nearer. SimSandbox turns and zooms it, and saves how.
- Use `v->text` for text and lines, which is readable on light and dark.
- **Keep nothing between pictures.** `plugin test` draws each view with made-up signals, twice, and compares.

## What plugins cannot do yet

Tables and populations, fields in views, sizes chosen in the model, events, Jacobians, views that send input ([ADR 0123](../decisions/0123-plugin-manifest-and-contract.md#13-left-out-of-contract-1)).

The example of a plugin with models only is [`crates/simsandbox-session/tests/plugins`](../../crates/simsandbox-session/tests/plugins), with a model that uses it.
