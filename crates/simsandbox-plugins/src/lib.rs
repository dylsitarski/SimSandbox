//! Blocks and views whose code is a plugin's, in WebAssembly (ADR 0122,
//! ADR 0123), and blocks whose code is a program (ADR 0126).
//!
//! A model lists plugin packages; their manifests are read by
//! `simsandbox-file`, and this crate runs their code: [`register`] tells a
//! registry how, [`host`] is a module running, [`block`] its blocks as the
//! kernel's, [`view`] its views as view types, [`checks`] finds what they may not do,
//! [`limits`] is what they may take, and [`template`] a new one.
//! [`programs`] says which programs may run here, [`process`] is one
//! running.

pub mod block;
pub mod checks;
pub mod host;
pub mod limits;
mod notes;
pub mod process;
pub mod programs;
pub mod template;
pub mod view;

pub use block::register;

/// What a plugin written in C or C++ includes.
pub const C_HEADER: &str = include_str!("../sdk/simsandbox_plugin.h");

/// What a plugin written in Rust has as a module.
pub const RUST_MODULE: &str = include_str!("../sdk/simsandbox_plugin.rs");

/// What a plugin whose program is Python imports (ADR 0126 point 8).
pub const PYTHON_MODULE: &str = include_str!("../sdk/simsandbox_plugin.py");
