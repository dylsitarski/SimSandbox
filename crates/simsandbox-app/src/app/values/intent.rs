//! A block's rows by intent in Definitions (ADR 0108 point 5's fourth step, ADR 0109
//! point 5): for a block, what it does first (its purpose or summary, its
//! method and labels, what it is solved with), then its key parameters,
//! then its inputs with defaults (ADR 0115), then the rest grouped by
//! role, starting values last. Inputs at 0 that nothing feeds are counted,
//! not listed.

use super::*;
use serde_json::Value;
use simsandbox_core::block::ParamRole;

/// Roles shown open; the others start closed when long.
const OPEN_ROLES: [ParamRole; 2] = [ParamRole::Property, ParamRole::Tuning];

/// Parameter rows by their names in the block.
type Rows = Vec<(String, ParamRow)>;

/// How Definitions groups a block's values: its inputs with defaults
/// (ADR 0115), then its parameters by role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Inputs,
    Role(ParamRole),
}

impl Group {
    fn name(self) -> &'static str {
        match self {
            Group::Inputs => "inputs",
            Group::Role(r) => r.name(),
        }
    }

    fn title(self, n: usize) -> String {
        match self {
            Group::Inputs => format!("inputs with defaults ({n})"),
            Group::Role(ParamRole::Start) => format!("start values ({n})"),
            Group::Role(r) => format!("{} ({n})", r.name()),
        }
    }

    fn open(self) -> bool {
        match self {
            Group::Inputs => true,
            Group::Role(r) => OPEN_ROLES.contains(&r),
        }
    }
}

/// An input at 0 that nothing feeds: there, but idle.
fn idle(r: &ParamRow) -> bool {
    r.input && r.driven.is_none() && r.value == 0.0
}

/// The rows of a block in the order Definitions tells them: key
/// parameters, then its inputs with defaults, then each role's (starting
/// values last), and how many inputs sit idle.
pub(super) fn by_intent(
    rows: &[(String, ParamRow)],
    pins: &BTreeMap<String, simsandbox_file::ParamControl>,
) -> (Rows, Vec<(Group, Rows)>, usize) {
    let pinned = |r: &ParamRow| pins.get(&r.key).is_some_and(|c| c.pinned());
    let any_pinned = rows.iter().any(|(_, r)| pinned(r));
    let key = |r: &ParamRow| {
        if any_pinned {
            pinned(r)
        } else {
            r.suggested_key
        }
    };
    let keys: Vec<(String, ParamRow)> = rows.iter().filter(|(_, r)| key(r)).cloned().collect();
    let mut groups = Vec::new();
    let mut resting = 0;
    let mut order = vec![Group::Inputs];
    // Starting values last, as they apply on Restart.
    order.extend(
        ParamRole::ALL
            .into_iter()
            .filter(|r| *r != ParamRole::Start)
            .map(Group::Role),
    );
    order.push(Group::Role(ParamRole::Start));
    for group in order {
        let list: Vec<(String, ParamRow)> = rows
            .iter()
            .filter(|(_, r)| !key(r))
            .filter(|(_, r)| match group {
                Group::Inputs => r.input,
                Group::Role(role) => !r.input && r.role == role,
            })
            .filter(|(_, r)| {
                let i = idle(r);
                resting += usize::from(i);
                !i
            })
            .cloned()
            .collect();
        if !list.is_empty() {
            groups.push((group, list));
        }
    }
    (keys, groups, resting)
}

impl SimApp {
    /// The card of the model itself (`part` empty) or of the one used at
    /// the path `part`, for what each of its blocks does: built when the
    /// file changes.
    pub(super) fn card_of(&mut self, part: &str) -> Option<Value> {
        let live = self.session.as_ref()?;
        let m = live.model();
        if let Some((file, p, card)) = &self.top_card {
            if *file == m.file && p == part {
                return Some(card.clone());
            }
        }
        let summaries = simsandbox_session::card::type_summaries(&self.registry);
        let asked = part.to_string();
        let card = live
            .call(move |s, _| {
                // The inside of a study has none: it does not run here.
                let of = |t: &str| summaries.get(t).cloned();
                simsandbox_session::card::card_at(s, &of, &asked, 1).unwrap_or_default()
            })
            .ok()?;
        self.top_card = Some((m.file.clone(), part.to_string(), card.clone()));
        Some(card)
    }

    /// What a block of the model does, in a line or two: its purpose or
    /// summary (the first sentence, the rest on hover), its method and
    /// labels, what it is solved with.
    pub(super) fn what_it_does(&mut self, ui: &mut egui::Ui, block: &str) {
        let (path, name) = super::super::place::split(block);
        let Some(card) = self.card_of(&path.join("/")) else {
            return;
        };
        let Some(part) = card["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["name"] == name && p["kind"] == "block")
        else {
            // Inside a study: its interface only.
            ui.horizontal(|ui| self.interface_menus(ui, block));
            return;
        };
        let said = part["notes"]["purpose"]
            .as_str()
            .or_else(|| part["summary"].as_str())
            .unwrap_or("")
            .replace('\n', " ");
        if !said.is_empty() {
            // Its first sentence, at most a couple of lines; all on hover.
            let first = said.split_inclusive(". ").next().unwrap_or(&said).trim();
            let short = if first.chars().count() > 140 {
                let cut: String = first.chars().take(140).collect();
                let cut = cut
                    .rsplit_once(' ')
                    .map_or(cut.as_str(), |(a, _)| a)
                    .to_string();
                format!("{cut} …")
            } else {
                first.to_string()
            };
            ui.label(short).on_hover_text(&said);
        }
        // Its outputs plotted on the Stage (ADR 0108 point 4).
        let outputs: Vec<String> = part["outputs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| o["name"].as_str())
            .map(|o| format!("{block}.{o}"))
            .collect();
        let mut draw = None;
        let plot = ui
            .horizontal(|ui| {
                let plot = !outputs.is_empty()
                    && ui
                        .small_button("Plot")
                        .on_hover_text("Its outputs against time, on the Stage")
                        .clicked();
                // The pictures it offers (ADR 0114), into a new view or a
                // scene of their unit.
                let targets = super::super::views::PictureTargets::of(&self.views);
                for p in part["pictures"].as_array().into_iter().flatten() {
                    let Some(p) = p.as_str() else { continue };
                    let short = p.rsplit('/').next().unwrap_or(p);
                    if let Some(d) = targets.menu(ui, p, &format!("Draw {short}")) {
                        draw = Some(d);
                    }
                }
                // Connecting by intent (ADR 0108): what fits, or a drag.
                self.wire_into_menu(ui, block);
                if path.is_empty() {
                    super::super::wiring::handle(ui, block);
                }
                plot
            })
            .inner;
        // Its interface in this model (ADR 0115).
        ui.horizontal(|ui| self.interface_menus(ui, block));
        let m = &part["method"];
        let fused: Vec<&str> = part["fused"]["with"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let with = if fused.is_empty() {
            String::new()
        } else if fused.len() <= 3 {
            format!("; solved with {}", fused.join(", "))
        } else {
            format!("; solved with {} others as one system", fused.len())
        };
        ui.weak(format!(
            "{}: {} speed, {} accuracy{with}",
            m["name"].as_str().unwrap_or(""),
            m["speed"].as_str().unwrap_or(""),
            m["accuracy"].as_str().unwrap_or(""),
        ))
        .on_hover_text(format!(
            "Its method and labels (ADR 0004){}",
            if fused.is_empty() {
                String::new()
            } else {
                format!("; solved as one system with {}", fused.join(", "))
            }
        ));
        if plot {
            self.stage_plot(outputs);
        }
        if let Some((template, into)) = draw {
            self.stage_draw(&template, into);
        }
    }

    /// A block's parameters by intent (see the module): `rows` by name.
    pub(super) fn intent_rows(
        &mut self,
        ui: &mut egui::Ui,
        m: &Model,
        salt: &str,
        rows: &[(String, ParamRow)],
        used_by: Option<&BTreeMap<String, Vec<String>>>,
        c: &mut Collected,
    ) {
        let (keys, groups, resting) = by_intent(rows, &m.file.controls.params);
        let row = |ui: &mut egui::Ui,
                   app: &mut SimApp,
                   c: &mut Collected,
                   (name, r): &(String, ParamRow)| {
            let mut r = r.clone();
            r.name.clone_from(name);
            let used = used_by.and_then(|u| u.get(&r.key));
            param_row(ui, m, &r, Place::Tree, used, edits!(app, c));
        };
        if !keys.is_empty() {
            if !groups.is_empty() {
                ui.weak("key parameters").on_hover_text(
                    "Those the model pins to the Controls, else those its type suggests (ADR 0109)",
                );
            }
            egui::Grid::new(("intent keys", salt))
                .num_columns(4)
                .spacing([6.0, 4.0])
                .show(ui, |ui| {
                    for k in &keys {
                        row(ui, self, c, k);
                    }
                });
        }
        // With no key parameters and one role, no headers are needed.
        let plain = keys.is_empty() && groups.len() == 1;
        for (group, list) in &groups {
            let draw = |ui: &mut egui::Ui, app: &mut SimApp, c: &mut Collected| {
                egui::Grid::new(("intent", salt, group.name()))
                    .num_columns(4)
                    .spacing([6.0, 4.0])
                    .show(ui, |ui| {
                        for r in list {
                            row(ui, app, c, r);
                        }
                    });
            };
            if plain {
                draw(ui, self, c);
                continue;
            }
            egui::CollapsingHeader::new(group.title(list.len()))
                .id_salt(("intent role", salt, group.name()))
                .default_open(group.open() || list.len() <= 4)
                .show(ui, |ui| draw(ui, self, c));
        }
        if resting > 0 {
            ui.weak(format!("and {resting} inputs at 0 that nothing feeds"))
                .on_hover_text(
                    "Inputs with defaults nothing sets or wires, such as forces and loads: wire one, or tick \"computed\" to list them",
                );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cart_poles_mechanism_tells_its_key_parameters_first() {
        // ADR 0109 point 5: key parameters first, then by role, drives at
        // 0 counted.
        let mut app = SimApp::new(None, None, None);
        let k = EXAMPLES
            .iter()
            .position(|e| e.name.starts_with("Cart-pole"))
            .unwrap();
        app.open_example(k);
        let m = app.session.as_ref().unwrap().model();
        let rows: Vec<(String, ParamRow)> = m
            .params
            .iter()
            .filter(|r| r.owner == "cartpole")
            .map(|r| (r.name.clone(), r.clone()))
            .collect();
        let (keys, groups, resting) = by_intent(&rows, &m.file.controls.params);
        // The model pins pole_mass, so that is its key parameter.
        let keys: Vec<&str> = keys.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(keys, ["pole_mass"]);
        let roles: Vec<Group> = groups.iter().map(|(r, _)| *r).collect();
        assert_eq!(roles.last(), Some(&Group::Role(ParamRole::Start)));
        assert!(
            roles.contains(&Group::Role(ParamRole::Geometry)),
            "{roles:?}"
        );
        // The forces wired from the controller are its inputs, listed
        // first; those nothing feeds at 0 are counted, not listed.
        assert_eq!(roles.first(), Some(&Group::Inputs));
        assert!(resting > 0);
        assert!(groups.iter().flat_map(|(_, l)| l).all(|(_, r)| !idle(r)));
        // Drawn, with what it does, headless.
        app.picked = vec![(None, "cartpole".into())];
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| app.docked(ui));
        out.textures_delta.clear();
        let card = app.card_of("").unwrap();
        assert!(card["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "cartpole"));
    }
}
