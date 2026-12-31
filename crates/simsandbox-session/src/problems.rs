//! What keeps a model from running, each problem at its place (ADR 0125
//! point 3): what `simsandbox_file::problems` finds as it is built, else
//! what shows once it is (an algebraic loop, a schedule).

use crate::Session;
use simsandbox_core::registry::Registry;
pub use simsandbox_file::problems::{At, Problem};
use simsandbox_file::ModelFile;
use std::path::Path;

/// Every problem of `file`, from `folder`; none if it runs. Its studies are
/// built and checked but not run (ADR 0071).
pub fn problems(file: &ModelFile, registry: &Registry, folder: Option<&Path>) -> Vec<Problem> {
    let loaded = crate::study::without_running_studies(|| {
        Session::load_in("check", &file.to_json(), registry, folder).map(drop)
    });
    match loaded {
        Ok(()) => Vec::new(),
        Err(e) => of_failed(file, registry, folder, e),
    }
}

/// Every problem of `file`, which did not load for the reason `e`.
pub fn of_failed(
    file: &ModelFile,
    registry: &Registry,
    folder: Option<&Path>,
    e: String,
) -> Vec<Problem> {
    let found = crate::study::without_running_studies(|| {
        simsandbox_file::problems::problems(file, registry, folder)
    });
    if !found.is_empty() {
        return found;
    }
    vec![Problem {
        message: e,
        ..Default::default()
    }]
}
