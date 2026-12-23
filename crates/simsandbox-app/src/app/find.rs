//! Find (ADR 0118 point 5): a field in the top bar that finds any block,
//! parameter or input by name. Choosing one selects its block, shows its
//! definition and scrolls to its row there, marked for a few seconds; a
//! parameter of the model's own shows the model's definition.

use super::*;

/// The most matches listed under the field.
const MOST: usize = 12;

/// How long a found row stays marked, in seconds.
const MARKED: f64 = 3.0;

/// The row a search went to, kept in egui's memory for `param_row`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct FoundRow {
    pub key: String,
    /// When it was found (the ui's clock).
    pub at: f64,
    /// Scrolled to it yet.
    pub scrolled: bool,
}

/// Where `FoundRow` is kept.
pub(super) fn found_id() -> egui::Id {
    egui::Id::new("found row")
}

/// What a search matches.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Found {
    /// A block of the model's own level, by name.
    Block(String),
    /// A parameter or input, by key (`block.name`, or a name of the
    /// model's own).
    Row(String),
}

/// The blocks, then the parameters and inputs, whose names hold `query`
/// (case aside); parameters also by their description.
pub(super) fn matches(m: &crate::live::Model, query: &str) -> Vec<Found> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let blocks = m
        .file
        .blocks
        .iter()
        .filter(|b| b.name.to_lowercase().contains(&q))
        .map(|b| Found::Block(b.name.clone()));
    let rows = crate::inspector::search(&m.params, &q)
        .into_iter()
        .map(|r| Found::Row(r.key));
    blocks.chain(rows).take(MOST).collect()
}

/// Whether `row` is the one found and still marked; scrolls to it the
/// first time it is drawn.
pub(super) fn is_found(ui: &egui::Ui, key: &str, response: &egui::Response) -> bool {
    let Some(mut f) = ui.data(|d| d.get_temp::<FoundRow>(found_id())) else {
        return false;
    };
    if f.key != key {
        return false;
    }
    let now = ui.input(|i| i.time);
    if now - f.at > MARKED {
        ui.data_mut(|d| d.remove::<FoundRow>(found_id()));
        return false;
    }
    if !f.scrolled {
        response.scroll_to_me(Some(egui::Align::Center));
        f.scrolled = true;
        ui.data_mut(|d| d.insert_temp(found_id(), f));
    }
    ui.ctx().request_repaint();
    true
}

impl SimApp {
    /// The field, and the matches under it while it is typed in.
    pub(super) fn find_field(&mut self, ui: &mut egui::Ui) {
        let Some(live) = &self.session else {
            return;
        };
        let field = ui.add(
            egui::TextEdit::singleline(&mut self.find_query)
                .hint_text("Find a block or value")
                .desired_width(170.0),
        );
        let found = matches(&live.model(), &self.find_query);
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut chosen = enter.then(|| found.first().cloned()).flatten();
        // Open while typing, and while the pointer is over the list (a
        // press there takes the keyboard from the field).
        let list = field.id.with("matches");
        let over = ui
            .ctx()
            .data(|d| d.get_temp::<egui::Rect>(list))
            .is_some_and(|r| ui.input(|i| i.pointer.interact_pos().is_some_and(|p| r.contains(p))));
        let open = !self.find_query.trim().is_empty() && (field.has_focus() || over);
        if open && chosen.is_none() {
            let shown = egui::Area::new(list)
                .order(egui::Order::Foreground)
                .fixed_pos(field.rect.left_bottom())
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(field.rect.width().max(220.0));
                        if found.is_empty() {
                            ui.weak("Nothing matches");
                        }
                        for f in &found {
                            let (text, what) = match f {
                                Found::Block(b) => (b.clone(), "block"),
                                Found::Row(k) => (k.clone(), "value"),
                            };
                            let r = ui.horizontal(|ui| {
                                let r = ui.selectable_label(false, &text);
                                ui.weak(what);
                                r
                            });
                            if r.inner.clicked() {
                                chosen = Some(f.clone());
                            }
                        }
                    });
                });
            ui.ctx()
                .data_mut(|d| d.insert_temp(list, shown.response.rect));
        } else {
            ui.ctx().data_mut(|d| d.remove::<egui::Rect>(list));
        }
        if let Some(f) = chosen {
            self.find_query.clear();
            self.go_to(ui.ctx(), &f);
        }
    }

    /// Show what was found: its block's definition, at its row.
    pub(super) fn go_to(&mut self, ctx: &egui::Context, found: &Found) {
        let Some(live) = &self.session else {
            return;
        };
        let owner = match found {
            Found::Block(b) => b.clone(),
            Found::Row(key) => {
                let m = live.model();
                let owner = m
                    .params
                    .iter()
                    .find(|r| r.key == *key)
                    .map(|r| r.owner.clone())
                    .unwrap_or_default();
                // The clock first: egui's locks are not reentrant.
                let at = ctx.input(|i| i.time);
                let row = FoundRow {
                    key: key.clone(),
                    at,
                    scrolled: false,
                };
                ctx.data_mut(|d| d.insert_temp(found_id(), row));
                owner
            }
        };
        // At the model's own level, where Definitions shows blocks.
        self.diagram.inside.clear();
        let top = owner.split('/').next().unwrap_or("").to_string();
        if top.is_empty() {
            // The model's own: its definition is shown with nothing
            // selected.
            self.diagram.canvas.selected = None;
            self.inspected_view = None;
            self.focus = Some(Focus::Pane(crate::dock::Pane::Definitions));
        } else {
            self.show_definition(&top);
        }
    }
}
