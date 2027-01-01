//! What the open model may read (ADR 0092): its project folder, and the
//! folders the person allowed. A model naming a file elsewhere is not
//! opened (or its edit waits) until they answer; what they
//! allow is kept in the app's settings, never in the model's file.

use super::*;
use simsandbox_core::reading::{self, shown, Context, Place};
use std::collections::BTreeSet;

/// Folders allowed, and those the person was asked about and did not
/// allow for the model open now.
#[derive(Default)]
pub(super) struct Allowed {
    pub(super) folders: Vec<PathBuf>,
    declined: BTreeSet<PathBuf>,
}

/// The folder allowed to let a model read `file`.
fn folder_of(file: &Path) -> PathBuf {
    file.parent().unwrap_or(file).to_path_buf()
}

impl SimApp {
    /// The folders models may read besides their own projects, kept
    /// between launches.
    pub fn allowed_read(&self) -> &[PathBuf] {
        &self.allowed.folders
    }

    /// Set [`SimApp::allowed_read`]: for the model open, and for one that
    /// waits for it, which is then opened.
    pub fn set_allowed_read(&mut self, ctx: &egui::Context, folders: Vec<PathBuf>) {
        self.allowed.folders = folders;
        reading::set(reading::current().allowing(&self.allowed.folders));
        let Some(Modal::AllowReading { files, open }) = self.modal.clone() else {
            return;
        };
        if files.iter().any(|f| !self.is_allowed(f)) {
            return;
        }
        self.modal = None;
        match open {
            Some(path) => {
                self.error = None;
                self.proceed(ctx, Discard::OpenPath(path));
            }
            // The edited model may work now.
            None => {
                self.through_diagram(|d, registry, current| d.check_again(registry, current));
            }
        }
    }

    /// The context of a model opened from `folder`.
    pub(super) fn reading_from(&self, folder: Option<&Path>) -> Context {
        Context::open(folder, &self.allowed.folders)
    }

    fn is_allowed(&self, file: &Path) -> bool {
        let folders = &self.allowed.folders;
        folders
            .iter()
            .any(|f| file.starts_with(reading::resolve(f)))
    }

    /// Ask about the files refused among `reads`, unless every folder of
    /// them was declined already; `open` is the file to open once allowed.
    fn ask_to_read(&mut self, reads: &reading::Reads, open: Option<String>) {
        let files: Vec<PathBuf> = reads
            .iter()
            .filter(|(f, place)| {
                **place == Place::Refused
                    && !self.is_allowed(f)
                    && !self.allowed.declined.contains(&folder_of(f))
            })
            .map(|(f, _)| f.clone())
            .collect();
        if !files.is_empty() {
            self.modal = Some(Modal::AllowReading { files, open });
        }
    }

    /// `text` did not load: note every file it names, to ask about those
    /// it may not read. Called in its context.
    pub(super) fn refused_opening(&mut self, text: &str) {
        self.refused = simsandbox_session::describe::files_read(text, &self.registry);
    }

    /// Whether the model that did not load names files it may not read.
    pub(super) fn reads_refused(&self) -> bool {
        let refused =
            |(f, place): (&PathBuf, &Place)| *place == Place::Refused && !self.is_allowed(f);
        self.refused.iter().any(refused)
    }

    /// Ask about what the model just opened from `path` may not read.
    pub(super) fn ask_after_opening(&mut self, path: &str) {
        let refused = std::mem::take(&mut self.refused);
        self.allowed.declined.clear();
        if self.error.is_some() {
            self.ask_to_read(&refused, Some(path.into()));
        }
    }

    /// Ask about files an edit of the open model names and it may not
    /// read.
    pub(super) fn ask_after_edits(&mut self) {
        if self.modal.is_none() && self.session.is_some() {
            self.ask_to_read(&reading::current().reads(), None);
        }
    }

    /// The question, while it is pending.
    pub(super) fn allow_reading_dialog(&mut self, ctx: &egui::Context) {
        let Some(Modal::AllowReading { files, .. }) = self.modal.clone() else {
            return;
        };
        let folders: BTreeSet<PathBuf> = files.iter().map(|f| folder_of(f)).collect();
        let mut answer = None;
        egui::Modal::new(egui::Id::new("allow-reading")).show(ctx, |ui| {
            ui.heading("This model reads files outside its folder");
            for f in &files {
                ui.monospace(shown(f));
            }
            ui.add_space(4.0);
            ui.label(match folders.len() {
                1 => "Allow models to read this folder, and those inside it?",
                _ => "Allow models to read these folders, and those inside them?",
            });
            for f in &folders {
                ui.monospace(shown(f));
            }
            ui.weak(
                "What a model reads can end up in its results: allow it for models you trust. \
                 Kept in the app's settings (Files…).",
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Allow").clicked() {
                    answer = Some(true);
                }
                if ui.button("Don't allow").clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(allow) = answer {
            self.answer_reading(ctx, allow);
        }
    }

    pub(super) fn answer_reading(&mut self, ctx: &egui::Context, allow: bool) {
        let Some(Modal::AllowReading { files, .. }) = &self.modal else {
            return;
        };
        let folders: BTreeSet<PathBuf> = files.iter().map(|f| folder_of(f)).collect();
        if allow {
            for f in &folders {
                self.log.info(format!("Models may now read {}", shown(f)));
            }
            let mut all = self.allowed.folders.clone();
            all.extend(folders);
            self.set_allowed_read(ctx, all);
        } else {
            self.allowed.declined.extend(folders);
            self.modal = None;
        }
    }

    /// "Files…": the folders models may read besides their own projects.
    pub(super) fn files_menu(&mut self, ui: &mut egui::Ui) {
        let mut remove = None;
        ui.menu_button("Files…", |ui| {
            ui.label("Folders models may read besides their own");
            if self.allowed.folders.is_empty() {
                ui.weak("None: a model asks when it needs one");
            }
            for (k, f) in self.allowed.folders.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.monospace(shown(f));
                    if ui
                        .button("Remove")
                        .on_hover_text("Ask again when a model reads it")
                        .clicked()
                    {
                        remove = Some(k);
                    }
                });
            }
            ui.separator();
            self.programs_allowed(ui);
        })
        .response
        .on_hover_text(
            "Which files outside its own folder a model may read, and which plugins may run \
             programs",
        );
        if let Some(k) = remove {
            let mut folders = self.allowed.folders.clone();
            folders.remove(k);
            self.set_allowed_read(&ui.ctx().clone(), folders);
        }
    }
}
