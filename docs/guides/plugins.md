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
- **What it offers:** `simsandbox describe springs`, or `plugins` in a model's `check` report. `simsandbox plugin test springs` tests it.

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

[Writing a plugin](writing-plugins.md): `simsandbox plugin new FOLDER` makes one that works, to start from.

Examples: a spring in C, a random walk in Rust and SGP4, existing C++ code, each with a view, in [`examples/plugins`](../../examples/plugins); one with models only in [`crates/simsandbox-session/tests/plugins`](../../crates/simsandbox-session/tests/plugins).
