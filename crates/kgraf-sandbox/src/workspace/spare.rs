//! The spare worktree: one prepared worktree per repository, kept at a base
//! commit so a dispatch claims it by rename instead of waiting for a checkout.
//!
//! Why: `git worktree add` costs about 0.1 to 0.2 ms per tracked file, so a
//! repository of several thousand files spends seconds there while a small one
//! spends under 200 ms. A claim is a rename plus one `git status`, and the
//! next spare is made after it, off the dispatch path.
//!
//! Safety rules, each checked at claim time and never assumed:
//! - A spare is claimed once: it leaves the slot before any step runs, so two
//!   claims never share a tree.
//! - The spare must be at the wanted commit, on a detached head, with its
//!   gitlink as recorded, and clean
//!   (`status --ignored` empty). Anything else discards the spare and the
//!   claim falls back to a fresh [`WorkspaceManager::create`], with the
//!   reason in the returned [`SpareClaim`] for the caller's trace line.
//! - A small repository makes no spare ([`SPARE_MIN_FILES`]): its fresh
//!   create already meets the dispatch budget.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{
    WorkspaceManager, WorkspaceSpec, lock_reason, remove_dir_if_exists, validate_new_name,
};
use crate::error::WorkspaceError;

/// Below this many tracked files a fresh create takes about 300 ms or less
/// (measured about 0.2 ms per file on a loaded machine), so no spare is made.
pub const SPARE_MIN_FILES: usize = 1500;

/// What a prepared spare is.
#[derive(Debug, Clone)]
struct Spare {
    name: String,
    path: PathBuf,
    commit: String,
    gitlink: String,
}

/// The manager's spare: at most one, and at most one being built.
#[derive(Debug, Default)]
pub(super) struct SpareSlot {
    state: Mutex<SlotState>,
    seq: AtomicU64,
}

#[derive(Debug, Default)]
struct SlotState {
    ready: Option<Spare>,
    building: bool,
}

/// Result of [`WorkspaceManager::prepare_spare`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpareStatus {
    /// A spare at this commit is ready.
    Ready,
    /// The repository has this many tracked files at the base, under
    /// [`SPARE_MIN_FILES`]; no spare is kept.
    SmallRepository(usize),
    /// Another call is making the spare.
    Building,
}

/// Why a claim made a fresh worktree instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FreshReason {
    /// No spare was ready.
    NoSpare,
    /// The target name is registered or its directory exists; the fresh
    /// create applies its own rules for that.
    TargetTaken,
    /// The spare was at another commit than the one wanted.
    Stale { spare: String, wanted: String },
    /// The spare held changes (the first lines of `git status`).
    Dirty(String),
    /// The spare failed another check or step.
    Unusable(String),
}

/// How [`WorkspaceManager::create_with_spare`] made the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpareClaim {
    /// The spare was renamed and verified clean.
    Claimed,
    /// A fresh worktree was made.
    Fresh(FreshReason),
}

impl fmt::Display for SpareClaim {
    /// One trace line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Claimed => f.write_str("worktree: claimed the spare"),
            Self::Fresh(why) => write!(f, "worktree: made fresh, spare not used: {why}"),
        }
    }
}

impl fmt::Display for FreshReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSpare => f.write_str("none ready"),
            Self::TargetTaken => f.write_str("the target name is taken"),
            Self::Stale { spare, wanted } => {
                write!(f, "stale (spare at {spare}, wanted {wanted})")
            }
            Self::Dirty(status) => write!(f, "dirty ({status})"),
            Self::Unusable(why) => write!(f, "unusable ({why})"),
        }
    }
}

impl WorkspaceManager {
    /// Make the spare at `base` when none is ready (blocking: a checkout).
    /// A spare at another commit is discarded first. Call it from a thread
    /// off the dispatch path ([`Self::spawn_spare_refill`]) after a claim.
    pub fn prepare_spare(&self, base: &str) -> Result<SpareStatus, WorkspaceError> {
        let commit = self.git.run_str(
            &self.repo,
            ["rev-parse", "--verify", &format!("{base}^{{commit}}")],
        )?;
        let stale = {
            let mut state = self.spare_state()?;
            if state.building {
                return Ok(SpareStatus::Building);
            }
            let stale = match state.ready.as_ref() {
                Some(spare) if spare.commit == commit => return Ok(SpareStatus::Ready),
                _ => state.ready.take(),
            };
            state.building = true;
            stale
        };
        let built = self.build_spare(&commit, stale);
        let mut state = self.spare_state()?;
        state.building = false;
        match built? {
            Built::Small(files) => Ok(SpareStatus::SmallRepository(files)),
            Built::Spare(spare) => {
                state.ready = Some(spare);
                Ok(SpareStatus::Ready)
            }
        }
    }

    fn build_spare(&self, commit: &str, stale: Option<Spare>) -> Result<Built, WorkspaceError> {
        if let Some(old) = stale {
            self.discard(&old)?;
        }
        let tree = self
            .git
            .run(&self.repo, ["ls-tree", "-r", "-z", "--name-only", commit])?;
        let files = tree.iter().filter(|b| **b == 0).count();
        if files < SPARE_MIN_FILES {
            return Ok(Built::Small(files));
        }
        let n = self.spare.seq.fetch_add(1, Ordering::Relaxed);
        let name = format!("spare-{}-{n}", std::process::id());
        let ws = self.create(&WorkspaceSpec {
            name: &name,
            base: commit,
            branch: None,
        })?;
        // Index entries written in the same clock second as their files are
        // "racily clean": the first `status` hashes each one again, which
        // took about 0.8 s of the claim on 8,900 files. Wait out the second
        // and rewrite the index now, off the dispatch path, so the claim's
        // `status` only compares stat data.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        self.git
            .run(ws.root(), ["update-index", "--refresh", "-q"])?;
        Ok(Built::Spare(Spare {
            path: ws.root().to_path_buf(),
            gitlink: ws.gitlink().to_string(),
            name,
            commit: commit.to_string(),
        }))
    }

    /// [`Self::prepare_spare`] on a detached thread. Its outcome has no one
    /// to report to, so a failure is written to standard error: the next
    /// claim then finds no spare and makes a fresh worktree.
    pub fn spawn_spare_refill(self: &Arc<Self>, base: String) {
        let mgr = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("kgraf-spare-refill".into())
            .spawn(move || {
                if let Err(e) = mgr.prepare_spare(&base) {
                    eprintln!("kgraf: spare worktree not prepared: {e}");
                }
            });
        if let Err(e) = spawned {
            eprintln!("kgraf: spare worktree refill thread not started: {e}");
        }
    }

    /// Remove the spare, when there is one. Call it before the manager is
    /// dropped; a spare left behind is removed by the next [`Self::startup`].
    pub fn discard_spare(&self) -> Result<(), WorkspaceError> {
        let spare = self.spare_state()?.ready.take();
        match spare {
            Some(spare) => self.discard(&spare),
            None => Ok(()),
        }
    }

    /// The commit the ready spare is at.
    pub fn spare_commit(&self) -> Option<String> {
        self.spare_state()
            .ok()?
            .ready
            .as_ref()
            .map(|s| s.commit.clone())
    }

    /// [`Self::create`] that claims the spare when it is usable. Same errors
    /// as `create`. A claim that finds the spare unusable discards it and
    /// makes a fresh worktree; [`SpareClaim`] says which happened.
    pub fn create_with_spare(
        &self,
        spec: &WorkspaceSpec<'_>,
    ) -> Result<(super::Workspace, SpareClaim), WorkspaceError> {
        validate_new_name(spec.name)?;
        if let Some(branch) = spec.branch {
            self.git
                .run(&self.repo, ["check-ref-format", "--branch", branch])?;
        }
        let taken = self.spare_state()?.ready.take();
        let Some(spare) = taken else {
            return self.fresh(spec, FreshReason::NoSpare);
        };
        match self.claim(&spare, spec) {
            Ok(Ok(ws)) => Ok((ws, SpareClaim::Claimed)),
            // The spare is fit and was put back by the claim.
            Ok(Err(FreshReason::TargetTaken)) => self.fresh(spec, FreshReason::TargetTaken),
            Ok(Err(why)) => {
                self.discard_quietly(&spare);
                self.fresh(spec, why)
            }
            Err(e) => {
                self.discard_quietly(&spare);
                self.fresh(spec, FreshReason::Unusable(e.to_string()))
            }
        }
    }

    fn fresh(
        &self,
        spec: &WorkspaceSpec<'_>,
        why: FreshReason,
    ) -> Result<(super::Workspace, SpareClaim), WorkspaceError> {
        Ok((self.create(spec)?, SpareClaim::Fresh(why)))
    }

    /// Verify, rename and re-lock `spare` as `spec.name`. The outer error is
    /// an I/O or git failure; the inner one is a spare that is not fit (the
    /// caller discards it). Locks are released before the caller falls back.
    fn claim(
        &self,
        spare: &Spare,
        spec: &WorkspaceSpec<'_>,
    ) -> Result<Result<super::Workspace, FreshReason>, WorkspaceError> {
        let target = self.base.join(spec.name);
        let _lock = self.shared()?;
        let _spare_guard = self.guard(&spare.path)?;
        let _target_guard = self.guard(&target)?;

        if target.exists() {
            // The spare is fit and stays: put it back for the next claim.
            // (A name registered with its directory gone is refused by the
            // move below and falls back to a fresh create.)
            self.spare_state()?.ready = Some(spare.clone());
            return Ok(Err(FreshReason::TargetTaken));
        }
        let wanted = self.git.run_str(
            &self.repo,
            [
                "rev-parse",
                "--verify",
                &format!("{}^{{commit}}", spec.base),
            ],
        )?;
        if wanted != spare.commit {
            return Ok(Err(FreshReason::Stale {
                spare: spare.commit.clone(),
                wanted,
            }));
        }
        if !spare.path.is_dir() {
            return Ok(Err(FreshReason::Unusable("directory gone".into())));
        }
        let gitlink = std::fs::read_to_string(spare.path.join(".git"))
            .map(|s| s.trim().to_string())
            .map_err(|e| WorkspaceError::io(spare.path.join(".git"), e))?;
        if gitlink != spare.gitlink {
            return Ok(Err(FreshReason::Unusable("gitlink changed".into())));
        }
        // One git process answers three questions: the head commit, whether
        // it is detached, and whether anything is changed, untracked or
        // ignored.
        let report = self.git.run_str(
            &spare.path,
            [
                "status",
                "--porcelain=v2",
                "--branch",
                "--ignored",
                "--untracked-files=all",
            ],
        )?;
        let mut head = None;
        let mut detached = false;
        let mut changes = Vec::new();
        for line in report.lines() {
            if let Some(oid) = line.strip_prefix("# branch.oid ") {
                head = Some(oid.to_string());
            } else if line == "# branch.head (detached)" {
                detached = true;
            } else if !line.starts_with('#') {
                changes.push(line);
            }
        }
        if !changes.is_empty() {
            let first: Vec<&str> = changes.iter().take(3).copied().collect();
            return Ok(Err(FreshReason::Dirty(first.join("; "))));
        }
        let head = head.unwrap_or_default();
        if head != spare.commit {
            return Ok(Err(FreshReason::Stale {
                spare: head,
                wanted: spare.commit.clone(),
            }));
        }
        if !detached {
            return Ok(Err(FreshReason::Unusable("head is not detached".into())));
        }

        // Rename: unlock, move, lock under the new name. The shared scan lock
        // keeps orphan cleanup out of the unlocked window.
        let reason = lock_reason(spec.name)?;
        self.worktree_git([
            "worktree".as_ref(),
            "unlock".as_ref(),
            spare.path.as_os_str(),
        ])?;
        let moved = self.worktree_git([
            "worktree".as_ref(),
            "move".as_ref(),
            spare.path.as_os_str(),
            target.as_os_str(),
        ]);
        let relock_at = if moved.is_ok() { &target } else { &spare.path };
        let relock = self.worktree_git([
            "worktree".as_ref(),
            "lock".as_ref(),
            "--reason".as_ref(),
            reason.as_ref(),
            relock_at.as_os_str(),
        ]);
        moved?;
        relock?;
        remove_dir_if_exists(&self.base.join(super::SCRATCH).join(&spare.name))?;
        if let Some(branch) = spec.branch {
            self.git.run(&target, ["switch", "-c", branch])?;
        }
        Ok(Ok(self.finish_created(
            spec.name,
            target,
            Some(&spare.commit),
        )?))
    }

    /// Remove a spare worktree and its scratch folder.
    fn discard(&self, spare: &Spare) -> Result<(), WorkspaceError> {
        let _lock = self.shared()?;
        let _guard = self.guard(&spare.path)?;
        self.purge(&spare.path)?;
        remove_dir_if_exists(&self.base.join(super::SCRATCH).join(&spare.name))
    }

    /// [`Self::discard`] for a spare the claim has already given up on: the
    /// fresh create goes on, and a leftover is removed by the next startup.
    fn discard_quietly(&self, spare: &Spare) {
        if let Err(e) = self.discard(spare) {
            eprintln!("kgraf: spare worktree not removed: {e}");
        }
    }

    fn spare_state(&self) -> Result<std::sync::MutexGuard<'_, SlotState>, WorkspaceError> {
        self.spare
            .state
            .lock()
            .map_err(|_| WorkspaceError::GuardPoisoned(self.base.clone()))
    }
}

enum Built {
    Small(usize),
    Spare(Spare),
}
