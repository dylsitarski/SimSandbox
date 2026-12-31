# NAME

A SimSandbox plugin, in C. As made it holds an example, a body that cools, which works as it is; replace it with your own.

| File | What it is |
| --- | --- |
| `plugin.json` | What the plugin offers: each block's inputs, outputs, states and parameters, each view's slots, and the tests |
| `cooling.c` | The code |
| `cooling.wasm` | The code, built: what SimSandbox runs |
| `simsandbox_plugin.h` | What the code includes |
| `tests/cooling.ssbx.json` | A model that uses it, for the test and to open in the app |

After each change of the code, in this folder:

```sh
BUILD
simsandbox plugin test .
```

No compiler for WebAssembly? `python -m pip install ziglang` gives one on any system: write `python -m ziglang cc` for `clang`, and leave out `-Wl,--stack-first`.

To use it, put this folder beside a model and list it there: `"plugins": {"own": "FOLDER"}`. The app does it with **Add plugin…** on the diagram.

SimSandbox's guide `docs/guides/writing-plugins.md` says the rest.
