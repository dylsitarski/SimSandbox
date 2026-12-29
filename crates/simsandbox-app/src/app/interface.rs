//! A block's interface in this model (ADR 0115), changed where the block is
//! shown (Definitions): which ports its node shows
//! ("On the node…"), which parameters are inputs ("Make an input…") and
//! which inputs the model made go back to parameters ("Make a
//! parameter…"). Each is one edit: showing ports changes only the
//! layout; the other two change the model.

use super::SimApp;
use eframe::egui;
use simsandbox_session::diagram::{Diagram, Edit};

impl SimApp {
    /// The three menus for block `block`, named by its path.
    pub(super) fn interface_menus(&mut self, ui: &mut egui::Ui, block: &str) {
        let (Some(entry), Some(d)) = (self.entry_of(block), self.diagram_of(block)) else {
            return;
        };
        let node = super::place::split(block).1;
        let Some(live) = &self.session else {
            return;
        };
        let m = live.model();
        let mut params: Vec<(String, bool)> = m
            .params
            .iter()
            .filter(|r| r.owner == block && r.formula.is_none())
            .map(|r| (r.name.clone(), r.input))
            .collect();
        drop(m);
        let Some(n) = d.node(node) else {
            return;
        };
        // Inside a study nothing runs: as written.
        if params.is_empty() {
            let values = d.nodes[n].values.iter();
            params = values
                .filter(|v| v.formula.is_none())
                .map(|v| (v.name.clone(), v.input))
                .collect();
        }
        let wired = |name: &str, input: bool| {
            let key = format!("{node}.{name}");
            d.wires.iter().any(|w| {
                if input {
                    w.to_name == key
                } else {
                    w.from_name == key
                }
            })
        };
        let mut edit = None;
        let all = port_states(&d, node);
        ui.menu_button("On the node…", |ui| {
            for p in &all {
                let mut now = p.on;
                let label = format!("{} {}", if p.input { "in" } else { "out" }, p.name);
                let r = ui
                    .add_enabled(!p.wired, egui::Checkbox::new(&mut now, label))
                    .on_disabled_hover_text("Wired: shown while the wire is there");
                if r.changed() {
                    edit = Some(show_edit(block, &all, &[(p.name.as_str(), now)]));
                }
            }
            if !entry.show.is_empty() && ui.button("What its type suggests").clicked() {
                edit = Some(Edit::ShowPorts {
                    block: block.to_string(),
                    ports: Vec::new(),
                });
                ui.close();
            }
        })
        .response
        .on_hover_text(
            "Choose the ports this block's node shows (ADR 0115); wired ones always show",
        );
        let plain: Vec<&String> = params.iter().filter(|(_, i)| !i).map(|(n, _)| n).collect();
        if !plain.is_empty() {
            ui.menu_button("Make an input…", |ui| {
                for p in plain {
                    if ui
                        .button(p)
                        .on_hover_text(
                            "A wire may then feed it; its value is the default while unwired",
                        )
                        .clicked()
                    {
                        edit = Some(Edit::MakeInput {
                            key: format!("{block}.{p}"),
                        });
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text(
                "Make a parameter an input with a default, to drive it from a wire (ADR 0115)",
            );
        }
        // Inputs this model made: those its block lists, or typed
        // equations' `input … = …` lines.
        let made: Vec<String> = params
            .iter()
            .filter(|(name, input)| {
                *input
                    && (entry.inputs.contains(name)
                        || entry.equations.iter().any(|l| {
                            l.trim_start().strip_prefix("input ").is_some_and(|r| {
                                r.trim_start().starts_with(name.as_str()) && r.contains('=')
                            })
                        }))
            })
            .map(|(n, _)| n.clone())
            .collect();
        if !made.is_empty() {
            ui.menu_button("Make a parameter…", |ui| {
                for p in &made {
                    let fed = wired(p, true);
                    if ui
                        .add_enabled(!fed, egui::Button::new(p))
                        .on_disabled_hover_text("A wire feeds it: remove the wire first")
                        .clicked()
                    {
                        edit = Some(Edit::MakeParameter {
                            key: format!("{block}.{p}"),
                        });
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text("Make an input back into a parameter, set and never wired (ADR 0115)");
        }
        if let Some(e) = edit {
            self.edit_block(block, e);
        }
    }
}

/// A port of a block's node (ADR 0115 point 5): whether it is an input,
/// shown (chosen, suggested or wired) and wired.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PortState {
    pub name: String,
    pub input: bool,
    pub on: bool,
    pub wired: bool,
}

/// The ports of block `block`'s node in `d`, inputs first.
pub(super) fn port_states(d: &Diagram, block: &str) -> Vec<PortState> {
    let Some(i) = d.node(block) else {
        return Vec::new();
    };
    let n = &d.nodes[i];
    let wired = |name: &str, input: bool| {
        let key = format!("{block}.{name}");
        d.wires.iter().any(|w| {
            if input {
                w.to_name == key
            } else {
                w.from_name == key
            }
        })
    };
    let side = |ports: &[simsandbox_session::diagram::Port], input: bool| {
        let shown = &n.shown[usize::from(!input)];
        ports
            .iter()
            .enumerate()
            .map(|(k, p)| PortState {
                name: p.name.clone(),
                input,
                on: shown.get(k).copied().unwrap_or(true),
                wired: wired(&p.name, input),
            })
            .collect::<Vec<_>>()
    };
    let mut out = side(&n.inputs, true);
    out.extend(side(&n.outputs, false));
    out
}

/// The edit showing on block `block`'s node what `all` shows, but for the
/// ports `changes` sets on or off. Wired ports show anyway, so they are
/// not listed.
pub(super) fn show_edit(block: &str, all: &[PortState], changes: &[(&str, bool)]) -> Edit {
    let ports = all
        .iter()
        .filter(|p| match changes.iter().find(|(n, _)| *n == p.name) {
            Some((_, now)) => *now,
            None => p.on && !p.wired,
        })
        .map(|p| p.name.clone())
        .collect();
    Edit::ShowPorts {
        block: block.to_string(),
        ports,
    }
}
