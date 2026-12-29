# Plugin routes (Q28)

Times one small block (a cart-pole, four states, one RK4 step) and one grid block (diffusion, 128 × 128 and 512 × 512) by each way a plugin could run: built-in Rust, WebAssembly in Wasmtime (plain, able to be interrupted by epochs or by fuel, with NaN canonicalised; with and without vector code), a separate process over pipes (Rust, Python) and Python in process. The kernel owns the state in every route, so it is copied in and out at each step. Results and what follows from them: [the comparison](../../docs/research/2026-12-29-plugin-interface.md).

It is a measurement, not [ADR 0057](../../docs/decisions/0057-phase-2-plan.md)'s spike: nothing here is a `Block` or in a model file. The crate is outside the workspace and CI.

```sh
cd spikes/plugin-routes
rustup target add wasm32-unknown-unknown
rustc --edition 2021 -O -C strip=symbols --crate-type cdylib --target wasm32-unknown-unknown wasm/lib.rs -o block.wasm
rustc --edition 2021 -O -C strip=symbols -C target-feature=+simd128 --crate-type cdylib --target wasm32-unknown-unknown wasm/lib.rs -o simd.wasm
cargo build --release
target/release/plugin-routes     # needs python3 with numpy
python3 block.py                 # Python in process
```
