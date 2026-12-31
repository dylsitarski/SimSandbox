# NAME

A SimSandbox plugin, in Rust. As made it holds an example, a body that cools, which works as it is; replace it with your own.

| File | What it is |
| --- | --- |
| `plugin.json` | What the plugin offers: each block's inputs, outputs, states and parameters, each view's slots, and the tests |
| `cooling.rs` | The code |
| `cooling.wasm` | The code, built: what SimSandbox runs |
| `simsandbox_plugin.rs` | The module the code uses |
| `tests/cooling.ssbx.json` | A model that uses it, for the test and to open in the app |

Once, to let Rust build WebAssembly:

```sh
rustup target add wasm32-unknown-unknown
```

After each change of the code, in this folder:

```sh
BUILD
simsandbox plugin test .
```

To use it, put this folder beside a model and list it there: `"plugins": {"own": "FOLDER"}`. The app does it with **Add plugin…** on the diagram.

SimSandbox's guide `docs/guides/writing-plugins.md` says the rest.
