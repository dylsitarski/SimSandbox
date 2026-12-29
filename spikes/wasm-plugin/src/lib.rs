//! ADR 0057's plugin spike; see README.md.

pub mod block;
pub mod host;
pub mod manifest;
pub mod view;

use simsandbox_core::registry::Registry;
use simsandbox_views::ViewRegistry;

/// Every type of SimSandbox, and the plugins'.
pub fn registry() -> Registry {
    let mut r = simsandbox_session::examples::registry();
    block::register(&mut r).expect("registers once");
    r
}

pub fn view_registry() -> ViewRegistry {
    let mut r = simsandbox_session::examples::view_registry();
    view::register(&mut r).expect("registers once");
    r
}
