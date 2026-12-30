//! Marking every tracked source of a worktree as changed now.
//!
//! Why: cargo, make and most build tools decide what to rebuild from file
//! modification times. A worktree that is reused, or that gets a build folder
//! made in another tree, holds outputs whose times say nothing true about its
//! sources: a file reset to an older version can carry a time older than the
//! output built from its newer version, and the tool then keeps the stale
//! output. A stale build could pass a check it should fail. Setting every
//! tracked file's time to now makes each output older than every source, so
//! the project's own code always rebuilds; only outputs whose inputs live
//! outside the worktree (third-party dependencies) are carried over.
//!
//! Known limits: on a file system that keeps whole or two-second times
//! (HFS+, FAT) the times are set 2 to 4 seconds ahead, so a build in that
//! window rebuilds the project once more (cost only). On Windows a tracked
//! file's link count is not read; a reuse rebuilds the index there, which
//! writes every file anew and breaks such a link anyway.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::{Workspace, WorkspaceManager, canonical};
use crate::error::WorkspaceError;

/// What [`WorkspaceManager::mark_sources_changed`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcesMarked {
    /// Tracked regular files whose time was set.
    pub files: usize,
    /// The time they were set to.
    pub at: SystemTime,
}

impl WorkspaceManager {
    /// Set the modification time of every tracked regular file in `ws` to
    /// now, then refresh the index so `git status` stays clean. Links and
    /// submodules are left alone (a link's time is not its target's, and a
    /// submodule is its own repository). Git runs with the admin directory
    /// recorded at creation, never through the worker-writable `.git` file.
    ///
    /// Call it only while no process runs in the worktree: a time set under
    /// a running build is not a time that build saw.
    pub fn mark_sources_changed(&self, ws: &Workspace) -> Result<SourcesMarked, WorkspaceError> {
        let admin = ws_admin(ws)?;
        let listing = self.git.run(
            ws.root(),
            in_tree(&admin, ws.root(), &["ls-files", "-z", "--stage"]),
        )?;
        let files = regular_files(&listing, ws.root())?;
        for path in &files {
            refuse_shared_inode(path)?;
        }
        let at = settle(&files, SystemTime::now(), set_mtime, modified)?;
        self.git.run(
            ws.root(),
            in_tree(&admin, ws.root(), &["update-index", "--refresh", "-q"]),
        )?;
        Ok(SourcesMarked {
            files: files.len(),
            at,
        })
    }
}

/// The admin directory `ws` recorded, canonical.
pub(super) fn ws_admin(ws: &Workspace) -> Result<PathBuf, WorkspaceError> {
    let admin = ws.admin_dir().ok_or_else(|| WorkspaceError::GitOutput {
        args: "worktree gitlink".into(),
        detail: format!(
            "the recorded gitlink {:?} names no admin directory",
            ws.gitlink()
        ),
    })?;
    canonical(&admin)
}

/// Git arguments that act on the tree at `root` through `admin`, followed by
/// `args`. Hooks, drivers and the file system monitor are already off in
/// every [`crate::git::Git`] call.
pub(super) fn in_tree(admin: &Path, root: &Path, args: &[&str]) -> Vec<std::ffi::OsString> {
    let mut all: Vec<std::ffi::OsString> = vec![
        "--git-dir".into(),
        admin.as_os_str().to_owned(),
        "--work-tree".into(),
        root.as_os_str().to_owned(),
    ];
    all.extend(args.iter().map(std::ffi::OsString::from));
    all
}

/// The regular files in a `ls-files -z --stage` listing: modes 100644 and
/// 100755 (120000 is a link, 160000 a submodule). Paths are taken as raw
/// bytes on Unix, so a name that is not UTF-8 is marked too; elsewhere such
/// a name is an error (git writes UTF-8 there), never skipped.
fn regular_files(listing: &[u8], root: &Path) -> Result<Vec<PathBuf>, WorkspaceError> {
    let mut files = Vec::new();
    for entry in listing.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let Some(tab) = entry.iter().position(|b| *b == b'\t') else {
            continue;
        };
        let (meta, rel) = (&entry[..tab], &entry[tab + 1..]);
        let mode = meta.split(|b| *b == b' ').next().unwrap_or_default();
        if mode != b"100644" && mode != b"100755" {
            continue;
        }
        files.push(root.join(path_from_bytes(rel)?));
    }
    Ok(files)
}

#[cfg(unix)]
fn path_from_bytes(rel: &[u8]) -> Result<PathBuf, WorkspaceError> {
    use std::os::unix::ffi::OsStrExt;
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(rel)))
}

#[cfg(not(unix))]
fn path_from_bytes(rel: &[u8]) -> Result<PathBuf, WorkspaceError> {
    std::str::from_utf8(rel)
        .map(PathBuf::from)
        .map_err(|_| WorkspaceError::GitOutput {
            args: "ls-files -z --stage".into(),
            detail: format!(
                "a tracked path is not UTF-8: {:?}",
                String::from_utf8_lossy(rel)
            ),
        })
}

/// A tracked file with more than one link shares its contents with a path
/// outside git's view: a write the next worker makes would reach it too.
#[cfg(unix)]
pub(super) fn refuse_shared_inode(path: &Path) -> Result<(), WorkspaceError> {
    use std::os::unix::fs::MetadataExt;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && meta.nlink() > 1 => Err(WorkspaceError::io(
            path,
            std::io::Error::other(format!(
                "a tracked file has {} links; its contents are shared with another path",
                meta.nlink()
            )),
        )),
        _ => Ok(()),
    }
}

#[cfg(not(unix))]
pub(super) fn refuse_shared_inode(_path: &Path) -> Result<(), WorkspaceError> {
    Ok(())
}

/// Set every file's time to `now`, read every time back, and when the file
/// system cut any (HFS+ keeps whole seconds, FAT two seconds, and an equal
/// time counts as up to date), set them all again past the next even second
/// and check again. Returns the time set; an error when the file system
/// still keeps a time older than it.
fn settle(
    files: &[PathBuf],
    now: SystemTime,
    mut set: impl FnMut(&Path, SystemTime) -> Result<(), WorkspaceError>,
    mut read: impl FnMut(&Path) -> Result<Option<SystemTime>, WorkspaceError>,
) -> Result<SystemTime, WorkspaceError> {
    let mut at = now;
    for round in 0..2 {
        for path in files {
            set(path, at)?;
        }
        let mut cut = None;
        for path in files {
            if let Some(kept) = read(path)?
                && kept < at
            {
                cut = Some(path.clone());
                break;
            }
        }
        let Some(path) = cut else {
            return Ok(at);
        };
        if round == 1 {
            return Err(WorkspaceError::io(
                &path,
                std::io::Error::other("the file system keeps a time older than the one set"),
            ));
        }
        at = past_next_even_second(now);
    }
    Ok(at)
}

fn set_mtime(path: &Path, at: SystemTime) -> Result<(), WorkspaceError> {
    // A tracked path that is not a plain file on disk (a deleted file, a
    // directory in its place) has no time to set; the status check that
    // follows a reuse reports it.
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(WorkspaceError::io(path, e)),
    }
    // Opened without following a link, and refused when another path
    // shares the file: the time is set on what was checked.
    let file = crate::nofollow::open_plain(path, true).map_err(|e| WorkspaceError::io(path, e))?;
    file.set_times(std::fs::FileTimes::new().set_modified(at).set_accessed(at))
        .map_err(|e| WorkspaceError::io(path, e))
}

/// The file's time; `None` when it is not a plain file (nothing was set).
fn modified(path: &Path) -> Result<Option<SystemTime>, WorkspaceError> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => meta
            .modified()
            .map(Some)
            .map_err(|e| WorkspaceError::io(path, e)),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(WorkspaceError::io(path, e)),
    }
}

/// Two seconds past the first even second after `at`: a time any file
/// system with whole or two-second times keeps exactly, and later than any
/// time it kept for a file written at or before `at`.
fn past_next_even_second(at: SystemTime) -> SystemTime {
    let secs = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    let even = (secs / 2 + 1) * 2;
    SystemTime::UNIX_EPOCH + Duration::from_secs(even + 2)
}

#[cfg(test)]
#[path = "source_times_tests.rs"]
mod tests;
