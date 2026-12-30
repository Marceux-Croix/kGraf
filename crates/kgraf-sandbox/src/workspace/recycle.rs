//! Reusing a released worktree, with its build folder, for the next attempt.
//!
//! Why: a fresh worktree per attempt builds cold in its own build folder and
//! deletes that folder at release, so every attempt rewrites a full build
//! tree. On macOS that file churn alone drove the file system event daemon to
//! tens of gigabytes of memory. A released worktree reused for the next
//! attempt keeps its build folder, and with it every third-party output.
//!
//! A reuse is a fresh worktree in every way that matters to the attempt:
//! - It is renamed to the new attempt's name, re-locked by this process, and
//!   gets a fresh scratch folder; only the build folder is carried over.
//! - Its index is made again from the base (a worker could have flagged
//!   entries), it is reset to the wanted base, and everything git does not
//!   track is removed. The build folder lives in the scratch folder, outside the tree.
//! - It is checked as a spare claim is: head at the base, detached, and
//!   `status --ignored` empty. Also: no leftover git lock file, no live process
//!   in it or holding its build folder's lock, and the build folder's
//!   toolchain stamp matching the toolchain now ([`crate::toolchain_stamp`]).
//! - Every tracked source is then marked changed
//!   ([`WorkspaceManager::mark_sources_changed`]), so the project's own code
//!   always rebuilds.
//!
//! Any failed check removes the released worktree and makes a fresh one;
//! [`Reuse::Fresh`] carries the reason, which the caller reports. A worktree
//! in which a process still runs is never deleted under it: it is left for
//! startup cleanup, as [`WorkspaceManager::remove`] leaves a busy one.
//!
//! One build folder still serves one live worktree: the folder moves with
//! the worktree it belongs to and is never shared.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::source_times::{SourcesMarked, in_tree, ws_admin};
use super::tree_state::{STATUS_ARGS, TreeState};
use super::{
    SCRATCH, Workspace, WorkspaceManager, WorkspaceSpec, forget_hold, lock_reason, parse_owner,
    remove_leftover, validate_new_name,
};
use crate::error::WorkspaceError;
use crate::toolchain_stamp::{STAMP_FILE, ToolchainProbe, read_stamp};

/// The build folder's name in a workspace's scratch folder: the shell tool's
/// `CARGO_TARGET_DIR` (decision 0060).
pub const BUILD_DIR: &str = "target";

/// Prefix of the scratch entry that holds a build folder while its worktree
/// is renamed. Not a workspace name (names never start with `.`), so startup
/// cleanup removes one a crash left.
const CARRY_PREFIX: &str = ".carry-";

/// `<scratch>/target`, the workspace's own build folder.
pub fn workspace_build_dir(ws: &Workspace) -> PathBuf {
    ws.scratch().join(BUILD_DIR)
}

/// How [`WorkspaceManager::recycle`] made the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reuse {
    /// The released worktree passed every check and was renamed.
    Reused {
        /// Whether a build folder came with it.
        build_kept: bool,
        /// The sources marked changed.
        sources: SourcesMarked,
        /// The old scratch folder's rest could not be deleted, and why; the
        /// reuse stands, and startup cleanup tries again.
        leftover: Option<String>,
    },
    /// A fresh worktree was made, and why the released one was not used.
    Fresh(String),
}

impl fmt::Display for Reuse {
    /// One trace line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reused {
                build_kept,
                sources,
                ..
            } => write!(
                f,
                "worktree: reused a released worktree{} ({} sources marked changed)",
                if *build_kept {
                    " with its build folder"
                } else {
                    ""
                },
                sources.files
            ),
            Self::Fresh(why) => write!(
                f,
                "worktree: made fresh, released worktree not reused: {why}"
            ),
        }
    }
}

/// A reuse that did not pass, and whether the tree must be left in place.
struct Failed {
    reason: String,
    /// A process still runs in it: never delete it under that process.
    leave: bool,
}

/// A tree that is not provably this process's own: never deleted.
fn not_ours(
    reason: impl Into<String>,
) -> Result<Result<(Workspace, Reuse), Failed>, WorkspaceError> {
    Ok(Err(Failed {
        reason: reason.into(),
        leave: true,
    }))
}

fn failed(reason: impl Into<String>) -> Result<Result<(Workspace, Reuse), Failed>, WorkspaceError> {
    Ok(Err(Failed {
        reason: reason.into(),
        leave: false,
    }))
}

impl WorkspaceManager {
    /// Make the workspace `spec` from `old`, a worktree this process created
    /// and has released, when it passes every check (see the module doc);
    /// otherwise remove `old` and make a fresh one ([`Self::create`]).
    /// `toolchain` names the toolchain a build folder must have been made
    /// with. The error is that of the fresh create; a failed reuse is never
    /// an error, it is [`Reuse::Fresh`] with the reason.
    ///
    /// Call it only for a worktree nothing will continue in: one released
    /// for good, whose attempt was merged or settled.
    pub fn recycle(
        &self,
        old: Workspace,
        spec: &WorkspaceSpec<'_>,
        toolchain: &dyn ToolchainProbe,
    ) -> Result<(Workspace, Reuse), WorkspaceError> {
        validate_new_name(spec.name)?;
        if let Some(branch) = spec.branch {
            self.git
                .run(&self.repo, ["check-ref-format", "--branch", branch])?;
        }
        let mut at = old.root.clone();
        let carry = self.base.join(SCRATCH).join(format!(
            "{CARRY_PREFIX}{}-{}-{}",
            spec.name,
            std::process::id(),
            NEXT_CARRY.fetch_add(1, Ordering::Relaxed)
        ));
        let outcome = self.try_recycle(&old, spec, toolchain, &mut at, &carry);
        let why = match outcome {
            Ok(Ok(done)) => return Ok(done),
            Ok(Err(why)) => why,
            Err(e) => Failed {
                reason: e.to_string(),
                leave: false,
            },
        };
        let mut reason = why.reason;
        if why.leave {
            reason.push_str("; it is left for startup cleanup");
        } else if let Err(e) = self.discard_released(&at, &old, &carry) {
            reason.push_str(&format!("; the released worktree was not removed: {e}"));
        }
        Ok((self.create(spec)?, Reuse::Fresh(reason)))
    }

    /// Every step of a reuse, under the shared scan lock and both path
    /// guards. The outer error is an I/O or git failure; the inner one a
    /// check that did not pass. `at` follows the tree when it is renamed.
    fn try_recycle(
        &self,
        old: &Workspace,
        spec: &WorkspaceSpec<'_>,
        toolchain: &dyn ToolchainProbe,
        at: &mut PathBuf,
        carry: &Path,
    ) -> Result<Result<(Workspace, Reuse), Failed>, WorkspaceError> {
        let target = self.base.join(spec.name);
        let _lock = self.shared()?;
        let _old_guard = self.guard(&old.root)?;
        let _target_guard = self.guard(&target)?;

        let listed = self.list()?;
        if target.symlink_metadata().is_ok() || listed.iter().any(|e| e.path == target) {
            return failed("the new attempt's name is taken");
        }
        let Some(entry) = listed.iter().find(|e| e.path == old.root) else {
            return not_ours("it is not a registered worktree");
        };
        if !entry
            .locked
            .as_deref()
            .and_then(parse_owner)
            .is_some_and(|o| o.is_self())
        {
            return not_ours("it is not locked by this process");
        }
        if !old.root.is_dir() {
            return failed("its directory is gone");
        }
        // Held exclusively until the reuse is done: no sandboxed process can
        // start in it meanwhile.
        let held = match self.quiet(&old.root, &old.hold, true) {
            Ok(held) => held,
            Err(WorkspaceError::Busy { reason, .. }) => {
                return Ok(Err(Failed {
                    reason: format!("a process still runs in it ({reason})"),
                    leave: true,
                }));
            }
            Err(e) => return Err(e),
        };
        if let Err(e) = old.verify_gitlink() {
            return failed(e.to_string());
        }
        let admin = ws_admin(old)?;
        if !admin.starts_with(self.common_dir.join("worktrees")) {
            return failed(format!(
                "its admin directory {} is outside this repository",
                admin.display()
            ));
        }
        if let Some(lock) = leftover_git_lock(&admin) {
            return failed(format!("a leftover git lock file {}", lock.display()));
        }
        let build = workspace_build_dir(old);
        if let Some(lock) = held_build_lock(&build)? {
            return failed(format!(
                "the build folder's lock {} is held, or is not a plain file",
                lock.display()
            ));
        }
        let before = TreeState::parse(
            &self
                .git
                .run_str(&old.root, in_tree(&admin, &old.root, &STATUS_ARGS))?,
        );
        // `reset` moves the branch a non-detached head is on.
        if !before.detached {
            return failed("its head is not detached");
        }
        let wanted = self.git.run_str(
            &self.repo,
            [
                "rev-parse",
                "--verify",
                &format!("{}^{{commit}}", spec.base),
            ],
        )?;

        // A worker that could write the index (the Bypass mode) can leave
        // entries flagged skip-worktree or assume-unchanged, which survive a
        // reset and hide content and later edits from git. The index is
        // made again from the base instead of trusted.
        let index = admin.join("index");
        match std::fs::remove_file(&index) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(WorkspaceError::io(&index, e)),
        }
        // Back to the base, then nothing git does not track. The build
        // folder is in the scratch folder, outside the tree.
        self.git.run(
            &old.root,
            in_tree(&admin, &old.root, &["reset", "--hard", "--quiet", &wanted]),
        )?;
        self.git
            .run(&old.root, in_tree(&admin, &old.root, &["clean", "-ffdxq"]))?;
        let state = TreeState::parse(
            &self
                .git
                .run_str(&old.root, in_tree(&admin, &old.root, &STATUS_ARGS))?,
        );
        if !state.changes.is_empty() {
            return failed(format!(
                "not clean after the reset ({})",
                state.first_changes()
            ));
        }
        if state.head != wanted {
            return failed(format!("its head is {}, not {wanted}", state.head));
        }
        if !state.detached {
            return failed("its head is not detached after the reset");
        }
        // Every entry must be a plain cached one (`H`): no skip-worktree,
        // assume-unchanged or other flag (a sparse checkout set in the
        // worktree's own config sets one).
        let tags = self.git.run(
            &old.root,
            in_tree(&admin, &old.root, &["ls-files", "-v", "-z"]),
        )?;
        if let Some(flagged) = tags
            .split(|b| *b == 0)
            .find(|e| !e.is_empty() && !e.starts_with(b"H "))
        {
            return failed(format!(
                "an index entry is flagged after the reset ({})",
                String::from_utf8_lossy(flagged)
            ));
        }
        // A worker's shell writes its build folder: a link there would make
        // the next steps move or clone whatever it names.
        let build_present = build.symlink_metadata().is_ok();
        if build_present && !crate::build_folder::is_real_dir(&build) {
            return failed("its build folder is a link, not a folder");
        }
        let build_kept = build_present;
        if build_kept {
            // Read without following a link the worker may have left there.
            let stamp = match read_stamp(&build) {
                Ok(stamp) => stamp,
                Err(e) => return failed(format!("its toolchain stamp cannot be read: {e}")),
            };
            let Some(stamp) = stamp else {
                return failed("its build folder has no toolchain stamp");
            };
            match toolchain.id(&old.root) {
                Ok(now) if now == stamp => {}
                Ok(_) => return failed("the toolchain changed since its build folder was made"),
                Err(e) => return failed(format!("the toolchain cannot be named: {e}")),
            }
        }

        // The scratch folder, build folder in it, is set aside while the tree
        // is renamed; the new name gets a fresh scratch folder.
        if old.scratch.exists() {
            std::fs::rename(&old.scratch, carry).map_err(|e| WorkspaceError::io(carry, e))?;
        }
        // Rename while locked (a locked tree moves only with a double
        // force), then replace the lock's reason by one atomic rename: the
        // tree is never registered without this process's lock, so a crash
        // at any step leaves a tree startup cleanup judges by its owner.
        let reason = lock_reason(spec.name)?;
        self.worktree_git([
            "worktree".as_ref(),
            "move".as_ref(),
            "--force".as_ref(),
            "--force".as_ref(),
            old.root.as_os_str(),
            target.as_os_str(),
        ])?;
        *at = target.clone();
        relabel_lock(&admin, &reason)?;
        let ws = self.finish_created(spec.name, target, Some(&wanted))?;
        if build_kept {
            let from = carry.join(BUILD_DIR);
            let to = workspace_build_dir(&ws);
            std::fs::rename(&from, &to).map_err(|e| WorkspaceError::io(&to, e))?;
            let stamp_to = ws.scratch.join(STAMP_FILE);
            std::fs::rename(carry.join(STAMP_FILE), &stamp_to)
                .map_err(|e| WorkspaceError::io(&stamp_to, e))?;
        }
        // What the worker left in its scratch folder beside the build folder
        // (temporary files, a read-only cache) goes; one that will not go
        // does not undo the reuse.
        let leftover = remove_leftover(carry).err().map(|e| {
            format!(
                "the old scratch folder {} was not removed: {e}",
                carry.display()
            )
        });
        forget_hold(&old.hold)?;
        drop(held);
        if let Some(branch) = spec.branch {
            self.git.run(&ws.root, ["switch", "-c", branch])?;
        }
        let sources = self.mark_sources_changed(&ws)?;
        Ok(Ok((
            ws,
            Reuse::Reused {
                build_kept,
                sources,
                leftover,
            },
        )))
    }

    /// Remove a released worktree a reuse gave up on, now at `at`, with its
    /// scratch folder, the set-aside one, and its hold.
    fn discard_released(
        &self,
        at: &Path,
        old: &Workspace,
        carry: &Path,
    ) -> Result<(), WorkspaceError> {
        let _lock = self.shared()?;
        let _guard = self.guard(at)?;
        let _held = self.quiet_retrying(at, &old.hold)?;
        self.purge(at)?;
        remove_leftover(&old.scratch)?;
        remove_leftover(carry)?;
        forget_hold(&old.hold)
    }
}

static NEXT_CARRY: AtomicU64 = AtomicU64::new(0);

/// Replace the reason in `<admin>/locked` (git's lock file for a linked
/// worktree) by writing a new file beside it and renaming it over the old.
fn relabel_lock(admin: &Path, reason: &str) -> Result<(), WorkspaceError> {
    let locked = admin.join("locked");
    if !locked.is_file() {
        return Err(WorkspaceError::io(
            &locked,
            std::io::Error::other("the worktree lost its lock during the move"),
        ));
    }
    // A new file, made exclusively, renamed over the old: never written
    // through a name planted beside it.
    crate::nofollow::replace_file(&locked, format!("{reason}\n").as_bytes())
        .map_err(|e| WorkspaceError::io(&locked, e))
}

/// A git lock file left in the worktree's admin directory: a git process
/// that was killed, or one still running. Either way the tree's state is not
/// known.
fn leftover_git_lock(admin: &Path) -> Option<PathBuf> {
    ["index.lock", "HEAD.lock", "ORIG_HEAD.lock"]
        .iter()
        .map(|name| admin.join(name))
        .find(|p| p.symlink_metadata().is_ok())
}

/// A cargo lock file in the build folder (`<build>/<profile>/.cargo-lock`,
/// or one level deeper under a target triple) that a live process holds.
/// Cargo leaves the file after every build; only a held lock means a build
/// still runs.
fn held_build_lock(build: &Path) -> Result<Option<PathBuf>, WorkspaceError> {
    // Never read through a link; a linked build folder is refused later.
    if !crate::build_folder::is_real_dir(build) {
        return Ok(None);
    }
    for dir in subdirs(build)? {
        let mut candidates = vec![dir.join(".cargo-lock")];
        candidates.extend(subdirs(&dir)?.into_iter().map(|d| d.join(".cargo-lock")));
        for lock in candidates {
            if std::fs::symlink_metadata(&lock).is_err() {
                continue;
            }
            // Never through a link: one that is not a plain file counts as
            // held (the folder is not reused).
            let Ok(file) = crate::nofollow::open_plain(&lock, false) else {
                return Ok(Some(lock));
            };
            match file.try_lock() {
                Ok(()) => {
                    let _ = file.unlock();
                }
                Err(std::fs::TryLockError::WouldBlock) => return Ok(Some(lock)),
                Err(std::fs::TryLockError::Error(e)) => {
                    return Err(WorkspaceError::io(&lock, e));
                }
            }
        }
    }
    Ok(None)
}

fn subdirs(dir: &Path) -> Result<Vec<PathBuf>, WorkspaceError> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(WorkspaceError::io(dir, e)),
    };
    let mut dirs = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| WorkspaceError::io(dir, e))?;
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            dirs.push(entry.path());
        }
    }
    Ok(dirs)
}

#[cfg(test)]
#[path = "recycle_tests.rs"]
mod tests;
