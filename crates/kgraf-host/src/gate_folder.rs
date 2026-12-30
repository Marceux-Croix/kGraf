//! The check folder of one gate: made, and its build folder cloned from the
//! warm one, once; reused by each later check of the same gate.
//!
//! A gate's checks run in sequence. A new folder per check wrote a full build
//! tree per check (a clone of the warm folder, or a cold build), which is file
//! churn that grows with the number of checks. Here the folder, and so its
//! cargo `target`, lives for the gate: cargo keeps different feature sets
//! apart inside one folder, and the second check starts from what the first
//! built.
//!
//! What a check could read as input is reset between checks: the temporary
//! folder (with the tool homes in it) is emptied, and any other entry a check
//! wrote beside `tmp` and `target` is removed. A gate never shares a folder
//! with another gate or with a check that runs beside it: the value is held
//! by `&mut` for one gate's sequence, and each gate makes its own (one live
//! user of a build folder, decision 0060).

use kgraf_sandbox::{CheckFolder, Workspace};
use std::path::{Path, PathBuf};

/// A gate's folder, made on first use.
pub(crate) struct GateFolder {
    /// The user's build folder that a new folder's `debug` profile is cloned from.
    warm: Option<PathBuf>,
    held: Option<Held>,
    /// How many times the warm folder was cloned (a test reads it).
    #[cfg_attr(not(test), allow(dead_code))]
    clones: usize,
}

struct Held {
    folder: CheckFolder,
    /// The workspace the folder was made for.
    root: PathBuf,
    /// Whether `target` was there when the last check began: one that was
    /// and is gone was removed between checks.
    target_seen: bool,
}

/// One check's view of the folder.
pub(crate) struct Prepared {
    pub path: PathBuf,
    pub tmp: PathBuf,
    pub target: PathBuf,
    /// A line for a failing check's output when its build folder did not
    /// start as it should, or empty.
    pub build_note: String,
}

fn is_real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

impl GateFolder {
    pub(crate) fn new(warm: Option<&Path>) -> Self {
        Self {
            warm: warm.map(Path::to_path_buf),
            held: None,
            clones: 0,
        }
    }

    /// How many times the warm folder was cloned.
    #[cfg(test)]
    pub(crate) fn clones(&self) -> usize {
        self.clones
    }

    /// The folder for the next check of `ws`: the held one, reset, or a new
    /// one when there is none or it cannot be reused (said in the note).
    pub(crate) fn prepare(&mut self, ws: &Workspace) -> Result<Prepared, String> {
        let mut why_fresh = None;
        if let Some(held) = &mut self.held {
            match Self::reuse(held, ws) {
                Ok(()) => return Ok(Self::view(held, String::new())),
                Err(why) => why_fresh = Some(why),
            }
        }
        // Dropped first: one live folder per gate.
        self.held = None;
        let folder =
            CheckFolder::create(ws).map_err(|e| format!("cannot make the check's folder: {e}"))?;
        let mut note = String::new();
        if let Some(why) = &why_fresh {
            note = format!(
                "\n[build] the check built in a new build folder: the gate's folder could not be reused: {why}"
            );
        }
        // Only the `debug` profile, the one a check's `cargo test` and `cargo
        // build` use: a clone costs one call per file, and a user's `target/`
        // also holds release builds, other targets and documentation.
        if let Some(warm) = self.warm.as_ref().map(|w| w.join("debug")) {
            self.clones += 1;
            if let Err(e) = kgraf_sandbox::clone_target_dir(&warm, &folder.target().join("debug")) {
                note.push_str(&format!(
                    "\n[build] the check built cold: its build folder could not start from {}: {e}",
                    warm.display()
                ));
            }
        }
        let held = self.held.insert(Held {
            target_seen: is_real_dir(&folder.target()),
            folder,
            root: ws.root().to_path_buf(),
        });
        Ok(Self::view(held, note))
    }

    fn view(held: &Held, build_note: String) -> Prepared {
        Prepared {
            path: held.folder.path().to_path_buf(),
            tmp: held.folder.tmp(),
            target: held.folder.target(),
            build_note,
        }
    }

    /// Empty what the last check wrote, keeping `target`. The error names
    /// what is wrong with the folder.
    fn reuse(held: &mut Held, ws: &Workspace) -> Result<(), String> {
        if held.root != ws.root() {
            return Err("it was made for another workspace".into());
        }
        let path = held.folder.path();
        if !is_real_dir(path) {
            return Err(format!("{} is gone", path.display()));
        }
        let target = held.folder.target();
        // A `target` that is not a real folder (a link, a file) is never
        // reused: a link would make the next check build into, and read from,
        // what it points at.
        if std::fs::symlink_metadata(&target).is_ok() && !is_real_dir(&target) {
            return Err(format!("{} is not a folder", target.display()));
        }
        if held.target_seen && !is_real_dir(&target) {
            return Err(format!("{} is gone", target.display()));
        }
        let tmp = held.folder.tmp();
        let entries = std::fs::read_dir(path).map_err(|e| format!("cannot read it: {e}"))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("cannot read it: {e}"))?;
            let p = entry.path();
            if p == target || p == tmp {
                continue;
            }
            remove_entry(&p).map_err(|e| format!("cannot remove {}: {e}", p.display()))?;
        }
        // `tmp` is the check's `TMPDIR` and tool homes: whatever the last
        // check left there could steer this one.
        if std::fs::symlink_metadata(&tmp).is_ok() {
            remove_entry(&tmp).map_err(|e| format!("cannot empty {}: {e}", tmp.display()))?;
        }
        std::fs::create_dir(&tmp).map_err(|e| format!("cannot make {}: {e}", tmp.display()))?;
        held.target_seen = is_real_dir(&target);
        Ok(())
    }
}

/// Remove a file, a link (never what it points at) or a folder.
fn remove_entry(p: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(p)?.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

#[cfg(test)]
#[path = "gate_folder_tests.rs"]
mod tests;
