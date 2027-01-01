//! The Diagram tab (ADR 0042): the node canvas, and carrying out what its
//! edits ask for (ADR 0050), including edits made elsewhere through it.

use super::*;
use simsandbox_session::offers::Offer;

impl SimApp {
    /// Make an edit through the diagram, as if on the canvas at `scope`:
    /// it can be undone, and is kept if the model does not work with it.
    pub(super) fn edit_at(&mut self, scope: Scope, edit: Edit) {
        self.through_diagram(|d, registry, current| {
            let here = std::mem::replace(&mut d.scope, scope);
            let out = d.handle(vec![edit], registry, current);
            d.scope = here;
            out
        });
    }

    /// Do `f` with the diagram, the block types and the running model as a
    /// file (read only when asked for), and carry out what it gives.
    pub(super) fn through_diagram(
        &mut self,
        f: impl FnOnce(&mut DiagramTab, &Registry, &dyn Fn() -> Result<String, String>) -> Vec<Outcome>,
    ) {
        let Some(live) = &self.session else {
            return;
        };
        let m = live.model();
        let (speed, views, layout) = (self.speed, self.views.entries(), self.layout());
        let current = || {
            let (views, layout) = (views.clone(), layout.clone());
            live.call(move |s, _| s.save_json_with(speed, Some(views), Some(layout)))?
        };
        self.diagram.run_waits = !m.unavailable.is_empty();
        let outcomes = f(&mut self.diagram, &self.registry, &current);
        self.diagram_outcomes(&m, outcomes);
    }

    /// Select a node on the canvas, as a click does: a block (`car`) or a
    /// data-layer node (`view:1`, whose scene Definitions then edits).
    pub(super) fn select(&mut self, node: &str) {
        self.diagram.canvas.selected = Some(crate::canvas::Selection::Block(node.to_string()));
    }

    /// The node canvas (ADR 0042), and what its edits ask for.
    pub(super) fn diagram_tab(&mut self, ui: &mut egui::Ui) {
        let Some(live) = &self.session else {
            return;
        };
        let m = live.model();
        let (speed, views, layout) = (self.speed, self.views.entries(), self.layout());
        let current = || {
            let (views, layout) = (views.clone(), layout.clone());
            live.call(move |s, _| s.save_json_with(speed, Some(views), Some(layout)))?
        };
        self.diagram.activations = live.status().activations;
        self.diagram.run_waits = !m.unavailable.is_empty();
        self.diagram.view_problems = self.view_problems();
        let outcomes = self.diagram.show(
            ui,
            &m,
            &self.registry,
            (&views, &self.views.registry),
            &current,
        );
        self.diagram_outcomes(&m, outcomes);
    }

    /// Show where a problem of the document is: a block in Definitions, a
    /// wire on the diagram.
    pub(super) fn go_to_problem(&mut self, p: &simsandbox_session::problems::Problem) {
        use simsandbox_session::problems::At;
        self.inspected_view = None;
        self.diagram.go_to(p);
        self.focus = Some(Focus::Pane(match &p.at {
            At::Wire { .. } => crate::dock::Pane::Diagram,
            _ => crate::dock::Pane::Definitions,
        }));
    }

    /// Take an offer for a problem of the model used at `inside`.
    pub(super) fn take_offer(&mut self, inside: &[String], offer: Offer) {
        // Equations being typed go in first; the offer may be gone then.
        self.leave_equations();
        let stands = !self.diagram.checking()
            && self
                .diagram
                .document()
                .is_some_and(|d| d.offers.iter().flatten().any(|o| *o == offer));
        if stands {
            self.through_diagram(|d, registry, current| {
                d.take_offer(inside, offer, registry, current)
            });
        }
    }

    /// Carry out what the canvas asked for.
    pub(super) fn diagram_outcomes(&mut self, m: &crate::live::Model, outcomes: Vec<Outcome>) {
        // Said once, whatever pane the edit was made in.
        let problem = self.diagram.problem().map(str::to_string);
        if problem != self.waits_for {
            let opened = self.diagram.document().is_some_and(|d| d.opened);
            if let (Some(p), None, false) = (&problem, &self.waits_for, opened) {
                self.log.warn(format!(
                    "The edits are kept; the run goes on without them until the model works: {p}"
                ));
            }
            self.waits_for = problem;
        }
        let mut ran = false;
        for o in outcomes {
            match o {
                Outcome::Moved(scope, moves) => {
                    let Some(live) = &self.session else {
                        return;
                    };
                    for (block, at) in moves {
                        let key = format!("at:{scope:?}:{block}");
                        let scope = scope.clone();
                        live.send(Some(&key), move |s, c| {
                            if let Err(e) = s.set_position_in(&scope, &block, at) {
                                c.error(e);
                            }
                        });
                    }
                }
                Outcome::Apply {
                    session,
                    seen,
                    renames,
                    notes,
                } => {
                    let starts = std::mem::take(&mut self.diagram.starts);
                    let running =
                        starts || self.session.as_ref().is_some_and(|l| l.status().running);
                    let path = self.path.clone();
                    let canvas = self.diagram.canvas.clone();
                    let notes: Vec<String> = notes.into_iter().filter(|n| !n.is_empty()).collect();
                    // The run before hands over where it is.
                    let passed = match &self.session {
                        Some(live) if !starts => live
                            .call(move |s, c| {
                                let passed = s.pass_on(&seen, renames);
                                // It is not run on.
                                c.running &= passed.is_err();
                                passed
                            })
                            .and_then(|p| p),
                        _ => Err(String::new()),
                    };
                    let from = match passed {
                        Ok(p) => Some((p, notes)),
                        Err(e) => {
                            let then = match starts {
                                true => "the model works".to_string(),
                                false => format!("restarted: {e}"),
                            };
                            for n in notes {
                                self.log.info(format!("{n}; {then}"));
                            }
                            None
                        }
                    };
                    let mut session = *session;
                    session.title.clone_from(&m.title);
                    let folder = self.model_folder();
                    simsandbox_core::reading::set(self.reading_from(folder.as_deref()));
                    self.show_session(session, running, false, from);
                    self.path = path;
                    self.diagram.canvas = canvas;
                    ran = true;
                }
                Outcome::Problem(p) => self.go_to_problem(&p),
                Outcome::Offer(inside, offer) => self.take_offer(&inside, offer),
                Outcome::Open(name) => {
                    self.show_definition(&name);
                }
                Outcome::Wire(from, to) => self.offer_wiring(&from, &to),
                Outcome::Shown(scope, block, ports) => {
                    if let Some(live) = &self.session {
                        live.send(None, move |s, c| {
                            if let Err(e) = s.set_show_in(&scope, &block, ports) {
                                c.error(e);
                            }
                        });
                    }
                }
                Outcome::Error(e) => self.error = Some(e),
                Outcome::Placed {
                    filters,
                    views,
                    probes,
                    recorder,
                } => {
                    let Some(live) = &self.session else {
                        return;
                    };
                    if let Some(at) = recorder {
                        live.send(Some("place-recorder"), move |s, _| {
                            let r = s
                                .recorder()
                                .cloned()
                                .map(|r| simsandbox_file::RecorderEntry {
                                    canvas: Some(at.map(|v| (v * 10.0).round() / 10.0)),
                                    ..r
                                });
                            s.set_recorder(r);
                        });
                    }
                    for (name, at) in probes {
                        live.send(Some(&format!("place-probe:{name}")), move |s, c| {
                            if let Err(e) = s.place_probe(&name, Some(at)) {
                                c.error(e);
                            }
                        });
                    }
                    for (name, at) in filters {
                        live.send(Some(&format!("place:{name}")), move |s, c| {
                            if let Err(e) = s.place_filter(&name, Some(at)) {
                                c.error(e);
                            }
                        });
                    }
                    for (k, at) in views {
                        if let Some(t) = self.views.tiles.get_mut(k) {
                            t.canvas = Some(at.map(|v| (v * 10.0).round() / 10.0));
                        }
                    }
                }
                Outcome::Layout(file) => {
                    let Some(live) = &self.session else {
                        return;
                    };
                    for f in &file.controls.filters {
                        let (name, at) = (f.name.clone(), f.canvas);
                        live.send(None, move |s, _| {
                            let _ = s.place_filter(&name, at);
                        });
                    }
                    for p in &file.controls.probes {
                        let (name, at) = (p.name.clone(), p.canvas);
                        live.send(None, move |s, _| {
                            let _ = s.place_probe(&name, at);
                        });
                    }
                    for (t, v) in self.views.tiles.iter_mut().zip(&file.controls.views) {
                        t.canvas = v.canvas;
                    }
                    live.send(None, move |s, _| {
                        simsandbox_session::undo::copy_layout(&file, &mut s.file);
                    });
                }
                Outcome::Data {
                    filters,
                    views,
                    probes,
                    recorder,
                    notes,
                } => {
                    // The recorder is set apart: it never needs a check.
                    if let Some(live) = &self.session {
                        if recorder != m.recorder {
                            live.send(None, move |s, _| s.set_recorder(recorder));
                        }
                    }
                    self.apply_data(m, (filters, views, probes), notes)
                }
                Outcome::SetValue { key, value } => {
                    // Not into a model just opened with it.
                    if let Some(row) = m.params.iter().find(|r| r.key == key && !ran) {
                        self.apply_changes(vec![(row.clone(), value)]);
                    }
                }
                Outcome::Opened(open) => {
                    if let Some(live) = &self.session {
                        live.send(None, move |s, _| s.file.controls.open = open);
                    }
                }
                Outcome::Expanded(paths) => {
                    if let Some(live) = &self.session {
                        live.send(None, move |s, _| s.file.controls.expand = paths);
                    }
                }
                Outcome::ShowView(k) => {
                    if let Some(t) = self.views.tiles.get(k) {
                        self.views.selected = Some(t.id);
                        self.focus = Some(Focus::Tile(t.id));
                    }
                }
            }
        }
    }

    /// Apply filters and views edited on the canvas to the running model
    /// (ADR 0050): filters are evaluated over the history again only if
    /// they changed; tiles whose view is unchanged stay as they are.
    pub(super) fn apply_data(
        &mut self,
        m: &crate::live::Model,
        (filters, views, probes): (
            Vec<simsandbox_file::FilterEntry>,
            Vec<simsandbox_file::ViewEntry>,
            Vec<simsandbox_file::ProbeEntry>,
        ),
        notes: Vec<String>,
    ) {
        let Some(live) = &self.session else {
            return;
        };
        if filters != m.filters {
            match live.call(move |s, _| s.set_filters(filters)) {
                Ok(Ok(())) => {}
                Ok(Err(problems)) => {
                    self.error = Some(problems.join("; "));
                    return;
                }
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        }
        // Probes follow the filters, which they may record (ADR 0062).
        if probes != live.model().probes {
            match live.call(move |s, _| s.set_probe_entries(&probes)) {
                Ok(Ok(())) => {}
                Ok(Err(problems)) => {
                    self.error = Some(problems.join("; "));
                    return;
                }
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        }
        let history = live.history();
        let now = live.model();
        let available = now.available(&history);
        self.views.of_model(&now.file);
        self.views.templates.clone_from(&now.templates);
        for w in self.views.set_entries(&views, &available) {
            self.log.warn(w);
        }
        for n in notes.iter().filter(|n| !n.is_empty()) {
            self.log.info(n.clone());
        }
    }

    /// Undo (`back`) or redo one edit of the model, as the diagram's
    /// buttons do: Ctrl+Z and Ctrl+Shift+Z from any pane (ADR 0118).
    pub(super) fn undo_step(&mut self, back: bool) {
        self.through_diagram(|d, registry, current| d.step(back, registry, current));
    }
}
