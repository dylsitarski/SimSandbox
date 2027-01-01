# Plugins

A plugin is a folder that a model lists and uses by a short name ([ADR 0123](../decisions/0123-plugin-manifest-and-contract.md)). It can hold models, and **blocks and views whose code is WebAssembly**, written in C, C++, Rust or another language that compiles to it. A plugin's blocks may instead run in [a program of your machine](#plugins-that-run-a-program), such as Python.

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
- **What it offers:** `simsandbox describe springs`, or `plugins` in a model's `check` report. `simsandbox plugin test springs` tests it.

Changing a plugin's model or a block's code changes the hash of the models that use it, so a saved run says so. Changing a description does not.

### What its code can do

**WebAssembly code** is given numbers and gives numbers: no files, network, clock or randomness of the system, so opening a stranger's model is safe and a run gives the same bits on every machine. It can still take long or ask for much memory, so both are limited:

| Limit | Default | Change it |
| --- | --- | --- |
| Time of one call | 10 s headless; in the app as long as it needs, with **Stop the plugin** beside a step that runs long | `--plugin-time SECONDS` (0: no limit), or `SIMSANDBOX_PLUGIN_TIME` |
| Time of one picture of a view, in the app | 0.2 s, since the window waits for it; **Draw again** asks once more | |
| Memory of one block or view | 256 MB | `--plugin-memory MB`, or `SIMSANDBOX_PLUGIN_MEMORY` |

- Reaching a limit fails the step, or the picture, with a reason; it never changes a result.
- The app's window stops a call that keeps it waiting for more than 5 s, for example while an edit is applied.
- A block's speed and accuracy labels are its author's words, and the labels' hover text says so. `quantitative` counts only if the plugin has a test that uses the block and says where the expected values come from; else `check` warns and the block counts as qualitative.

### Plugins that run a program

Code that needs Python, a library on your machine, threads or a graphics card runs as a program of its own beside SimSandbox ([ADR 0126](../decisions/0126-plugin-processes.md)). Such a plugin **runs as you, with your files and network**, so it runs only after you allow it:

```sh
simsandbox plugin allow plugins/heat                          # once; prints what was allowed
simsandbox plugin allow plugins/heat --program env/bin/python # with the Python of an environment
simsandbox plugin allowed                                     # the list, and the file it is in
simsandbox plugin disallow heat                               # take it back
```

- **Allow only what you would install.** What is allowed is exactly the files the folder holds: the same plugin in another project runs too, and a changed file is asked for again. `--while-changing` allows the folder whatever it will hold, for a plugin you are writing.
- **For one command:** `simsandbox run m.ssbx.json --allow-program plugins/heat`.
- **In Python:** `simsandbox.allow_plugin("plugins/heat")`, `allowed_plugins()`, `disallow_plugin("heat")`; for one model, `Model.load("m.ssbx.json", allow_program=["plugins/heat"])`.
- **One in C or C++** may come as source: its `needs`, which SimSandbox shows, says how to build it. Build it before you allow it.
- **Until it is allowed,** or where the program is not installed, the model still opens, is edited and checks as ok; `check` lists the plugin under `unavailable` with what to do, and running the model stops at once with the same words. Checking, describing and editing never start a program.
- **In the app** a model that needs one opens, with a strip that names the plugin and the program. **Look at its files** shows what the plugin holds; **Allow** lets it run, and the model starts. Until then you can edit the model, and it does not run. An edit that adds such a plugin to a running model waits the same way, while the run goes on.
- **What it prints** is under **Printed**, beside the log. If the program ends by itself, the step fails with its last lines; **Run** or **Restart** starts another.
- **Files…** lists the plugins you allowed, each with **Take back**. That counts from the next start: what runs goes on.
- **Going back in time:** some codes cannot hand over what they keep. Their program is started again and given the same calls, which takes as long as that part of the run did. The app says how far it is, beside **Stop the plugin**.
- **Its results:** the model's [labels](headless.md#check-report) say **Exact on one machine** or **Approximate**. Another machine, or an update of what the program uses, may give slightly other numbers. A saved run therefore holds where it ended, and replaying it says how far from there it ends ([run files](headless.md#inputs-and-run-files)).
- **Limits:** 10 s for a call unless the plugin asks for another time; `--plugin-time` overrides both. Starting may take 60 s. `--plugin-memory` does not bound it. A program that is stopped ends with everything it started.

## Making one

[Writing a plugin](writing-plugins.md): `simsandbox plugin new FOLDER` makes one that works, to start from.

Examples: a spring in C, a random walk in Rust and SGP4, existing C++ code, each with a view, and heat along a rod in Python, as a program, in [`examples/plugins`](../../examples/plugins); one with models only in [`crates/simsandbox-session/tests/plugins`](../../crates/simsandbox-session/tests/plugins).
