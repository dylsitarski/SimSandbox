# Plugins

A plugin is a folder that a model lists and uses by a short name ([ADR 0123](../decisions/0123-plugin-manifest-and-contract.md)). **Today it can hold models.** Blocks and views written in code come next ([STATUS](../STATUS.md#next-up)).

## Using one

Put the plugin's folder beside the model, or anywhere in its project folder ([files a model may read](headless.md#files-a-model-may-read)), and list it:

```json
{
  "format": 1,
  "plugins": {"sp": "springs"},
  "blocks": [{"name": "stiff", "model": "sp.damped", "params": {"k": 9.0}}]
}
```

- The short name (`sp`) is the model's own choice; a name that built-in types start with (`eq`, `input`, `mech` and so on) is refused.
- `sp.damped` is then used like any model file: wired, given parameters, studied, opened and edited. An edit of the original changes the plugin's file, for every model that uses it; the app asks first.
- Models defined in the file see its plugins. A model file it uses lists its own.
- **In the app:** right-click the diagram, **Add plugin…**, and choose the folder. What it offers is then under **Add block › Plugins**. Save the model first.
- **In Python:** `m.add_plugin("springs", name="sp")`, then `m.add_model("stiff", model="sp.damped")`.
- **What it offers:** `simsandbox describe springs`, or `plugins` in a model's `check` report.

Changing a plugin's model changes the hash of the models that use it, so a saved run says so. Changing its description does not.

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

The example is [`crates/simsandbox-session/tests/plugins`](../../crates/simsandbox-session/tests/plugins), with a model that uses it.
