//! Programs of plugins (ADR 0126): the question whether one may run here,
//! the files of its package to look at first, those allowed, and what
//! programs print.

use super::*;
use simsandbox_core::reading::{shown, Unavailable};
use simsandbox_plugins::process;
use simsandbox_plugins::programs::{self, Allowed, Package, Standing};

/// A file of a package is shown up to this size, in bytes.
const SHOWN: u64 = 400_000;

#[derive(Default)]
pub(super) struct Programs {
    /// What cannot run, as last looked into; `None` to look again.
    of: Option<Unavailable>,
    asked: Vec<Asked>,
    /// The package whose files are looked at.
    pub(super) looking: Option<Looking>,
    /// Lines programs had printed when last looked at.
    seen: u64,
}

/// A package whose program a model needs and that cannot run here.
struct Asked {
    label: String,
    folder: PathBuf,
    blocks: Vec<String>,
    /// What it held when asked about: only that is allowed.
    contents: Option<String>,
    /// Whether it may run, or why that cannot be told.
    standing: Result<Standing, String>,
}

impl Asked {
    fn of(label: &str, folder: &Path, blocks: Vec<String>) -> Self {
        let read = Package::read(folder).and_then(|p| Ok((p.contents()?, p.standing()?)));
        let (contents, standing) = match read {
            Ok((c, s)) => (Some(c), Ok(s)),
            Err(e) => (None, Err(e)),
        };
        Self {
            label: label.into(),
            folder: folder.into(),
            blocks,
            contents,
            standing,
        }
    }
}

pub(super) struct Looking {
    label: String,
    folder: PathBuf,
    files: Result<Vec<String>, String>,
    /// The file shown, and what it holds.
    pub(super) open: Option<(String, String)>,
}

/// What a file holds, for a person to read.
fn read_shown(at: &Path) -> String {
    let size = at.metadata().map_or(0, |m| m.len());
    if size > SHOWN {
        return format!("({size} bytes: too long to show here)");
    }
    match std::fs::read(at) {
        Ok(b) => String::from_utf8(b).unwrap_or_else(|_| format!("({size} bytes, not text)")),
        Err(e) => format!("({e})"),
    }
}

impl SimApp {
    /// What the model running, or the one edited, needs and cannot run.
    fn programs_missing(&self) -> Unavailable {
        let mut all = self
            .session
            .as_ref()
            .map(|l| l.model().unavailable.clone())
            .unwrap_or_default();
        if let Some(d) = self.diagram.document() {
            all.extend(d.missing.clone());
        }
        all
    }

    /// Look into what cannot run, if that is not what was looked into.
    fn look_into_programs(&mut self) {
        let of = self.programs_missing();
        if self.programs.of.as_ref() == Some(&of) {
            return;
        }
        let mut asked: Vec<Asked> = Vec::new();
        for ((label, _), n) in &of {
            let blocks = n.blocks.iter().cloned();
            match asked.iter_mut().find(|a| a.folder == n.folder) {
                Some(a) => a.blocks.extend(blocks),
                None => asked.push(Asked::of(label, &n.folder, blocks.collect())),
            }
        }
        self.programs.of = Some(of);
        self.programs.asked = asked;
    }

    /// Whether the strip asking about programs is to be shown.
    pub(super) fn asks_about_programs(&mut self) -> bool {
        self.look_into_programs();
        !self.programs.asked.is_empty()
    }

    /// The strip: each package whose program the model needs and that
    /// cannot run here, with what to do. The model is open and editable
    /// meanwhile.
    pub(super) fn programs_strip(&mut self, ui: &mut egui::Ui) {
        let (mut allow, mut look, mut again) = (None, None, false);
        for (k, a) in self.programs.asked.iter().enumerate() {
            let blocks = a.blocks.join(", ");
            let mut question = |ui: &mut egui::Ui, program: &Path, changed: bool| {
                let what = match changed {
                    true => "is not what you allowed under that name: it changed, or is another",
                    false => "runs a program on this computer",
                };
                ui.strong(format!("{} {what}", a.label));
                ui.horizontal_wrapped(|ui| {
                    ui.label("It would run");
                    ui.monospace(shown(program));
                    ui.label(format!("for {blocks}, with what is in"));
                    ui.monospace(shown(&a.folder));
                });
                ui.label(
                    "Allowing it is like installing a program: it runs as you, with your files \
                     and network, in every model that uses it. Until then this model is open to \
                     edit and does not run.",
                );
                ui.horizontal(|ui| {
                    if ui
                        .button("Allow")
                        .on_hover_text(
                            "Let what this package holds now run on this computer; asked again \
                             when it changes. Taken back under Files…",
                        )
                        .clicked()
                    {
                        allow = Some(k);
                    }
                    if ui.button("Look at its files").clicked() {
                        look = Some(k);
                    }
                });
            };
            match &a.standing {
                Ok(Standing::New(p)) => question(ui, p, false),
                Ok(Standing::Changed(p)) => question(ui, p, true),
                Ok(Standing::Missing(why)) | Err(why) => {
                    ui.strong(why);
                    ui.label(format!(
                        "Until it is there, this model is open to edit and does not run ({blocks})."
                    ));
                    ui.horizontal(|ui| {
                        again |= ui.button("Look again").clicked();
                        if ui.button("Look at its files").clicked() {
                            look = Some(k);
                        }
                    });
                }
                // Allowed elsewhere meanwhile.
                Ok(Standing::Allowed(_)) => {
                    ui.strong(format!("{} may run here now", a.label));
                    again |= ui.button("Go on").clicked();
                }
            }
        }
        if let Some(k) = allow {
            self.allow_program(k);
        } else if again {
            self.look_for_programs();
        }
        if let Some(k) = look {
            self.look_at_files(k);
        }
    }

    /// Allow the program asked about in place `k`, as it was shown.
    pub(super) fn allow_program(&mut self, k: usize) {
        let Some(a) = self.programs.asked.get(k) else {
            return;
        };
        let now = Package::read(&a.folder).and_then(|p| p.contents()).ok();
        if now.is_none() || now != a.contents {
            self.log.warn(format!(
                "{} changed while it was asked about: look at it again",
                a.label
            ));
            self.programs.of = None;
            return;
        }
        match programs::allow(&a.folder, None, false) {
            Ok(new) => {
                self.log
                    .info(format!("{} may now run its program", new.package));
                self.look_for_programs();
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Look again whether what the model needs can run, and run it if so.
    pub(super) fn look_for_programs(&mut self) {
        self.programs.of = None;
        if let Some(live) = &self.session {
            live.look_for_programs();
        }
        self.through_diagram(|d, registry, current| d.check_again(registry, current));
    }

    fn look_at_files(&mut self, k: usize) {
        let Some(a) = self.programs.asked.get(k) else {
            return;
        };
        let files = Package::read(&a.folder).and_then(|p| p.files());
        // Its manifest first: what it runs is there.
        let first = files.as_ref().ok().and_then(|f| f.first().cloned());
        self.programs.looking = Some(Looking {
            label: a.label.clone(),
            folder: a.folder.clone(),
            open: first.map(|f| (f.clone(), read_shown(&a.folder.join(&f)))),
            files,
        });
    }

    /// The window with a package's files, while it is open.
    pub(super) fn package_files_window(&mut self, ctx: &egui::Context) {
        let Some(l) = &mut self.programs.looking else {
            return;
        };
        let mut open = true;
        egui::Window::new(format!("Files of {}", l.label))
            .id(egui::Id::new("package-files"))
            .open(&mut open)
            .default_size([760.0, 460.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.monospace(shown(&l.folder));
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(shown(&l.folder));
                    }
                });
                ui.separator();
                let files = match &l.files {
                    Ok(f) => f,
                    Err(e) => {
                        ui.label(e);
                        return;
                    }
                };
                ui.horizontal_wrapped(|ui| {
                    for f in files {
                        let is_open = l.open.as_ref().is_some_and(|(o, _)| o == f);
                        if ui.selectable_label(is_open, f).clicked() {
                            l.open = Some((f.clone(), read_shown(&l.folder.join(f))));
                        }
                    }
                });
                ui.separator();
                if let Some((_, text)) = &l.open {
                    egui::ScrollArea::both()
                        .auto_shrink(false)
                        .show(ui, |ui| ui.monospace(text));
                }
            });
        if !open {
            self.programs.looking = None;
        }
    }

    /// In "Files…": the packages allowed to run programs here.
    pub(super) fn programs_allowed(&mut self, ui: &mut egui::Ui) {
        ui.label("Plugins allowed to run programs on this computer");
        let all = match programs::allowed() {
            Ok(a) => a,
            Err(e) => {
                ui.colored_label(ui.visuals().warn_fg_color, e);
                return;
            }
        };
        if all.is_empty() {
            ui.weak("None: a model asks when it needs one");
        }
        let mut back: Option<&Allowed> = None;
        for a in &all {
            ui.horizontal(|ui| {
                ui.monospace(&a.package);
                if let Some(f) = &a.folder {
                    ui.weak(format!("whatever {} holds", shown(f)));
                }
                if ui
                    .button("Take back")
                    .on_hover_text(
                        "Ask again when a model needs it. What runs now goes on until it restarts",
                    )
                    .clicked()
                {
                    back = Some(a);
                }
            });
        }
        if let Some(a) = back {
            match programs::take_back(a) {
                Ok(()) => self
                    .log
                    .info(format!("{} may no longer run its program", a.package)),
                Err(e) => self.error = Some(e),
            }
            // What is asked about now may stand otherwise.
            self.programs.of = None;
        }
    }

    /// Everything programs of plugins printed, once one did (ADR 0126:
    /// kept apart from the numbers).
    pub(super) fn printed_menu(&mut self, ui: &mut egui::Ui) {
        let count = process::lines_printed();
        if count == 0 {
            return;
        }
        let label = match count - self.programs.seen.min(count) {
            0 => "Printed".to_string(),
            n => format!("Printed ({n})"),
        };
        ui.menu_button(label, |ui| {
            self.programs.seen = count;
            ui.set_max_width(700.0);
            let lines = process::printed();
            let mut from = "";
            let row = ui.text_style_height(&egui::TextStyle::Monospace);
            egui::ScrollArea::both()
                .max_height(320.0)
                .stick_to_bottom(true)
                .show_rows(ui, row, lines.len(), |ui, rows| {
                    for l in &lines[rows] {
                        ui.horizontal(|ui| {
                            // Each package is named where its lines begin.
                            if l.package != from {
                                from = &l.package;
                                ui.weak(from);
                            }
                            let text = egui::RichText::new(&l.text).monospace();
                            ui.add(egui::Label::new(text).extend());
                        });
                    }
                });
            ui.horizontal(|ui| {
                if ui.button("Copy").clicked() {
                    let all: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
                    ui.ctx().copy_text(all.join("\n"));
                }
                if ui.button("Clear").clicked() {
                    process::forget_printed();
                    ui.close();
                }
            });
        })
        .response
        .on_hover_text("What the programs of plugins print, newest last");
    }
}
