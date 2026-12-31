//! Checking the document on a thread of its own (ADR 0125 point 2): the
//! window never waits for it. Of the versions edited while one is checked,
//! the newest is checked next.

use simsandbox_core::reading;
use simsandbox_core::registry::Registry;
use simsandbox_file::compose;
use simsandbox_file::ModelFile;
use simsandbox_session::edit_use::Edited;
use simsandbox_session::offers::{offers, Offer, Running};
use simsandbox_session::problems::{of_failed, Problem};
use simsandbox_session::renames::Renames;
use simsandbox_session::Session;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::time::Duration;

/// A version being checked.
pub struct Check {
    done: Receiver<Verdict>,
    /// Which version of the document it is.
    pub revision: u64,
    /// It, and the running model when the two were last brought together.
    pub file: ModelFile,
    pub run: ModelFile,
}

/// A version that works, its studies not run yet, or why it does not: every
/// problem, with what is offered for it (ADR 0125 point 7).
pub type Verdict = Result<Box<Session>, Vec<(Problem, Vec<Offer>)>>;

/// What runs beside the version checked, to tell what was edited: what its
/// blocks were called in it, and its used files. `None` if nothing does.
pub type Beside = Option<(Renames, Edited)>;

impl Check {
    /// Check `file`, whose used files are `edited`, in `folder`.
    pub fn start(
        (file, run): (ModelFile, ModelFile),
        revision: u64,
        registry: &Registry,
        (folder, edited): (Option<PathBuf>, Edited),
        beside: Beside,
    ) -> Self {
        let (tx, done) = mpsc::channel();
        let (checked, running, registry) = (file.clone(), run.clone(), registry.clone());
        // What it names and may not read is asked about (ADR 0092).
        let reading = reading::current();
        std::thread::Builder::new()
            .name("check".into())
            .spawn(move || {
                reading::set(reading);
                compose::set_edited(edited);
                let folder = folder.as_deref();
                let loaded = simsandbox_session::study::without_running_studies(|| {
                    Session::load_in("check", &checked.to_json(), &registry, folder)
                });
                let verdict = match loaded {
                    Ok(session) => Ok(Box::new(session)),
                    Err(e) => {
                        let found = of_failed(&checked, &registry, folder, e);
                        let run = beside.as_ref().map(|(renames, edited)| Running {
                            file: &running,
                            edited,
                            renames,
                        });
                        let offered = offers(&checked, &found, &registry, folder, run);
                        Err(found.into_iter().zip(offered).collect())
                    }
                };
                let _ = tx.send(verdict);
            })
            .expect("the checking thread starts");
        Self {
            done,
            revision,
            file,
            run,
        }
    }

    /// What came of it, waiting up to `wait`, or until it is done.
    pub fn verdict(&self, wait: Option<Duration>) -> Option<Verdict> {
        let stopped = || {
            let p = Problem {
                message: "checking the model stopped unexpectedly".into(),
                ..Default::default()
            };
            Err(vec![(p, Vec::new())])
        };
        match wait {
            None => Some(self.done.recv().unwrap_or_else(|_| stopped())),
            Some(d) if d.is_zero() => match self.done.try_recv() {
                Ok(v) => Some(v),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(stopped()),
            },
            Some(d) => match self.done.recv_timeout(d) {
                Ok(v) => Some(v),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => Some(stopped()),
            },
        }
    }
}
