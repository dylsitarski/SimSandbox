# 0126 — Plugins that run a program: allowed by their contents, spoken to over pipes

- **Status:** Accepted (owner, 2027-01-01, with every recommendation under [the choices](#choices-for-the-owner)); steps 1 to 3 and the C and C++ `main` of step 4 built 2027-01-01 ([as built](#as-built)); left: the guide tried by someone with an existing Python code
- **Date:** 2026-12-31
- **Builds on:** [ADR 0122](0122-plugins-packages-webassembly-processes.md) point 3, [ADR 0123](0123-plugin-manifest-and-contract.md) point 12
- **Amends:** [ADR 0082](0082-exactness-is-labelled.md) point 3 (what a run file keeps of a run that is not exact) and ADR 0123 points 5 and 9 (memory and limits, for programs only)

## Context

A code that needs Python, Julia, threads, a graphics card or a licence cannot be a WebAssembly plugin. ADR 0122 decided that it runs as a process of its own, of a package the user allowed on that machine, and that no model starts one by itself. ADR 0123 fixed its manifest and left the rest to this ADR: how a program is found, allowed, spoken to, stopped and rewound, and what its results promise.

What the code gives today:

- **A plugin travels with its model.** Each project holds its own copy, so a stranger's model arrives with its plugin's program beside it. The permission therefore has to be about *which program*, not *which folder*.
- **Loading a model runs its blocks' `init`**, and the app loads the model again at every edit ([ADR 0125](0125-edits-are-kept-the-run-follows.md)). A program must not start then.
- **The kernel can already save what a block keeps beside its states** (`Memory`), and a block that cannot be put back fails at its next step with a reason.
- **Exactness levels are not built.** ADR 0082 leaves them until the first block that is not exact, which this is.
- **Run files hold inputs, not results,** so a replay has nothing to compare with.

### Measured

One exchange with a Python 3.13 process over pipes, for a block of 5 parameters, 1 input, 4 states and 2 outputs; Linux, 4 cores, 2026-12-31. Median, with the range over 5 repeats (9 for starting).

| | Time |
| --- | --- |
| Exchange, plain Python | 16 µs (9–18) |
| Exchange, values as numpy arrays | 22 µs (20–22) |
| … with a watching thread that can stop it | 23 µs (21–24) |
| Four processes at once, each | 5–6 µs |
| 32,768 values there and back | 0.07 ms |
| 524,288 values there and back | 5.7 ms |
| Starting Python | 11 ms |
| Starting Python with numpy | 71 ms, 28 MB of memory |

- **At 1000 steps a second an exchange takes about 2% of real time.** Fine live for a few blocks; equations solved with four evaluations a step cost four exchanges.
- **Starting costs as much as 3,000 exchanges,** so a study must not start a process for every point.
- Being able to stop a hung program costs nothing that shows.
- The exchange is quicker with all cores busy. Probably most of it is waking a sleeping process, which was not looked into.

## Options considered

**What the user allows**

| Option | Pros | Cons |
| --- | --- | --- |
| A folder | simplest | whatever is put there later runs too |
| A name and version, or a signature | one answer for every copy | anyone can write a name; signing needs a place that vouches, which does not exist |
| **The package's contents, by their hash** | exactly what was looked at runs, in any project; a changed copy asks again | an author changes files all day: needs a way out for one's own package |

**How the two speak**

| Option | Pros | Cons |
| --- | --- | --- |
| JSON lines | readable; any language | slow for arrays; every number written out and read |
| **Frames of plain numbers over the program's own input and output** | no library needed on either side; no port or address; the end of one is seen by the other | copies; a helper must keep `print` out of the way |
| gRPC or ZeroMQ | tools for many languages | a dependency for every author; serves many machines, which is not asked for |
| Shared memory | large grids without copies | different on each system, needs `unsafe` code; the small block gains little |

## Decision

### 1. The manifest names a program

```json
"code": {
  "process": {
    "program": "python3",
    "args": ["heat.py"],
    "needs": "Python 3.10 or later with numpy"
  },
  "contract": 1
}
```

- `program` is a bare name, looked up on the user's machine, or a file in the package. A full path is refused: it would name something on the author's machine.
- `args` are fixed texts. An argument that is a file of the package is given in full.
- `needs` is shown where the program is missing.
- The rest of the manifest is as ADR 0123 says, but for `exactness` (point 6), `memory` (point 5) and no `views`, which stay WebAssembly only.

### 2. Allowed once, by its contents

- **What is allowed** is the hash of every file in the package together with the program found for it, whose full path is noted. The same contents are then allowed in any project; any change asks again. A package holding a link that leads outside is refused.
- **Who allows:** the user, never a file. A model, a manifest or a project marker cannot.
  - Command line: `simsandbox plugin allow FOLDER [--program PATH]`, `plugin allowed` to list, `plugin disallow`. `--program` chooses, say, the Python of an environment.
  - For one command: `--allow-program FOLDER`, and `allow_program=[…]` in Python.
  - App: opening the model shows a strip naming the package, the program and what allowing means, with **Allow** and **Look at its files**. The model is open and editable meanwhile.
- **For a package you are writing:** `plugin allow FOLDER --while-changing` allows that folder whatever it holds. `plugin allowed` marks it so.
- The answers are kept in one file in the user's settings folder, read by the app, the command line and Python alike, and never beside a model.
- **Allowing is trusting,** as installing a program is, and every question says so: the program runs as the user, with their files and network.
- **A model hands a program numbers only:** parameters, inputs and states. It cannot pass text, a path or an argument, so allowing a package once is as safe for a stranger's model as for one's own, unless the program itself does harm with a number. A code's case files, meshes and settings therefore belong in its package.

### 3. A program starts only to compute

- **`check`, `describe`, `explain` and editing never start one.** `run`, `render`, a study, `plugin test` and the app's run do.
- A block whose program is missing or not allowed loads, is shown, wired and checked. Its values are not numbers until it runs. `check` stays ok and lists it under `unavailable`, with the reason and what to do:
  `rod: Heat 1.0 is not allowed to run here: simsandbox plugin allow plugins/heat`.
- Running such a model fails at the start with that text. It never runs without the block.

### 4. The exchange

- One process serves one block at a time. It stays running between calls, and a block that is done hands it on to the next of its type, so a study of a thousand points starts as many processes as it uses cores.
- **Beginning:** SimSandbox sends one line of JSON: the protocol's number, the block and the lengths of its lists. The program answers with one: which functions it has, and the names and versions of what it runs (`{"numpy": "2.5.3"}`).
- **Then frames of numbers,** little-endian and 8 bytes each: which function, then `t`, `dt`, the step, the random stream, and the lists `p`, `u` and `x`, in the manifest's order as in the WebAssembly contract. The answer is `x` or `dx`, and `y`; or a failure with its reason. `init` and `step` bring the outputs along, saving an exchange.
- **The same three kinds of block:** equations, formulas, and a method of its own. Equations are solved with their neighbours, at one exchange per evaluation.
- **What the program prints** is kept apart from the numbers. Its last lines are shown with a failure; the app shows all of it.
- It runs in a fresh temporary folder, removed afterwards, with the user's environment (a licence or an environment's paths are found there) and `SIMSANDBOX_PACKAGE` naming its package. Python is told to write no compiled files into the package.

### 5. State, and rewinding

| The block | Manifest | On rewind |
| --- | --- | --- |
| Keeps nothing between calls but its states | nothing to say | as any block |
| Keeps more, and can hand it over | `"memory": "saved"`, and functions `save` and `restore` | its bytes are saved with each snapshot and given back |
| Keeps more, and cannot | `"memory": "replayed"` | started again and given the same calls up to that instant |

- `replayed` needs no change in the kernel's `Memory`: the calls made are noted beside the run, 8 bytes for each number passed, counted in the recording's budget, and a snapshot says which noted calls and how many. **Going back takes as long as getting there did,** which the app says while it happens, and it can be stopped. Each answer is compared by its hash with the first time's; for a block that is `exact here`, a difference is an error.
- A block that keeps more has a process of its own, started afresh by `init`.
- **When a run goes on after an edit** (ADR 0125) that leaves such a block as it was, its process goes on too: it is handed to the block of the new version, and nothing is run again. A run file saved from there holds the noted calls, as it holds a saved memory.
- `plugin test` repeats steps in a fresh process, as it does for WebAssembly in a fresh copy, and names the first that differs.

### 6. What its results promise

- **The manifest must state `exactness` for each block: `here` or `approximate`.** `exact` cannot be declared: numerical libraries choose their code by processor, and nothing here can show that another machine agrees.
- `plugin test` checks `here` by the bits of the repeated steps.
- This builds ADR 0082's levels: a label beside speed and accuracy on every method, the model's being its least exact block's, shown wherever those labels are.
- **A run file of a model that is not exact also records** its level, the system and processor, the versions the programs reported, and the value of each single-number output at its end. A replay on another machine, or of an approximate model, **says how far it ended from the recorded values.** ADR 0082 asked for a recorded tolerance to judge by; nobody could choose one before seeing the difference, so none is asked for. No machine or user name is recorded.
- **The model's hash** takes the manifest's entry, as for WebAssembly, and every file of the package except its models and tests. What is installed on the machine is not in it; the versions in the run file say what that was.

### 7. Stopping and failing

- The app's stop button and a time limit end the process and what it started. ADR 0123's 10 s for a call is too little for many existing codes, so a manifest may say `"seconds_per_call"`; `--plugin-time` still overrides it. Starting may take 60 s. No limit on memory is promised.
- A program that ends by itself fails the step, with its last lines. Restart starts another.
- When SimSandbox ends, however it ends, the program sees its input close. A helper then exits. A program that ignores this may stay behind if SimSandbox crashed.

### 8. For authors

- **Python:** one file, `simsandbox_plugin.py`, needing only Python itself and copied into the package. Functions are named as in C:

```python
import numpy as np
from simsandbox_plugin import run

def heat_init(c):
    c.x[:] = c.p[0]

def heat_step(c):
    c.x[1:-1] += c.dt * c.p[1] * np.diff(c.x, 2)

def heat_outputs(c):
    c.y[:] = c.x

run()
```

- The lists are numpy arrays if numpy is installed, else Python's own arrays. `c.fail("reason")` fails the block. The helper has the kernel's random draws.
- `simsandbox plugin new FOLDER python` writes a working package.
- The exchange is documented for other languages. C and C++ get a `main` in `simsandbox_plugin.h`, so that one source builds either way.

### 9. Left out

- **Shared memory,** until a grid of half a million values at 6 ms a step is too slow for somebody.
- **Julia's helper,** until a code asks for it (choice 3).
- **FMUs,** which can come later as a package whose program runs one.
- **Other machines and queues.** A program may submit work itself.
- **Confining an allowed program.** Each system does this differently and none completely; promising it would mislead.
- Tables and sizes chosen in the model, as in contract 1.

## Order of building

1. **Running one, headless:** the manifest, allowing, `unavailable`, the exchange, the Python helper, the three kinds of block, and the exactness label.
2. **In the app:** the question, what a program prints, stopping.
3. **Codes that keep more than their states:** `saved` and `replayed`; what run files record.
4. **A template and a guide,** tried on an existing Python code by someone with the guide alone, and the `main` for C and C++.

Tests run on the three systems: a program that hangs, crashes, prints, answers too little or hides state; a package changed after it was allowed; a check that starts nothing; a rewind of each kind.

## As built

**Step 1** (2027-01-01), in `crates/simsandbox-plugins` (`programs.rs` the permission, `process.rs` a program running, `sdk/simsandbox_plugin.py` the helper). Where it differs from the text above, or settles what that left open:

- **Only `step` brings the outputs along,** not `init`: what `init` is given holds no inputs, which the outputs may read.
- **The answers are in `programs.json`** of the user's settings folder (`%APPDATA%\simsandbox`, `~/Library/Application Support/simsandbox`, or `$XDG_CONFIG_HOME/simsandbox`, else `~/.config/simsandbox`); `SIMSANDBOX_SETTINGS` names another.
- **`python3` and `python` stand for each other** where only one is found, since Windows and its environments have the second only.
- **`unavailable` is in the report only if something is,** one entry for each plugin and reason, with its blocks.
- **A program that hangs while SimSandbox is ended from outside** stays behind, as one that ignores its closed input does: nothing is left to stop it. It is in a process group (Windows: a job) of its own.
- **`plugin test` starts four processes for a block,** not one for each step repeated: steps 1, 2 and the last are repeated. Each is used for no other block.
- **The Python template** of step 4 came with step 1, since the helper needed a package to be tried in.

**Step 2** (2027-01-01), in the app (`app/programs.rs` the question, the files and what is printed; `live.rs` the run):

- **A block starts its program when it first computes,** not when it is built, and only on a thread that runs models. The session made by the app's edit check can so become the run. Headless, where a model is built to be run, it still starts at building, so that what is wrong is said first.
- **A model whose program may not run, or is not there, waits:** it is open to edit, and **Run** says why. **Allow** starts it and runs it on, if it was to run.
- **An edit that needs such a program does not stop the run.** It is kept as an edit that does not work yet ([ADR 0125](0125-edits-are-kept-the-run-follows.md)), and the run takes it once the program is allowed.
- **Allow covers what the strip was shown for.** If the package changed meanwhile, nothing is allowed and the strip asks again.
- **A permission taken back** (**Files…**) counts from the next start; what runs goes on. When the package's files change, a run keeps the program it started with until it is restarted.
- **Look at its files** shows them in the app, its manifest first, and runs nothing.
- **All a program prints** is under **Printed** beside the log, by package: the newest 2000 lines of all programs.
- **A program no block uses** is kept for a minute for the next block, then ended. Closing the app ends all of them, also those at work.
- **Stop** also ends a program that hangs as it starts, and takes back a **Run** pressed meanwhile.

**Step 3** (2027-01-01), in `crates/simsandbox-plugins` (`process.rs` what a block keeps, `notes.rs` the calls noted), `simsandbox-file/src/run_end.rs` and `simsandbox-session/src/ended.rs` (where a run ended). Tests: `crates/simsandbox-session/tests/plugin_memory.rs`.

- **Going back does nothing by itself.** The program is given its memory, or its calls again, when it is next called: dragging along the time line costs nothing, and making the calls again shows in the step where **Stop the plugin** is. Stopped, it starts over when the run goes on. If the program is still where the run goes back to, no call is made again.
- **Every call is noted,** `outputs` too, since a code may change what it keeps in any. Going on from an earlier time with the same calls notes nothing new, and for `here` an answer that differs then is an error as well. Going on otherwise starts a branch beside the first.
- **A program that ends by itself:** one that is `replayed` is started again and given its calls. One that is `saved` has lost what it kept until the run is taken back or restarted.
- **Half of the recorder's memory at most goes to the noted calls.** Past that the run goes on, and can be taken back as far as they reach. An edit then restarts it.
- **The kernel's `Memory` got one function after all,** `beside`: how much a block holds to go back, and how much it may. Without it the recording could not count the notes. A memory that could not be saved now also fails the step after going back to it, where the block went on with a later one.
- **If `save` fails, the run stops** at the next step, since it could not be taken back to there.
- **After an edit,** a `saved` program is handed its bytes in the new block's process, and a `replayed` one's process goes on. In both cases the edited model has started a process to begin with.
- **The calls in a run file** may come from another machine, so there an answer that differs is no error.
- **A run file's `ended`** holds the level, system, processor, the programs' versions, the time and each single-number output. The app writes it, for a run past its start. A replay compares at that time and names the output furthest off, relative to its size, and what differs in the system and versions: `run` in its notes, `render` and probes as a warning if it differs, Python in `notes`, the app in its log. With another step (`--dt`), or once input is changed, nothing is compared.
- **Remembered runs** of studies ([ADR 0078](0078-adaptive-studies.md)) needed nothing: they are remembered only while the model is open, so always on the same machine, and a study carries its model's level.

**Step 4, the `main` for C and C++** (2027-01-01), in `sdk/simsandbox_plugin.h`. Tests: `crates/simsandbox-session/tests/plugin_native.rs`, which build with the machine's compilers.

- **One line names the blocks by kind,** `SIMSANDBOX_MAIN(SIMSANDBOX_EQUATIONS(cooling), …)`. The header cannot find by itself which functions a source has: that needs weak symbols, which work differently or not at all on Windows and macOS. A missing function is so an error of the compiler or linker. In WebAssembly the line is nothing.
- **`save` and `restore` take and give pieces,** `simsandbox_keep` and `simsandbox_take`. Taking back more or less than was kept is an error.
- **A program may lie beside the manifest,** `./solver`, and on Windows `solver.exe` goes by the same name, so that one manifest serves each system.
- **No template of its own:** a built program runs on one kind of system only, so none can be written out that works as it is. The guide starts from the C template.

## Consequences

- Any code that can read and write numbers can be a block. The price is about 20 µs a call, a program each user installs, and results that are not promised on another machine.
- A shared model using one opens everywhere and runs only where its program is installed and allowed.
- Ending a program with all it started needs a small library on each system, since the workspace forbids `unsafe` code.
- Documents to update when built: the [block contract](../architecture/block-contract.md), [writing plugins](../guides/writing-plugins.md), [plugins](../guides/plugins.md), the [headless guide](../guides/headless.md), and the JSON Schemas.

**Concepts added or removed** ([concept list](../architecture/overview.md#concepts)): none. *Allowing* a package is a setting of the machine, as granting a folder is; exactness is a label beside the two there are.

## Choices for the owner

1. **Allow by contents, asking again at any change** (point 2), with `--while-changing` for one's own packages. Recommended. Allowing a folder is less asking, and runs whatever is put there later.
2. **A program never counts as `exact`** (point 6). Recommended. The other way takes the author's word, and a run file then promises bits it may not give.
3. **Python first; Julia when a code asks for it** (point 9). Recommended. If you have a Julia code in mind, its helper belongs in step 4.
4. **Codes that cannot hand over their state are run again on rewind** (point 5). Recommended: slow but right, for any code. The alternative is to refuse going back, which is less to build.
5. **A model passes numbers only, so case files live in the package** (point 2). Recommended: it is what makes allowing once safe. The cost is that a model cannot choose between cases by name, only by a number.
