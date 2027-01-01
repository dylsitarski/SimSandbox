//! What a model may read (ADR 0092), and whether its plugins' programs may
//! start (ADR 0126): the load context of a thread.
//!
//! A model file names other files: models it uses, data, meshes. The
//! context says from which folder relative names are found, and which
//! folders any name may lead into, after following links: the *project
//! folder* of the model opened, and the folders the user granted. A path
//! elsewhere is refused. Every path a model names goes through [`find`]
//! (or [`read`]), which also notes it for `check` to list.
//!
//! The context is the thread's, so that blocks built deep inside a load
//! read by the same rule without it being passed through every
//! constructor. Code that loads models on a thread of its own takes the
//! context along ([`current`], [`with`]). Without one the rule is no
//! wider: a folder given is then the project, and without any folder
//! nothing can be read.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// The file that marks a project folder: the models at or below it read
/// each other's files.
pub const MARKER: &str = "simsandbox.project.json";

/// Folders granted headless, besides `--allow-read`: a list as in `PATH`.
pub const VARIABLE: &str = "SIMSANDBOX_READ";

/// The folders granted by [`VARIABLE`].
pub fn granted_by_environment() -> Vec<PathBuf> {
    std::env::var_os(VARIABLE)
        .map(|v| std::env::split_paths(&v).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

/// Why a path may be read, or that it may not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Inside the project folder.
    Project,
    /// Inside a folder the user granted.
    Granted,
    /// In neither.
    Refused,
}

impl Place {
    pub fn name(self) -> &'static str {
        match self {
            Place::Project => "project",
            Place::Granted => "granted",
            Place::Refused => "refused",
        }
    }
}

/// Paths a model named, links followed, and where each is.
pub type Reads = BTreeMap<PathBuf, Place>;

/// Where a model's files are found and which it may read.
#[derive(Debug, Clone, Default)]
pub struct Context {
    folder: Option<PathBuf>,
    /// Whether a model was opened here, in a folder or in none: a folder
    /// entered later is one of its used models', which gives no rights.
    opened: bool,
    /// Links followed, as are the granted folders.
    project: Option<PathBuf>,
    granted: Vec<PathBuf>,
    /// Shared with the context's copies on other threads.
    reads: Arc<Mutex<Reads>>,
    /// Whether models are loaded to be run, not to be looked at: only then
    /// may a program start.
    computing: bool,
    /// Packages whose programs the user allowed for this command, links
    /// followed.
    programs: Vec<PathBuf>,
    /// The programs that cannot run here, as [`Context::reads`].
    unavailable: Arc<Mutex<Unavailable>>,
}

/// What blocks of plugins that run a program would need to run here, by
/// package and reason.
pub type Unavailable = BTreeMap<(String, String), Needed>;

/// Where a package that cannot run here is, and the blocks that need it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Needed {
    pub folder: PathBuf,
    pub blocks: BTreeSet<String>,
}

impl Context {
    /// The context of a model file opened from `folder` (`None`: not
    /// saved), the user having granted `granted`.
    pub fn open(folder: Option<&Path>, granted: &[PathBuf]) -> Self {
        Self {
            folder: folder.map(Into::into),
            opened: true,
            project: folder.map(project_of),
            granted: granted.iter().map(|g| resolve(g)).collect(),
            reads: Arc::default(),
            computing: false,
            programs: Vec::new(),
            unavailable: Arc::default(),
        }
    }

    /// The same, in which models are loaded to be run if `computing`, the
    /// programs of the packages in `folders` allowed.
    pub fn with_programs(self, computing: bool, folders: &[PathBuf]) -> Self {
        Self {
            computing,
            // Its own: what was noted before does not count.
            programs: folders.iter().map(|f| resolve(f)).collect(),
            unavailable: Arc::default(),
            ..self
        }
    }

    /// Whether the user allowed the program of the package in `folder` for
    /// this command.
    pub fn allows_program(&self, folder: &Path) -> bool {
        let folder = resolve(folder);
        self.programs.contains(&folder)
    }

    /// Folders granted before any model is opened.
    pub fn granting(granted: &[PathBuf]) -> Self {
        Self {
            opened: false,
            ..Self::open(None, granted)
        }
    }

    /// The same model with `granted` in place of the folders granted.
    pub fn allowing(&self, granted: &[PathBuf]) -> Self {
        Self {
            granted: granted.iter().map(|g| resolve(g)).collect(),
            ..self.clone()
        }
    }

    /// The folder relative names are found from.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// The folder every name must lead into, unless granted.
    pub fn project(&self) -> Option<&Path> {
        self.project.as_deref()
    }

    pub fn granted(&self) -> &[PathBuf] {
        &self.granted
    }

    /// The paths named so far.
    pub fn reads(&self) -> Reads {
        self.reads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The same model, its files found from `folder`; the first folder
    /// entered is the opened model's.
    fn entering(&self, folder: Option<&Path>) -> Self {
        let mut c = self.clone();
        c.folder = folder.map(Into::into);
        if !self.opened {
            c.opened = true;
            c.project = folder.map(project_of);
        }
        c
    }

    fn place(&self, at: &Path) -> Place {
        if self.project.as_ref().is_some_and(|p| at.starts_with(p)) {
            Place::Project
        } else if self.granted.iter().any(|g| at.starts_with(g)) {
            Place::Granted
        } else {
            Place::Refused
        }
    }
}

thread_local! {
    static CONTEXT: RefCell<Context> = RefCell::default();
    /// Its `computing`, by itself: threads that share a step's work take
    /// only this along.
    static COMPUTING: Cell<bool> = const { Cell::new(false) };
}

/// Whether this thread runs models: only then may a program start (ADR
/// 0126 point 3).
pub fn is_computing() -> bool {
    COMPUTING.get()
}

/// Run models on this thread, which shares the work of one that does.
pub(crate) fn share_computing(computing: bool) {
    COMPUTING.set(computing);
}

/// This thread's context, to take to another.
pub fn current() -> Context {
    Context {
        computing: COMPUTING.get(),
        ..CONTEXT.with(|c| c.borrow().clone())
    }
}

/// Set this thread's context until set again, for a caller that cannot
/// wrap its work in a closure (Python, the app's window); returns the one
/// it replaces.
pub fn set(context: Context) -> Context {
    let computing = COMPUTING.replace(context.computing);
    Context {
        computing,
        ..CONTEXT.with(|c| c.replace(context))
    }
}

/// Run `f` in `context`.
pub fn with<T>(context: Context, f: impl FnOnce() -> T) -> T {
    struct Restore(Context);
    impl Drop for Restore {
        fn drop(&mut self) {
            set(std::mem::take(&mut self.0));
        }
    }
    let _restore = Restore(set(context));
    f()
}

/// Run `f` with relative names found from `folder`: the opened model's,
/// or, while one is being read, the folder of a model it uses.
pub fn in_folder<T>(folder: Option<&Path>, f: impl FnOnce() -> T) -> T {
    with(current().entering(folder), f)
}

/// Run `f` for another model file, opened from `folder`: its own project
/// folder, the same grants.
pub fn opening<T>(folder: Option<&Path>, f: impl FnOnce() -> T) -> T {
    let was = current();
    let context = Context {
        computing: was.computing,
        programs: was.programs,
        unavailable: was.unavailable,
        ..Context::open(folder, &was.granted)
    };
    with(context, f)
}

/// Run `f`, in which models are loaded to be run if `computing`, else to
/// be looked at: no program starts (ADR 0126 point 3).
pub fn computing<T>(computing: bool, f: impl FnOnce() -> T) -> T {
    let context = Context {
        computing,
        ..current()
    };
    with(context, f)
}

/// Note that `block`, of the plugin `package` in `folder`, cannot run here,
/// and why.
pub fn note_unavailable(package: &str, folder: &Path, why: &str, block: &str) {
    let needed = Needed {
        folder: folder.into(),
        blocks: BTreeSet::from([block.to_string()]),
    };
    note_all(&Unavailable::from([((package.into(), why.into()), needed)]));
}

fn note_all(noted: &Unavailable) {
    let context = current();
    let mut all = context
        .unavailable
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    for (k, n) in noted {
        let e = all.entry(k.clone()).or_default();
        e.folder.clone_from(&n.folder);
        e.blocks.extend(n.blocks.iter().cloned());
    }
}

/// What was noted unavailable on this thread since last taken.
pub fn take_unavailable() -> Unavailable {
    let noted = current().unavailable;
    let mut noted = noted.lock().unwrap_or_else(PoisonError::into_inner);
    std::mem::take(&mut *noted)
}

/// Run `f` and also give what was noted unavailable during it; whoever
/// notes around it gets it too.
pub fn noting_unavailable<T>(f: impl FnOnce() -> T) -> (T, Unavailable) {
    let noted = Arc::<Mutex<Unavailable>>::default();
    let context = Context {
        unavailable: Arc::clone(&noted),
        ..current()
    };
    let r = with(context, f);
    let noted = std::mem::take(&mut *noted.lock().unwrap_or_else(PoisonError::into_inner));
    if !noted.is_empty() {
        note_all(&noted);
    }
    (r, noted)
}

/// The folder set by [`in_folder`] on this thread, if any.
pub fn current_folder() -> Option<PathBuf> {
    CONTEXT.with(|c| c.borrow().folder.clone())
}

/// Run `f` and also give the paths models named during it.
pub fn recording<T>(f: impl FnOnce() -> T) -> (T, Reads) {
    let outer = current();
    let inner = Context {
        reads: Arc::default(),
        ..outer.clone()
    };
    let reads = Arc::clone(&inner.reads);
    let r = with(inner, f);
    let reads = std::mem::take(&mut *reads.lock().unwrap_or_else(PoisonError::into_inner));
    outer
        .reads
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .extend(reads.clone());
    (r, reads)
}

/// Where the file a model names `name` is: found from `folder`, else the
/// thread's. An error if it lies outside the project folder and every
/// granted one, whether or not it exists.
pub fn find(name: impl AsRef<Path>, folder: Option<&Path>) -> Result<PathBuf, String> {
    let name = name.as_ref();
    let mut context = current();
    if !context.opened && folder.is_some() {
        context = context.entering(folder);
    }
    let path = match folder.or(context.folder()) {
        _ if name.is_absolute() => name.to_path_buf(),
        Some(f) => f.join(name),
        None => {
            return Err(format!(
                "'{}' is read from the model's folder: save the model first, or give a full path",
                name.display()
            ))
        }
    };
    let at = resolve(&path);
    let place = context.place(&at);
    context
        .reads
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(at.clone(), place);
    if place != Place::Refused {
        return Ok(path);
    }
    let outside = match context.project() {
        Some(p) => format!(
            "{} is outside the model's project folder, {}",
            shown(&at),
            shown(p)
        ),
        None => format!(
            "{} is in no folder allowed, and the model is not saved in one",
            shown(&at)
        ),
    };
    Err(format!(
        "'{}' may not be read: {outside}. To allow it: --allow-read {} \
         (allow_read in Python), or a file {MARKER} in a folder that holds both",
        name.display(),
        shown(at.parent().unwrap_or(&at)),
    ))
}

/// The contents of the file a model names `name` (see [`find`]).
pub fn read(name: impl AsRef<Path>, folder: Option<&Path>) -> Result<Vec<u8>, String> {
    let path = find(name, folder)?;
    std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The project folder of a model saved in `folder`: the nearest at or
/// above it holding [`MARKER`], else `folder` itself.
pub fn project_of(folder: &Path) -> PathBuf {
    let folder = resolve(folder);
    folder
        .ancestors()
        .find(|a| a.join(MARKER).is_file())
        .unwrap_or(&folder)
        .to_path_buf()
}

/// A path as people write it: without the `\\\\?\\` Windows puts before a
/// drive when links are followed.
pub fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.to_string(),
        _ => text,
    }
}

/// `path` in full, links followed; what does not exist of it is taken as
/// written.
pub fn resolve(path: &Path) -> PathBuf {
    let path = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    if let Ok(p) = path.canonicalize() {
        return p;
    }
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let parts: Vec<Component> = full.components().collect();
    for k in (1..parts.len()).rev() {
        let start: PathBuf = parts[..k].iter().collect();
        let Ok(mut at) = start.canonicalize() else {
            continue;
        };
        for c in &parts[k..] {
            match c {
                Component::ParentDir => {
                    at.pop();
                }
                Component::Normal(n) => at.push(n),
                _ => {}
            }
        }
        return at;
    }
    full
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `root/project/{models,data}` and `root/other`, a file in each.
    fn folders(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("ssb-reading-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["project/models", "project/data", "other"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
            std::fs::write(root.join(d).join("a.csv"), d).unwrap();
        }
        resolve(&root)
    }

    fn mark(folder: &Path) {
        std::fs::write(folder.join(MARKER), r#"{"format": 1}"#).unwrap();
    }

    #[test]
    fn a_model_reads_its_own_folder_and_a_project_what_it_holds() {
        let root = folders("project");
        let models = root.join("project/models");
        let absolute = root.join("project/data/a.csv");
        in_folder(Some(&models), || {
            assert_eq!(read("a.csv", None).unwrap(), b"project/models");
            assert!(find("../data/a.csv", None).is_err());
            assert!(find(&absolute, None).is_err());
        });
        mark(&root.join("project"));
        in_folder(Some(&models), || {
            assert_eq!(read("../data/a.csv", None).unwrap(), b"project/data");
            assert!(find(&absolute, None).is_ok());
            let e = find("../../other/a.csv", None).unwrap_err();
            let other = root.join("other");
            assert!(
                e.contains(&format!("--allow-read {}", other.display())),
                "{e}"
            );
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_used_models_folder_gives_no_rights() {
        let root = folders("used");
        let (models, data) = (root.join("project/models"), root.join("project/data"));
        // Even with a marker above it, as a folder granted may have.
        mark(&root);
        mark(&models);
        let granted = vec![data.clone()];
        with(Context::granting(&granted), || {
            in_folder(Some(&models), || {
                in_folder(Some(&data), || {
                    assert!(find("a.csv", None).is_ok());
                    assert!(find("../../other/a.csv", None).is_err());
                });
                // Nor does a folder given to one call.
                assert!(find("a.csv", Some(&root.join("other"))).is_err());
            });
            // A model not saved reads only what is granted.
            in_folder(None, || {
                assert!(find("a.csv", None).unwrap_err().contains("save the model"));
                assert!(find(data.join("a.csv"), None).is_ok());
                assert!(find(models.join("a.csv"), Some(&models)).is_err());
            });
            // Another model opened meanwhile has its own project.
            in_folder(Some(&models), || {
                opening(Some(&root.join("other")), || {
                    assert!(find("a.csv", None).is_ok());
                });
            });
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn without_a_context_a_folder_given_is_the_project() {
        let root = folders("none");
        let other = root.join("other");
        assert!(find("a.csv", Some(&other)).is_ok());
        assert!(find("../project/data/a.csv", Some(&other)).is_err());
        assert!(find(other.join("a.csv"), None).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_missing_file_is_refused_like_any_other() {
        let root = folders("missing");
        in_folder(Some(&root.join("other")), || {
            // Inside: found, for the read to say it is missing.
            assert!(find("no.csv", None).is_ok());
            assert!(read("no.csv", None).unwrap_err().contains("no.csv"));
            for out in [
                "../no.csv",
                "no/../../no.csv",
                "no/../../project/data/a.csv",
            ] {
                assert!(find(out, None).unwrap_err().contains("may not be read"));
            }
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn links_are_followed_first() {
        let root = folders("links");
        let models = root.join("project/models");
        std::os::unix::fs::symlink(root.join("other"), models.join("link")).unwrap();
        in_folder(Some(&models), || {
            assert!(find("link/a.csv", None).is_err());
        });
        with(Context::granting(&[models.join("link")]), || {
            in_folder(Some(&models), || {
                assert_eq!(read("link/a.csv", None).unwrap(), b"other");
            });
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn what_was_named_is_kept() {
        let root = folders("kept");
        in_folder(Some(&root.join("other")), || {
            let ((), reads) = recording(|| {
                let _ = find("a.csv", None);
                let _ = find("../project/data/a.csv", None);
            });
            let want = BTreeMap::from([
                (root.join("other/a.csv"), Place::Project),
                (root.join("project/data/a.csv"), Place::Refused),
            ]);
            assert_eq!(reads, want);
            assert_eq!(current().reads(), want);
        });
        std::fs::remove_dir_all(root).unwrap();
    }
}
