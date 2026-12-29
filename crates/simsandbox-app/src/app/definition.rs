//! "Show definition" (ADR 0108, the Stage): one step from what is picked
//! to where it is defined. A used model opens on the Overview at its own
//! level; any block is shown in the Definitions pane (ADR 0118): typed
//! equations as a sheet, a mechanism's sketch (the picked body's row open),
//! a study's design, any other block's parameters.

use super::{Focus, SimApp};
use crate::dock::Pane;
use serde_json::{Map, Value};
use simsandbox_session::sketch_paint::Part;

/// Where a definition was shown.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Shown {
    /// The Overview, at this use's level.
    Model(String),
    /// The Definitions pane: typed equations as a sheet.
    Equations,
    /// The Definitions pane: a mechanism's sketch and what is selected in it.
    Bodies,
    /// The Definitions pane: a study's design.
    Study,
    /// The Definitions pane: any other block, by its parameters.
    Parameters,
    /// The Definitions pane: a filter's, a probe's or the recorder's
    /// settings (ADR 0118 point 6).
    Settings,
}

/// The part of a mechanism that a name read from it belongs to (ADR
/// 0119): `pole_centre_x` to the body `pole`, `hinge_angle` to the joint
/// `hinge`. The longest name that fits wins.
pub(super) fn part_of(rows: &[Map<String, Value>], key: &str) -> Option<Part> {
    let name = |r: &Map<String, Value>, k: &str| {
        r.get(k).and_then(Value::as_str).unwrap_or("").to_string()
    };
    rows.iter()
        .enumerate()
        .flat_map(|(k, r)| {
            [
                (Part::Body(k), name(r, "name")),
                (Part::Joint(k), name(r, "joint")),
            ]
        })
        .filter(|(_, n)| !n.is_empty() && key.starts_with(&format!("{n}_")))
        .max_by_key(|(_, n)| n.len())
        .map(|(p, _)| p)
}

/// Whether a view reads from `block` (its ports or parameters, or what a
/// use offers), so that its definition is one step from the view.
pub(super) fn draws(tile: &simsandbox_session::views::Tile, block: &str) -> bool {
    simsandbox_session::session::view_reads(&[simsandbox_session::views::shown_entry(tile)])
        .iter()
        .any(|r| {
            r.strip_prefix(block)
                .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('/'))
        })
}

impl SimApp {
    /// Show where `block` (a block or use of the model's own level) is
    /// defined, and bring that pane to the front.
    pub(super) fn show_definition(&mut self, block: &str) -> Option<Shown> {
        let live = self.session.as_ref()?;
        let m = live.model();
        // A filter, a probe or the recorder (ADR 0118 point 6).
        if crate::app::definitions::is_observer(block) {
            drop(m);
            self.select(block);
            self.picked = vec![(None, block.to_string())];
            self.inspected_view = None;
            self.focus = Some(Focus::Pane(Pane::Definitions));
            return Some(Shown::Settings);
        }
        let entry = m.file.blocks.iter().find(|b| b.name == block)?.clone();
        drop(m);
        let shown = if entry.is_use() {
            self.overview_part = block.to_string();
            Shown::Model(block.to_string())
        } else if entry.type_name == simsandbox_eq::registry::EQUATIONS {
            Shown::Equations
        } else if !entry.bodies.is_empty() {
            Shown::Bodies
        } else if entry.type_name == simsandbox_file::STUDY {
            Shown::Study
        } else {
            Shown::Parameters
        };
        if !matches!(shown, Shown::Model(_)) {
            self.select(block);
            self.picked = vec![(None, block.to_string())];
            self.inspected_view = None;
        }
        self.focus = Some(Focus::Pane(match shown {
            Shown::Model(_) => Pane::Overview,
            _ => Pane::Definitions,
        }));
        Some(shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simsandbox_session::examples::EXAMPLES;

    fn open(name: &str) -> SimApp {
        let mut app = SimApp::new(None, None, None);
        let k = EXAMPLES
            .iter()
            .position(|e| e.name.starts_with(name))
            .unwrap_or_else(|| panic!("no example {name}"));
        app.open_example(k);
        app
    }

    #[test]
    fn a_name_read_from_a_mechanism_finds_its_body() {
        let rows: Vec<Map<String, Value>> = serde_json::from_value(serde_json::json!([
            {"name": "cart", "joint": "slider"},
            {"name": "pole", "joint": "hinge"},
            {"name": "pole_top", "joint": "weld"}
        ]))
        .unwrap();
        assert_eq!(part_of(&rows, "slider_position"), Some(Part::Joint(0)));
        assert_eq!(part_of(&rows, "pole_centre_x"), Some(Part::Body(1)));
        assert_eq!(part_of(&rows, "pole_top_mass"), Some(Part::Body(2)));
        assert_eq!(part_of(&rows, "weld_at_x"), Some(Part::Joint(2)));
        assert_eq!(part_of(&rows, "g"), None);
    }

    #[test]
    fn a_picked_body_opens_its_row_and_its_definition_is_one_step_away() {
        // ADR 0108, the Stage: selecting a drawn body selects its row;
        // "Show definition" goes to where each kind of part is defined.
        let mut app = open("Cart-pole");
        app.inspect_signal("cartpole.pole_centre_x");
        assert_eq!(app.mech_open, Some(("cartpole".into(), Part::Body(1))));
        app.inspect_signal("cartpole.slider_position");
        assert_eq!(app.mech_open, Some(("cartpole".into(), Part::Joint(0))));
        // The cart-pole's scene draws it; the definition button shows.
        assert!(draws(&app.views.tiles[0], "cartpole"));
        assert!(!draws(&app.views.tiles[0], "cart"));
        assert_eq!(app.show_definition("cartpole"), Some(Shown::Bodies));
        assert_eq!(app.focus, Some(Focus::Pane(Pane::Definitions)));
        assert_eq!(
            app.diagram.canvas.selected,
            Some(crate::canvas::Selection::Block("cartpole".into()))
        );
        // Any other block too (ADR 0118), with the block selected.
        assert_eq!(app.show_definition("hand"), Some(Shown::Parameters));
        assert_eq!(app.focus, Some(Focus::Pane(Pane::Definitions)));
        assert_eq!(
            app.diagram.canvas.selected,
            Some(crate::canvas::Selection::Block("hand".into()))
        );
        assert_eq!(app.show_definition("nothing"), None);

        let mut app = open("Two balancing poles");
        assert_eq!(
            app.show_definition("left"),
            Some(Shown::Model("left".into()))
        );
        assert_eq!(app.overview_part, "left");
        assert_eq!(app.focus, Some(Focus::Pane(Pane::Overview)));
    }

    #[test]
    fn typed_equations_open_in_their_editor() {
        let mut app = open("Predator");
        let live = app.session.as_ref().unwrap();
        let block = live
            .model()
            .file
            .blocks
            .iter()
            .find(|b| b.type_name == simsandbox_eq::registry::EQUATIONS)
            .map(|b| b.name.clone())
            .expect("an equations block");
        assert_eq!(app.show_definition(&block), Some(Shown::Equations));
        assert_eq!(app.focus, Some(Focus::Pane(Pane::Definitions)));
        // The sheet, not the text: that is one click further.
        assert!(app.editor.is_none());
    }

    #[test]
    fn a_double_click_opens_definitions_and_a_study_enters_from_there() {
        // ADR 0118 point 1: a node opened at the model's level shows its
        // definition, selected, whatever its type.
        let mut app = open("Cart-pole");
        let m = app.session.as_ref().unwrap().model();
        app.open_block(&m, "cartpole");
        assert_eq!(app.focus, Some(Focus::Pane(Pane::Definitions)));
        assert_eq!(
            app.diagram.canvas.selected,
            Some(crate::canvas::Selection::Block("cartpole".into()))
        );
        app.open_block(&m, "hand");
        assert_eq!(
            app.diagram.canvas.selected,
            Some(crate::canvas::Selection::Block("hand".into()))
        );
        assert!(app.editor.is_none(), "not the equation editor's window");

        // A study shows its design; entering its model is a button there.
        let mut app = open("Searching for a controller");
        let m = app.session.as_ref().unwrap().model();
        app.open_block(&m, "trials");
        assert_eq!(app.focus, Some(Focus::Pane(Pane::Definitions)));
        assert!(app.diagram.inside.is_empty());
        app.diagram.enter(vec!["trials".into()]);
        assert_eq!(app.diagram.inside, ["trials"]);
        assert_eq!(app.diagram.canvas.selected, None);
    }
}
