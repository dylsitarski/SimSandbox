//! # simsandbox-session
//!
//! An open model as every interface uses it (the desktop app, the CLI and
//! the Python API, ADR 0039): the simulator, rewind snapshots, the recorded
//! history the views draw from, filters (ADR 0030–0032) and sweeps
//! (ADR 0027–0028).
//!
//! - [`session`]: [`Session`], loading a model file and running it.
//! - [`filters`]: expression and cut filters, compiled.
//! - [`views`]: the model's views, opened from the file, as tiles.
//! - [`run`]: a model file run headless, every output collected.
//! - [`runs`]: run files read, checked, replayed and written beside their
//!   model (ADR 0059).
//! - [`render`]: the views drawn to an image without a window.
//! - [`diagram`]: the model graph for the node canvas, its layout and edits.
//! - [`diagram_paint`]: the node canvas drawn with egui; the app edits it.
//! - [`problems`]: what keeps a model from running, each at its place
//!   (ADR 0125).
//! - [`offers`]: the usual ways to put a problem right, as edits.
//! - [`describe`]: the catalogue of types and model checks, as JSON
//!   (ADR 0039).
//! - [`examples`]: the built-in example models and the registries of every
//!   block type and view this build knows.

pub mod card;
pub mod compose;
pub mod definition;
pub mod describe;
pub mod diagram;
pub mod diagram_paint;
pub mod edit_use;
pub mod ended;
pub mod examples;
pub mod expand;
pub mod filters;
pub mod labels;
pub mod observers;
pub mod offers;
pub mod plugins;
pub mod probe;
pub mod problems;
pub mod raster;
pub mod reduce;
pub mod renames;
pub mod render;
pub mod run;
pub mod runs;
pub mod session;
pub mod sketch_paint;
pub mod strategies;
pub mod study;
pub mod undo;
pub mod views;
pub mod wiring;

pub use session::Session;
/// A model file, as interfaces read and write it.
pub use simsandbox_file::ModelFile;
/// The model file's JSON Schema.
pub use simsandbox_file::SCHEMA;
