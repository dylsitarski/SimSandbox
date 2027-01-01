//! What a package holds (ADR 0126 point 2): the program of one is allowed
//! by its contents, and they are in the hash of a model that uses it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime};

/// Every file of the package in `folder`, by its path in it with `/`, in
/// order. Links are listed, not followed; one that leads outside is an
/// error.
pub fn all(folder: &Path) -> Result<Vec<String>, String> {
    let shown = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    let root = folder.canonicalize().map_err(|e| shown(folder, e))?;
    let mut found = Vec::new();
    let mut left = vec![(folder.to_path_buf(), String::new())];
    while let Some((at, before)) = left.pop() {
        for entry in std::fs::read_dir(&at).map_err(|e| shown(&at, e))? {
            let entry = entry.map_err(|e| shown(&at, e))?;
            let path = entry.path();
            let name = entry.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| format!("{}: its name is not Unicode", path.display()))?;
            let name = format!("{before}{name}");
            let kind = entry.file_type().map_err(|e| shown(&path, e))?;
            if kind.is_dir() {
                left.push((path, format!("{name}/")));
                continue;
            }
            if kind.is_symlink() && !path.canonicalize().is_ok_and(|t| t.starts_with(&root)) {
                return Err(format!(
                    "'{name}' is a link that leads out of the package: put the file itself there"
                ));
            }
            found.push(name);
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// The SHA-256 of `files` of the package in `folder` and their names; a
/// file that cannot be read counts as missing.
pub fn digest(folder: &Path, files: &[String]) -> String {
    let mut all = String::new();
    for f in files {
        // A length before a name, so that no name can pass for two.
        all.push_str(&format!("{} {f} {}\n", f.len(), one(&folder.join(f))));
    }
    crate::compose::digest(all.as_bytes())
}

/// The length and time of a file when it was read, and its digest.
type Read = (u64, SystemTime, String);

/// The digest of a file, or of where a link leads. Kept while the file's
/// length and time stay, as a study builds its blocks for every point.
fn one(path: &Path) -> String {
    static KEPT: OnceLock<Mutex<HashMap<PathBuf, Read>>> = OnceLock::new();
    let missing = || "missing".to_string();
    let Ok(meta) = path.symlink_metadata() else {
        return missing();
    };
    if meta.is_symlink() {
        return match std::fs::read_link(path) {
            Ok(to) => format!("link {}", to.display()),
            Err(_) => missing(),
        };
    }
    let kept = KEPT.get_or_init(Mutex::default);
    let time = meta.modified().ok();
    if let Some(time) = time {
        let kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((len, t, d)) = kept.get(path) {
            if (*len, *t) == (meta.len(), time) {
                return d.clone();
            }
        }
    }
    let Ok(bytes) = std::fs::read(path) else {
        return missing();
    };
    let digest = crate::compose::digest(&bytes);
    // One just written could be written again at the same time by the
    // clock of its disk.
    if let Some(time) = time.filter(|t| {
        t.elapsed()
            .is_ok_and(|passed| passed > Duration::from_secs(3))
    }) {
        kept.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.to_path_buf(), (meta.len(), time, digest.clone()));
    }
    digest
}
