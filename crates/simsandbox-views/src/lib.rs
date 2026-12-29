//! # simsandbox-views
//!
//! How a running model becomes pictures (ADR 0015,
//! `docs/architecture/visualization.md`):
//!
//! - [`history`]: signals recorded over time, rewound and thinned together.
//! - [`view`]: the view contract: a [`view::ViewType`] declares slots and
//!   style properties; a [`view::ViewState`] binds slots to signals and
//!   draws.
//! - [`builtin`]: `plot.xy` (any signals on either axis) and `plot.3d`.
//! - [`decimate`]: long curves thinned to the pixel columns they are drawn
//!   on.
//! - [`colour`]: colour encodings shared by views (trail fading, colour by
//!   value) and trail length.
//! - [`fields`]: views of grids and point sets: `plot.heatmap`,
//!   `plot.profile`, `plot.scatter`.
//! - [`surface`]: `plot.surface` and `plot.contour` (grids as shapes).
//! - [`view3d`]: the projection and drawing behind `plot.3d` and
//!   `plot.surface`.
//! - [`scene`]: `plot.scene`, layers of primitives in frames (ADR 0093,
//!   ADR 0101).

pub mod builtin;
pub mod colour;
pub mod cut;
pub mod decimate;
pub mod fields;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod history;
pub mod mesh;
pub mod scene;
pub mod slice;
pub mod surface;
pub mod values;
pub mod view;
pub mod view3d;

pub use history::{
    Coordinate, Field, FieldShape, History, MeshInfo, MeshShape, Recorded, SignalRef,
};
pub use view::{
    Available, Bindings, Context, Preset, Settings, SlotKind, Swap, ViewRegistry, ViewState,
    ViewType,
};

/// Whether a signal or parameter comes from `block`, as one selection
/// names it (ADR 0108): a block by its path, or a use and all inside it
/// (`cartpole.x` from `cartpole`, `left/x` from the use `left`,
/// `left/cartpole.x` from both `left` and `left/cartpole`).
pub fn comes_from(signal: &str, block: &str) -> bool {
    let node = signal.split_once('.').map_or(signal, |(n, _)| n);
    node.strip_prefix(block)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}
