# Plugin spike: a block and a view in WebAssembly

The spike [ADR 0057](../../docs/decisions/0057-phase-2-plan.md) item 4 asks for, on the direction of [ADR 0122](../../docs/decisions/0122-plugins-packages-webassembly-processes.md), which holds what it showed. Two model files whose blocks and view are plugins, loaded, checked, run and drawn by SimSandbox's own code. Outside the workspace, so Wasmtime stays out of the build; not in the app.

| Part | What it tries |
| --- | --- |
| `satellite.ssbx.json` | **Existing code:** SGP4, the standard satellite propagator (Vallado's C++, unchanged, from the [`sgp4` package](https://pypi.org/project/sgp4/) 2.27, MIT), and a globe drawn by a view written in Rust |
| `spring.ssbx.json` | **The smallest plugin:** `plugins/hello/hello.c`, solved together with typed equations |
| `src/host.rs` | A module in Wasmtime: numbers in, numbers out, nothing offered to it, memory and time bounded |
| `src/manifest.rs` | What a plugin says of itself, read without running it |
| `src/block.rs`, `src/view.rs` | `wasm.block` and `wasm.view`, registered beside the built-in types |
| `tests/spike.rs` | Published SGP4 results; the same bits on Linux, Windows and macOS (`.github/workflows/plugin-spike.yml`); fusion, rewind, drawing; plugins that remember, hang, crash or ask for more |

```sh
cd spikes/wasm-plugin
cargo test
cargo run -- check satellite.ssbx.json
cargo run -- run satellite.ssbx.json > satellite.csv
cargo run -- render satellite.ssbx.json satellite.png
```

The modules are committed, so running them needs no compiler for WebAssembly; `./build.sh` rebuilds them and says what it needs. `satellite.wasm` holds parts of SGP4 (`plugins/satellite/LICENSE-sgp4`) and of [wasi-libc](https://github.com/WebAssembly/wasi-libc) (its mathematical functions).

`plugins/satellite/verification.json` is made from the package's `SGP4-VER.TLE` and `tcppver.out`: all 33 satellites, up to five of each one's rows (minutes since epoch, position in km, velocity in km/s).
