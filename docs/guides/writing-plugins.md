# Writing a plugin

A plugin adds blocks, views and models to SimSandbox without rebuilding it. It is a folder with a manifest, `plugin.json`, which says what the plugin offers, and a WebAssembly module, which computes it, or a program, such as one [in Python](#a-plugin-in-python) or [in C](#a-program-in-c-or-c). This guide is for its author; [using one](plugins.md) is a guide of its own.

**First ask whether you need code.** Typed equations and model files do most things and are easier to read. A plugin is for code that exists already, for methods equations cannot state (an iteration, a table lookup, a search) and for pictures. A plugin may also hold [models only](#models-in-a-plugin), with no code.

## 1. Start

You need the `simsandbox` command and a compiler that makes WebAssembly.

| Language | Compiler |
| --- | --- |
| C, C++ | Any system: `python -m pip install ziglang`, then `python -m ziglang cc` (C++: `python -m ziglang c++`). Or a clang with a C library for WebAssembly; on Ubuntu, `apt install clang lld wasi-libc libclang-rt-18-dev-wasm32` |
| Rust | `rustup target add wasm32-unknown-unknown` |

Make a plugin that works, and test it:

```sh
simsandbox plugin new heater          # or: simsandbox plugin new heater rust
simsandbox plugin test heater
```

It holds a body that cools: a block, a view and a test. `README.md` in it lists its files. Look at it with `simsandbox render heater/tests/cooling.ssbx.json --out look.png`, or open that model in the app.

Python: `simsandbox.new_plugin("heater")`, `simsandbox.test_plugin("heater")`.

**In Python** it is `simsandbox plugin new heater python`, with no compiler, and the rest is in [A plugin in Python](#a-plugin-in-python).

**Which?** Take WebAssembly if the code can be compiled to it: it runs for everyone as it is, gives the same bits everywhere and needs no permission. Take a program for code that needs Python, its libraries, threads, a graphics card or a licence; each user must install that and allow the plugin.

## 2. Change it

Work in small steps: change, build, test.

1. In `plugin.json`, name the block and list its inputs, outputs, states and parameters.
2. In the code, write its functions. **They are named after the block**: `cooling_rhs` belongs to `cooling`. Rename both together.
3. Build, in the plugin's folder:

   ```sh
   # C with zig, on any system
   python -m ziglang cc --target=wasm32-wasi -O2 -s -mexec-model=reactor cooling.c -o cooling.wasm
   # C with clang
   clang --target=wasm32-wasi -O2 -s -mexec-model=reactor -Wl,--stack-first cooling.c -o cooling.wasm
   # Rust
   rustc --edition 2021 -O -C strip=symbols --crate-type cdylib --target wasm32-unknown-unknown cooling.rs -o cooling.wasm
   ```

   C++ takes `ziglang c++` or `clang++` and `-fno-exceptions`. Rust with crates: a Cargo package with `crate-type = ["cdylib"]`, built with `cargo build --release --target wasm32-unknown-unknown`, its `.wasm` copied into the folder.
4. `simsandbox plugin test .`, and correct the test in `tests/` with it ([tests](#tests)).

A change of `plugin.json` alone needs no build. SimSandbox runs the `.wasm`, not the source: **if a change of the code does nothing, it was not built.** Files may be renamed; `code.wasm` in the manifest names the module. The names `cooling` in the folder, and its `README.md`, are the example's: change them to yours.

## Blocks

```json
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

```c
#include "simsandbox_plugin.h"

SIMSANDBOX_BLOCK(spring)
void spring_init(const call *c)    { c->x[0] = c->p[2]; c->x[1] = 0; }
void spring_rhs(const call *c)     { c->dx[0] = c->x[1];
                                     c->dx[1] = c->u[0] - c->p[0]*c->x[0] - c->p[1]*c->x[1]; }
void spring_outputs(const call *c) { c->y[0] = c->x[0]; }
```

In Rust it is the same with other spelling; `cooling.rs`, which `plugin new … rust` writes, shows each. Every function gets one thing, the call `c`. **Its lists are in the manifest's order:**

| In C | In Rust | What | Written by |
| --- | --- | --- | --- |
| `c->t` | `c.t` | The time, s | |
| `c->p` | `c.p()` | Parameters | |
| `c->u` | `c.u()` | Inputs. **Not known in `init`**, where they read as NaN: start from a parameter with `"role": "start"` | |
| `c->x` | `c.x()` | States; all 0 when `init` is called | `init`, `step` |
| `c->dx` | `c.dx()` | The states' rates, per second | `rhs` |
| `c->y` | `c.y()` | Outputs | `outputs` |
| `c->dt`, `c->step` | `c.dt`, `c.step` | How far to step, and the steps before this one | in `step` only |

### Which kind of block

| It declares | Kind | Functions |
| --- | --- | --- |
| `states`, no `method` | **Equations.** SimSandbox integrates them, together with the equations they are wired to. Choose this if you can write the rates | `init`, `rhs`, `outputs` |
| `states` and a `method` | **Steps itself**, from `t` to `t + dt`: a solver, a rule, a random process | `init`, `step`, `outputs` |
| no `states` | **A formula** of its inputs, parameters and the time | `outputs` |

A model shows how far to trust each block ([labels](headless.md)). Equations and formulas need nothing for it. A `method` is `{"name": "leapfrog", "speed": "realtime", "accuracy": "quantitative"}`; `speed` is `realtime`, `responsive` or `batch`, `accuracy` is `qualitative` or `quantitative`, which counts only with a [test](#tests).

### What each entry may say

- **Every input, output and parameter:** `name`, `unit` (left out: a plain number) and `description`. The code gets numbers in exactly these units; SimSandbox checks the wires. `simsandbox describe units` lists the units. Temperatures are in K; convert where you show them.
- **Outputs:** if `outputs` uses an input, say which: `"reads": ["push"]`. SimSandbox needs it to order the blocks. States already hold what earlier inputs did, so an output of states alone reads none.
- **Several numbers:** `"size": [3]` on an input or output, `[64, 64]` for a grid, the first axis varying fastest; `{"name": "q", "size": 4}` for states. They take that many places in the list, in order.
- **Parameters:** `default` and `range` (the slider's; any value is accepted) are needed. `"role": "start"` marks a starting value, `"input": true` one that a wire may feed.
- **A formula that does not depend on the time:** `"reads_time": false` on the block. A model of nothing else is then worked out once, not run.

The whole list, for an editor or an agent: `simsandbox schema plugin`.

### Wiring it in a model

Every input must be wired, or the model does not run. An input that users will mostly leave alone is better a parameter with `"input": true`: it has a value, and may be wired.

```json
"blocks": [
  {"name": "push", "type": "input.value", "settings": {"unit": "m/s^2"}, "params": {"y": 0}},
  {"name": "thrust", "type": "eq.equations", "equations": [
    "grid i = 2", "param ax [m/s^2] = 0", "param ay [m/s^2] = 0.1", "thrust = ax*(1 - i) + ay*i"]},
  {"name": "spring", "type": "own.spring"},
  {"name": "satellite", "type": "own.two_body"}
],
"connections": [
  {"from": "push.y", "to": "spring.push"},
  {"from": "thrust.thrust", "to": "satellite.thrust"}
]
```

- One number comes from an `input.value` or a typed equation, `"push = 0.1*sin(t)"`.
- **An input with `"size": [2]` takes one wire that carries 2 numbers**, here from an array over an axis of 2 cells; its numbers cannot be wired one by one. In typed equations, `input r[i] [m]` takes such a wire and `at(r, 0)` is its first number. If users have the numbers apart, declare inputs apart.
- In views and tests, one number of several is `satellite.position[0]`.

All about models: `simsandbox schema` and `simsandbox describe eq.equations`; every type, `simsandbox describe`.

### What the code must keep to

- **Keep nothing between calls** in variables of your own, except constants set up once. SimSandbox saves the states and nothing else; rewinding, restarting and trying a step twice would not undo your variable. What must be remembered is a state.
- `rhs` and `outputs` are called any number of times a step, at times between steps too. They only compute.
- **Failing:** `simsandbox_fail(c, "the reason")` (Rust: `c.fail(c"the reason")`), then return. The run stops and shows the reason, a text that must outlive the function: a literal, or a `static` buffer you wrote it into. Refuse values the code cannot take; do not return a wrong number.
- **Random numbers:** `simsandbox_unit(c, id, purpose)` (Rust: `c.unit(id, purpose)`), from 0 to 1, in `step` only. The same step gives the same number each time, so give each draw of a step its own `id` or `purpose`.
- **No files, clock, network or randomness of the system.** A module that asks for them is refused, naming what it asks for. What code prints goes nowhere.
- Up to about 1,000 numbers in all lists together; for more, `#define SIMSANDBOX_ROOM 20000` before the header is included (Rust: `ROOM` in `simsandbox_plugin.rs`).

## Code that exists

A few functions of your own between SimSandbox's lists and the code's types are usually enough, and the code stays as it is. Say `theirs.c` has `static double T[20]`, `start(T0)` and `int advance(dt, room)`. Copy it into the plugin's folder, and beside it:

```c
#include "simsandbox_plugin.h"
#include "theirs.c"                  /* the file itself, so its variables are in reach */

static void load(const call *c) { for (int i = 0; i < 20; i++) T[i] = c->x[i]; }
static void save(const call *c) { for (int i = 0; i < 20; i++) c->x[i] = T[i]; }

SIMSANDBOX_BLOCK(heat)               /* "states": [{"name": "T", "size": 20}], and a "method" */
void heat_init(const call *c)    { start(c->p[0]); save(c); }
void heat_step(const call *c) {
  load(c);
  if (advance(c->dt, c->u[0]) != 0) { simsandbox_fail(c, "the step is too long"); return; }
  save(c);
}
void heat_outputs(const call *c) { c->y[0] = c->x[19]; }
```

[`satellite.cpp`](../../examples/plugins/satellite/satellite.cpp) does it for the satellite code SGP4 in a dozen lines.

- **Several files:** compile them in the same command, `… mine.cpp theirs.cpp -o mine.wasm`, or include them as above.
- **It steps itself:** a `method`, and its variables as states, copied in before and out after each step, as above.
- **Its variables are too many or too deep to copy:** `"memory": "saved"` beside its `method`. Prefer states where you can: with a saved memory, a run cannot start from the end of another (`start-from`). Its whole memory is then saved with each snapshot, so give it the least that works: with zig, `-Wl,-z,stack-size=65536` in place of 16 MB. List at least one state, such as its time.
- **It reads a file:** build the numbers in, as an array or as parameters.
- **It prints:** nothing to do. **It calls `exit`:** the run stops with an error.
- **It throws exceptions:** it does not build with `-fno-exceptions`; replace them with `simsandbox_fail`.
- **It needs threads, a graphics card or a licence server**, or is written in Python or Julia: it cannot be a WebAssembly plugin. It runs beside SimSandbox as a program: [C and C++](#a-program-in-c-or-c), [Python](#a-plugin-in-python), [others](#another-language).
- Put its licence in the folder and name it in `license`.

## A plugin in Python

```sh
simsandbox plugin new heater python
cd heater
simsandbox plugin allow . --while-changing   # --program PATH for the Python of an environment
simsandbox plugin test .
```

Any program can be a plugin's code; Python has a helper, `simsandbox_plugin.py`, which `plugin new` puts in the folder (`simsandbox plugin header python` prints it). The manifest names the program in place of a module:

```json
"code": {
  "process": {
    "program": "python3",
    "args": ["heat.py"],
    "needs": "Python 3.10 or later with numpy",
    "seconds_per_call": 60
  },
  "contract": 1
}
```

- `program` is a name that is looked up on each user's machine, or a file in the package with a `/`, `./solver` or `bin/solver`. `args` that are files of the package are given in full. `needs` is what a user is told to install. `seconds_per_call`, 10 if absent, is for code that is slow.
- **Each block says `"exactness"`:** `"here"` if the same call gives the same bits again on the same machine, as most code does; `"approximate"` if not, as with threads that add in any order or a graphics card.
- Everything else of a block is [as above](#blocks): its kind, ports, states, parameters and `method`. Views stay WebAssembly, and cannot be in the same package.

```python
from simsandbox_plugin import run      # first
import numpy as np

def heat_init(c):
    c.x[:] = c.p[0]

def heat_step(c):
    c.x[1:-1] += c.dt * c.p[1] * np.diff(c.x, 2)

def heat_outputs(c):
    c.y[:] = c.x

run()                                  # last
```

- `c.t`, `c.p`, `c.u`, `c.x`, `c.dx`, `c.y`, `c.dt` and `c.step` are what the [table](#blocks) says: numpy arrays if numpy is installed, else Python's own. **Write into them**, `c.x[:] = …`; `c.fail("why")` stops the run with that reason, and so does an exception, with its line.
- `c.unit(id, purpose)`, `c.below(id, purpose, n)` and `c.normal(id, purpose)` are random numbers, in `step` only. Python's own and numpy's are not put back by a rewind.
- **Keep nothing between calls** but what never changes, made once before `run()`: a mesh, a factorised matrix, a library loaded. SimSandbox keeps the program running, and lends it to one block after another. For a code that keeps more, see [below](#a-code-that-keeps-more).
- **Print what you like.** The app shows it under **Printed**; elsewhere it is shown if the program crashes.
- **Files:** it starts in an empty folder that is removed afterwards. Its own files are in `os.environ["SIMSANDBOX_PACKAGE"]`. Do not write there: the plugin is allowed by what that folder holds. A model passes numbers only, no names of files.
- **Speed:** a call costs about 20 µs beside the work itself, and equations solved by SimSandbox take several calls a step.

[`rod`](../../examples/plugins/rod/rod.py) is a whole one, with a solver of its own.

### A code that keeps more

SimSandbox takes a run back to earlier times, so it must be able to take your code back. If its state is the numbers in `c.x`, there is nothing to do. If it keeps more, such as a solver with its own fields and history, say so beside the block's `method`:

| The code | In `plugin.json` | It costs |
| --- | --- | --- |
| can hand over all it keeps | `"memory": "saved"`, and two more functions | what it hands over is kept, every ten steps unless the model says otherwise |
| cannot | `"memory": "replayed"` | going back takes as long as getting there did: the program is started again and given the same calls |

```python
import pickle

def heat_save():
    return pickle.dumps((mesh, fields))    # bytes: everything that changed since init

def heat_restore(data):
    global mesh, fields
    mesh, fields = pickle.loads(data)
```

- **Every block then has a program of its own,** started afresh by `init`. `restore` is always called after `init`, and may be called at any time after.
- **List one state at least,** such as a clock, `c.x[0] += c.dt`: a block without states is evaluated, not stepped.
- **For `replayed`, the same calls must do the same.** What reads a clock or draws its own random numbers does not; use `c.unit` and the like. With `"exactness": "here"` a different answer stops the run. With `"approximate"` it goes on from about there.
- `plugin test` starts the program again and tells you if something was left out.

### A program in C or C++

For code that uses threads, a library of the machine, exceptions or a graphics card. The source is written [as for WebAssembly](#blocks), with one line more at its end, which names every block by its kind:

```c
SIMSANDBOX_MAIN(SIMSANDBOX_EQUATIONS(cooling), SIMSANDBOX_STEPS(heat))
```

| In `plugin.json` | In the line |
| --- | --- |
| `states`, no `method` | `SIMSANDBOX_EQUATIONS(name)` |
| `states` and a `method` | `SIMSANDBOX_STEPS(name)` |
| the same with `"memory": "saved"` | `SIMSANDBOX_SAVED(name)` |
| no `states` | `SIMSANDBOX_FORMULA(name)` |

1. Start from `simsandbox plugin new heater`, and add the line to `cooling.c`.
2. In `plugin.json`, put this in place of `"code"`, give each block its `"exactness"`, and take out `"views"`, which a program cannot have (and what shows them in `tests/`):

   ```json
   "code": {"process": {"program": "./heater", "needs": "a C compiler: cc -O2 cooling.c -o heater"}, "contract": 1}
   ```
3. Build it with any compiler, then allow and test it:

   ```sh
   cc -O2 cooling.c -o heater -lm           # C++: c++ -O2 …; Windows: cl /O2 cooling.c /Fe:heater.exe
   simsandbox plugin allow . --while-changing
   simsandbox plugin test .
   ```

- **The program runs only on the kind of system it was built on.** Give the source away with it, and say in `needs` how to build it. On Windows, `./heater` finds `heater.exe`. Saved runs name the model as changed after it is built anew, since the program is part of it.
- The same source still builds to WebAssembly, where the line is nothing.
- **Several source files:** the line goes in one of them.
- **A code that keeps more** hands it over piece by piece, and takes the same pieces back in the same order:

  ```c
  void heat_save(const call *c)    { simsandbox_keep(c, field, sizeof field); }
  void heat_restore(const call *c) { simsandbox_take(c, field, sizeof field); }
  ```

### Another language

The program reads its standard input and writes its standard output; what it prints goes to its standard error.

1. It reads one line of JSON: `{"simsandbox": 1, "block": "heat", "sizes": {"p": 2, "u": 0, "x": 50, "y": 50}}`.
2. It writes one: `{"simsandbox": 1, "functions": ["init", "step", "outputs"], "runs": {"numpy": "2.5.3"}}`. `runs` names what its numbers may depend on.
3. Then, until its input ends, when it exits, it reads a call and writes an answer. All is little-endian, without gaps:

| | Call | Answer |
| --- | --- | --- |
| 4 bytes, whole number | 1 `init`, 2 `rhs`, 3 `step`, 4 `outputs`, 5 `save`, 6 `restore` | 0 done, 1 failed |
| 4 bytes | 0 | 0 |
| 8 bytes, whole number | how many bytes follow | how many bytes follow |
| then | `t`, `dt` (8-byte numbers), the step and the random stream (8-byte whole numbers), then the lists `p`, `u`, `x` (8-byte numbers) | `init`: `x`. `rhs`: `dx`. `step`: `x`, then `y` at the end of the step. `outputs`: `y`. Failed: the reason, in UTF-8 |
| `save`, `restore` | `save`: nothing. `restore`: the bytes it gave | `save`: any bytes, up to 1 GB. `restore`: nothing |

## Views

A view draws recorded signals. It is one entry and one function, `NAME_draw`, called whenever its picture may change:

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

A model shows it with `"controls": {"views": [{"type": "own.ball", "bind": {"x": "body.x"}, "style": {"size": 12}}]}`.

- **The area** is `v->width` by `v->height` points, from its top left corner, y down. It is wide or narrow as the user likes, so scale to it.
- **Samples:** `v->n` of them, oldest first, at the times `v->t`. The last, `[v->n - 1]`, is now. There is at least one, and at most 8,192, evenly spaced. A value may be NaN.
- **Slots** take one signal each, or a list with `"many": true` (`v->counts[slot]` says how many); `"optional": true` lets one stay empty. **With a `unit`, signals are converted to it** and others are refused. Without one, they come as they are.
- **`style`** holds settings a user may change, in `c->p`.
- **Drawn with** the functions below, later ones over earlier ones. A colour is red, green, blue and opacity, 0 to 1. Use `v->text` for text and lines, which is readable on light and dark.

| In C | In Rust |
| --- | --- |
| `simsandbox_line(c, colour, width, n, xy)`, `xy` holding x and y of each point in turn | `v.line(colour, width, &points)` |
| `simsandbox_fill(c, colour, n, xy)`, a convex shape; cut others into triangles | `v.fill(colour, &corners)` |
| `simsandbox_disc(c, colour, x, y, radius)` | `v.disc(colour, x, y, radius)` |
| `simsandbox_text(c, colour, x, y, height, SIMSANDBOX_START, "text")`, centred on its `y`; also `_CENTRE`, `_END` | `v.text(colour, x, y, height, At::Start, &text)` |
| `simsandbox_number(c, colour, x, y, height, SIMSANDBOX_START, value, decimals)` | `format!` and `v.text` |

- **Text** is usually 13 points high, and about half its height wide for each character; there is no way to measure it. For a number and its unit in C, use `SIMSANDBOX_END` for the one and `SIMSANDBOX_START` for the other at the same `x`.
- **In space:** with `"camera": true` the user turns and zooms it. A point `p` lies `v->right`·p to the right, `v->up`·p up and `v->toward`·p nearer; multiply lengths by `v->zoom`.
- **Keep nothing between pictures**, and take less than 0.2 s for each: the app stops a view that takes longer.

## Models in a plugin

`"models": {"damped": "damped.ssbx.json"}` offers model files of the folder; a user writes `"model": "sp.damped"`.

```json
{
  "format": 1,
  "plugins": {"own": "."},
  "params": {"r0": {"value": 7e6, "unit": "m"}},
  "blocks": [{"name": "sat", "type": "own.kepler", "params": {"a": "r0"}}],
  "outputs": [{"name": "position", "from": "sat.position"}]
}
```

- What a user can set and wire is what the model declares: its `params`, its `input.value` blocks and its `outputs`. A view shows a signal inside it by its path, `"up/sat.position[0]"` for a use named `up`.
- A model that uses the plugin's own blocks lists the plugin it is in: `"plugins": {"own": "."}`, or `".."` from a folder in it.
- **Its step:** a use with wires takes its user's step if the model has no `run.dt`. A use without wires always runs at its own, 0.01 s if it names none. So write `run.dt` if the model can stand alone and 0.01 s does not suit it: an orbit of hours at 0.01 s takes minutes.

## Tests

```json
"tests": [
  {
    "model": "tests/free.ssbx.json",
    "source": "Exact solution of the undamped spring, x = cos(2 t)",
    "expect": [{"signal": "spring.x", "t": 1, "value": -0.4161468365, "tolerance": 1e-8}]
  }
]
```

- A test runs a model file of the plugin and compares its outputs with values **known from elsewhere**: an exact solution, a paper, the original program. `source` says where from. Values copied from the plugin's own run prove nothing. `tolerance` is yours to choose and to justify: no tighter than the method, no looser than you would tell a user.
- `signal` is `BLOCK.OUTPUT` with the block's name in that model, `[0]` after it for one of several. `t` is a time the run has, a multiple of its `dt`; left out, its last.
- The model lists the plugin as `"plugins": {"own": ".."}`. `simsandbox.project.json` in the plugin's folder lets the app open it.

`simsandbox plugin test FOLDER` (exit status 1 if anything fails) also:

- repeats steps of every block in a fresh copy, to find one that remembers more than its states;
- changes each input, to find an output that uses it without `reads`, and the time, if `reads_time` is `false`;
- draws every view with made-up signals, twice;
- checks every model it offers.

It sees only what happens in those few steps, with the default parameters.

## When it does not work

| It says | Do this |
| --- | --- |
| the module has no function 'spring_rhs' | The block's name in `plugin.json` and the code differ, `SIMSANDBOX_BLOCK(spring)` (Rust: `#[no_mangle]`) is missing, or the module was not built again |
| the module has no function 'simsandbox_memory' | The code does not include `simsandbox_plugin.h` (Rust: `mod simsandbox_plugin;`) |
| the module asks for 'clock_time_get' (or another name) | The code reads a clock, a file or random numbers of the system. Remove that code; `c->t` is the time |
| its init leaves a state NaN | `init` uses an input. Start from a parameter |
| input 'spring.push' is not connected | [Wire it](#wiring-it-in-a-model), from an `input.value` if it is just a number |
| shape mismatch: cannot connect scalar to vector 2 | The wire must carry as many numbers as the input's `size`: [how](#wiring-it-in-a-model) |
| no signal '…'; ignored | A view names a signal that is not there: `BLOCK.OUTPUT`, `[0]` for one of several, `USE/BLOCK.OUTPUT` inside a used model |
| it remembers more than its states | A variable outside the functions changes. Make it a state, or say [`memory`](#a-code-that-keeps-more) |
| gave other numbers than the first time it was given the same calls | It is not the same each time it runs: threads, a clock, random numbers of its own. Remove that, or say `"exactness": "approximate"` |
| its output y changes at once with its input u | Add `"reads": ["u"]` to `y` |
| wasm trap: out of bounds memory access | An index past a list's end, or a large array inside a function: make it `static const`, or give `-Wl,-z,stack-size=1000000` |
| wasm trap: … unreachable | The code gave up: a failed check, `abort`, a Rust panic such as an index past the end |
| stopped: one call took more than 10 s | A loop without end, or a step that needs `--plugin-time SECONDS` |
| the module has less room than its … bytes | `#define SIMSANDBOX_ROOM` as it says |
| does not start: Exec format error (or: not a valid application) | The program was built on another kind of system. Build it here |
| … is not allowed to run here | Its code is a program: `simsandbox plugin allow FOLDER`, with `--while-changing` for your own |
| … needs …: 'python3' is not found here | Install it, or name it with `plugin allow FOLDER --program PATH` |
| answered what is no answer | The program writes to its standard output beside the helper: import `simsandbox_plugin` before anything that prints |
| counts as qualitative | No test runs the block; see [tests](#tests) |

To see a value while you work, make it an output for a while: what a module prints goes nowhere, and what a program prints is shown only with a failure.

## Sharing it

Give the folder away as it is. A user puts it beside their model and lists it ([using one](plugins.md#using-one)); there is nothing to build or install, and it runs the same on every system. One whose code is a program runs where its user has installed what it `needs` and [allowed it](plugins.md#plugins-that-run-a-program). Raise `version` when results change.

## What plugins cannot do yet

Tables and populations, fields in views, sizes chosen in the model, events, Jacobians, views that send input ([ADR 0123](../decisions/0123-plugin-manifest-and-contract.md#13-left-out-of-contract-1)).
