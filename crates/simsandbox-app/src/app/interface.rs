//! A block's interface in this model (ADR 0115), changed where the block is
//! shown (the Inspector, the Definitions pane): which ports its node shows
//! ("On the node…"), which parameters are inputs ("Make an input…") and
//! which inputs the model made go back to parameters ("Make a
//! parameter…"). Each is one edit: showing ports changes only the
//! layout; the other two change the model.

use super::SimApp;
use eframe::egui;
use simsandbox_session::diagram::{Diagram, Edit, Scope};

impl SimApp {
    /// The three menus for block `block` of the model's own level.
    pub(super) fn interface_menus(&mut self, ui: &mut egui::Ui, block: &str) {
        let Some(live) = &self.session else {
            return;
        };
        let m = live.model();
        let Some(entry) = m.file.blocks.iter().find(|b| b.name == block).cloned() else {
            return;
        };
        let d = Diagram::new(&m.file, &self.registry);
        let params: Vec<(String, bool)> = m
            .params
            .iter()
            .filter(|r| r.owner == block && r.formula.is_none())
            .map(|r| (r.name.clone(), r.input))
            .collect();
        drop(m);
        let Some(i) = d.node(block) else {
            return;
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
        let mut edit = None;
        ui.menu_button("On the node…", |ui| {
            // What it shows now: chosen, suggested or wired.
            let all: Vec<(String, bool, bool)> = n
                .inputs
                .iter()
                .enumerate()
                .map(|(k, p)| {
                    (
                        p.name.clone(),
                        true,
                        n.shown[0].get(k).copied().unwrap_or(true),
                    )
                })
                .chain(n.outputs.iter().enumerate().map(|(k, p)| {
                    (
                        p.name.clone(),
                        false,
                        n.shown[1].get(k).copied().unwrap_or(true),
                    )
                }))
                .collect();
            for (name, input, on) in &all {
                let fixed = wired(name, *input);
                let mut now = *on;
                let label = format!("{} {name}", if *input { "in" } else { "out" });
                let r = ui
                    .add_enabled(!fixed, egui::Checkbox::new(&mut now, label))
                    .on_disabled_hover_text("Wired: shown while the wire is there");
                if r.changed() {
                    let ports: Vec<String> = all
                        .iter()
                        .filter(|(p, i, o)| if p == name { now } else { *o && !wired(p, *i) })
                        .map(|(p, _, _)| p.clone())
                        .collect();
                    edit = Some(Edit::ShowPorts {
                        block: block.to_string(),
                        ports,
                    });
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
            self.edit_at(Scope::Model, e);
        }
    }
}
