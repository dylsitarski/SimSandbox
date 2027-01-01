# NAME

A SimSandbox plugin, in Python. As made it holds an example, a body that cools, which works as it is; replace it with your own.

| File | What it is |
| --- | --- |
| `plugin.json` | What the plugin offers: each block's inputs, outputs, states and parameters, the program that runs it, and the tests |
| `cooling.py` | The code |
| `simsandbox_plugin.py` | What the code imports |
| `tests/cooling.ssbx.json` | A model that uses it, for the test and to run |

It runs as a program on your machine, which SimSandbox starts only once you allow it. While you are writing it, in this folder:

```sh
simsandbox plugin allow . --while-changing
simsandbox plugin test .
```

`--program PATH` after `allow .` chooses another Python, such as an environment's. Others who use the plugin allow what they have with `simsandbox plugin allow FOLDER`, and are asked again when its files change.

To use it, put this folder beside a model and list it there: `"plugins": {"own": "FOLDER"}`.

SimSandbox's guide `docs/guides/writing-plugins.md` says the rest.
