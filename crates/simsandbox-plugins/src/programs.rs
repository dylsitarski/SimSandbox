//! Which packages' programs may run on this machine (ADR 0126 point 2):
//! those the user allowed, by what the package holds, and where each
//! program is.
//!
//! The answers are in one file of the user's settings, read by the app,
//! the command line and Python alike. No model, manifest or project folder
//! can change them.

use serde::{Deserialize, Serialize};
use simsandbox_core::reading;
use simsandbox_file::packages::blocks::Process;
use simsandbox_file::packages::{files, Manifest};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The folder of the user's settings, in place of the system's.
pub const VARIABLE: &str = "SIMSANDBOX_SETTINGS";

/// A package allowed to run its program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Allowed {
    /// Its name and version when it was allowed, for people.
    pub package: String,
    /// The digest of every file in it: allowed wherever it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contents: Option<String>,
    /// In place of `contents`, the folder that is allowed whatever it
    /// holds, for a package being written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// The program found for it; absent for one in the package itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    format: u32,
    allowed: Vec<Allowed>,
}

/// The folder of the answers for the rest of this process, whatever the
/// system says: for tests, which are not to touch a user's.
pub fn keep_settings_in(folder: PathBuf) {
    let _ = CHOSEN.set(folder);
}

static CHOSEN: OnceLock<PathBuf> = OnceLock::new();

/// The file the answers are in.
pub fn settings_file() -> Result<PathBuf, String> {
    let at = |v: &str| {
        let p = std::env::var_os(v).map(PathBuf::from);
        p.filter(|p| p.is_absolute())
    };
    let folder = CHOSEN.get().cloned().or_else(|| at(VARIABLE)).or_else(|| {
        let base = if cfg!(windows) {
            at("APPDATA")?
        } else if cfg!(target_os = "macos") {
            at("HOME")?.join("Library").join("Application Support")
        } else {
            at("XDG_CONFIG_HOME").or_else(|| Some(at("HOME")?.join(".config")))?
        };
        Some(base.join("simsandbox"))
    });
    folder
        .map(|f| f.join("programs.json"))
        .ok_or_else(|| format!("no folder for settings: set {VARIABLE} to one, in full"))
}

/// What is allowed on this machine.
pub fn allowed() -> Result<Vec<Allowed>, String> {
    let file = settings_file()?;
    let wrong = |e: &dyn std::fmt::Display| format!("{}: {e}", file.display());
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(wrong(&e)),
    };
    let s: Settings = serde_json::from_str(&text).map_err(|e| wrong(&e))?;
    match s.format {
        1 => Ok(s.allowed),
        n => Err(wrong(&format!(
            "format {n} is not known to this version (1)"
        ))),
    }
}

fn write(allowed: Vec<Allowed>) -> Result<(), String> {
    let file = settings_file()?;
    let wrong = |e: std::io::Error| format!("{}: {e}", file.display());
    let settings = Settings { format: 1, allowed };
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(wrong)?;
    }
    // Whole or not at all.
    let new = file.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&new, text + "\n").map_err(wrong)?;
    std::fs::rename(&new, &file).map_err(wrong)
}

/// A package whose code is a program.
#[derive(Debug, Clone)]
pub struct Package {
    /// Its name and version.
    pub label: String,
    /// In full, links followed.
    pub folder: PathBuf,
    pub process: Process,
}

impl Package {
    /// The package in `folder`, if its code is a program.
    pub fn of(m: &Manifest, folder: &Path) -> Option<Self> {
        Some(Self {
            label: format!("{} {}", m.name, m.version),
            folder: full(folder),
            process: m.code.as_ref()?.process.clone()?,
        })
    }

    /// The package in `folder`, which runs a program.
    pub fn read(folder: &Path) -> Result<Self, String> {
        let m = reading::with(reading::Context::open(Some(folder), &[]), || {
            Manifest::of(".", Some(folder))
        })?;
        Self::of(&m, folder).ok_or_else(|| {
            format!(
                "{} {} runs no program: it needs no permission",
                m.name, m.version
            )
        })
    }

    /// Everything in it, named from its folder, its manifest first.
    pub fn files(&self) -> Result<Vec<String>, String> {
        let mut all = files::all(&self.folder)?;
        all.sort_by_key(|f| f != simsandbox_file::packages::MANIFEST);
        Ok(all)
    }

    /// The digest of everything in it.
    pub fn contents(&self) -> Result<String, String> {
        Ok(files::digest(&self.folder, &files::all(&self.folder)?))
    }

    /// The program it names, on this machine.
    fn find(&self) -> Result<PathBuf, String> {
        if let Some(own) = self.process.own_file() {
            let at = self.folder.join(own);
            // Compilers on Windows add `.exe`: one manifest names both.
            let exe = self.folder.join(format!("{own}.exe"));
            return if cfg!(windows) && exe.is_file() {
                Ok(exe)
            } else if at.is_file() {
                Ok(at)
            } else {
                Err(format!(
                    "{} needs {}: {own} is not in its folder",
                    self.label, self.process.needs
                ))
            };
        }
        look_up(&self.process.program).ok_or_else(|| self.missing(&self.process.program))
    }

    fn missing(&self, program: &str) -> String {
        format!(
            "{} needs {}: '{program}' is not found here",
            self.label, self.process.needs
        )
    }

    /// Whether its program may run here.
    pub fn standing(&self) -> Result<Standing, String> {
        let contents = self
            .contents()
            .map_err(|e| format!("{}: {e}", self.label))?;
        let all = allowed()?;
        let missing = |e: String| Ok(Standing::Missing(e));
        let found = all.iter().find(|a| match &a.folder {
            Some(f) => *f == self.folder,
            None => a.contents.as_ref() == Some(&contents),
        });
        if let Some(a) = found {
            return match &a.program {
                Some(p) if p.is_file() => Ok(Standing::Allowed(p.clone())),
                Some(p) => missing(format!(
                    "{} (allow it again to look for another)",
                    self.missing(&p.display().to_string())
                )),
                None => self.find().map(Standing::Allowed).or_else(missing),
            };
        }
        // One missing first: allowing would only ask for it next.
        let program = match self.find() {
            Ok(p) => p,
            Err(e) => return missing(e),
        };
        if reading::current().allows_program(&self.folder) {
            return Ok(Standing::Allowed(program));
        }
        match all.iter().any(|a| a.package == self.label) {
            true => Ok(Standing::Changed(program)),
            false => Ok(Standing::New(program)),
        }
    }

    /// The program it may run here; else why not and what to do.
    pub fn permitted(&self) -> Result<PathBuf, String> {
        let (why, program) = match self.standing()? {
            Standing::Allowed(p) => return Ok(p),
            Standing::Missing(why) => return Err(why),
            Standing::New(p) => ("is not allowed to run here", p),
            Standing::Changed(p) => ("is not what was allowed to run here under that name", p),
        };
        Err(format!(
            "{} {why}: it would run {}. To allow it, as you would install a program: simsandbox \
             plugin allow {}",
            self.label,
            program.display(),
            quoted(&relative(&self.folder)),
        ))
    }
}

/// Whether a package's program may run here, and which that is.
#[derive(Debug, Clone, PartialEq)]
pub enum Standing {
    Allowed(PathBuf),
    /// Never allowed.
    New(PathBuf),
    /// One of its name and version was, which held something else.
    Changed(PathBuf),
    /// The program is not there: what to do.
    Missing(String),
}

/// `path` in full, links followed, as people and programs write it.
fn full(path: &Path) -> PathBuf {
    reading::shown(&reading::resolve(path)).into()
}

/// A path as it is typed after a command.
fn quoted(path: &Path) -> String {
    let p = reading::shown(path);
    match p.contains(' ') {
        true => format!("\"{p}\""),
        false => p,
    }
}

/// `path` from the folder the user is in, if it is under it.
fn relative(path: &Path) -> PathBuf {
    match path.strip_prefix(full(Path::new("."))) {
        Ok(p) if p.as_os_str().is_empty() => ".".into(),
        Ok(p) => p.into(),
        Err(_) => path.into(),
    }
}

/// Where the program `name` is, by the system's `PATH`. Python goes by
/// either of its names, as Windows and its virtual environments have
/// `python` only.
fn look_up(name: &str) -> Option<PathBuf> {
    let names = match name {
        "python3" | "python" if cfg!(windows) => vec!["python", "python3"],
        "python3" => vec!["python3", "python"],
        "python" => vec!["python", "python3"],
        n => vec![n],
    };
    let folders = std::env::var_os("PATH")?;
    let folders: Vec<PathBuf> = std::env::split_paths(&folders)
        .filter(|f| f.is_absolute())
        .collect();
    names.iter().find_map(|n| {
        folders.iter().find_map(|f| {
            let at = match cfg!(windows) && !n.to_lowercase().ends_with(".exe") {
                true => f.join(format!("{n}.exe")),
                false => f.join(n),
            };
            runs(&at).then_some(at)
        })
    })
}

/// Whether `path` is a program. Windows has empty files named like Python
/// that open its shop.
fn runs(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file() && meta.len() > 0
    }
}

/// Allow the package in `folder` to run its program: `program`, else the
/// one found for it. Its contents, or with `while_changing` its folder
/// whatever it will hold. In place of what was allowed of the same.
pub fn allow(
    folder: &Path,
    program: Option<&Path>,
    while_changing: bool,
) -> Result<Allowed, String> {
    let p = Package::read(folder)?;
    let program = match (program, p.process.own_file()) {
        (Some(_), Some(own)) => {
            return Err(format!(
                "{} runs {own}, a file of its own: no other program can be chosen",
                p.label
            ))
        }
        (Some(chosen), None) => {
            // Not where a link leads: an environment's Python is one.
            let at =
                std::path::absolute(chosen).map_err(|e| format!("{}: {e}", chosen.display()))?;
            if !runs(&at) {
                return Err(format!("{} is not a program", at.display()));
            }
            Some(at)
        }
        (None, None) => Some(p.find()?),
        (None, Some(_)) => p.find().map(|_| None)?,
    };
    let new = Allowed {
        package: p.label.clone(),
        contents: match while_changing {
            true => None,
            false => Some(p.contents()?),
        },
        folder: while_changing.then(|| p.folder.clone()),
        program,
    };
    let mut all = allowed()?;
    all.retain(|a| a.folder.as_ref() != Some(&p.folder) && !same(a, &new));
    all.push(new.clone());
    write(all)?;
    Ok(new)
}

/// Take back one of [`allowed`].
pub fn take_back(one: &Allowed) -> Result<(), String> {
    let mut all = allowed()?;
    all.retain(|a| a != one);
    write(all)
}

fn same(a: &Allowed, b: &Allowed) -> bool {
    a.contents.is_some() && a.contents == b.contents
}

/// Take back what was allowed of `what`: a package's folder, or its name
/// as [`allowed`] gives it, with or without its version. What was taken
/// back.
pub fn disallow(what: &str) -> Result<Vec<Allowed>, String> {
    let here = full(Path::new(what));
    let package = Package::read(Path::new(what)).ok();
    let contents = package.as_ref().and_then(|p| p.contents().ok());
    let meant = |a: &Allowed| {
        a.package == what
            || a.package.rsplit_once(' ').is_some_and(|(n, _)| n == what)
            || a.folder.as_ref() == Some(&here)
            || (contents.is_some() && a.contents == contents)
    };
    let (gone, kept): (Vec<Allowed>, Vec<Allowed>) = allowed()?.into_iter().partition(meant);
    if gone.is_empty() {
        return Err(format!(
            "nothing of '{what}' is allowed: name a package as `plugin allowed` lists it, or its \
             folder"
        ));
    }
    write(kept)?;
    Ok(gone)
}
