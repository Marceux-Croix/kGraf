//! The run's reuse of released worktrees and its project's warm build pool.
//!
//! A worktree released for good with a build folder in it is kept in one
//! slot instead of being deleted; the run's next new attempt takes it
//! ([`WorkspaceManager::recycle`]: reset, cleaned, checked, renamed, sources
//! marked changed). When a newer one is released, or the run closes, the
//! kept tree's build folder joins the project's warm pool ([`WarmPool`]) and
//! the tree is removed. A new attempt with no kept tree gets a fresh worktree
//! whose build folder is a copy-on-write clone of a pool entry.
//!
//! Only worktrees nothing continues in reach this module: the caller passes
//! a tree released with `keep = false` under the Delete policy, never a
//! harness worktree. A kept tree asked for again by name (a stopped worker's
//! discard reopens it) is handed back as it was ([`ReuseKeeper::reclaim`]).
//!
//! A worker writes its build folder, so it is untrusted: only a real folder
//! (never a link) is kept, and only cargo's cache folders in it
//! (`kgraf_sandbox::build_folder`). The pool therefore seeds from folders
//! workers built, reduced to what cargo fingerprints, where a check's own
//! folder still starts from the checkout's build (decision 0060).
//!
//! Every fallback is said: a reuse that failed a check, a clone that could
//! not be made, a pool that refused a folder. Each reaches the run's report
//! through [`Problems`].

use crate::build_sizes::{BuildSizes, tree_bytes};
use crate::workspaces::Problems;
use kgraf_orchestrator::ClaimNotice;
use kgraf_sandbox::build_folder::is_real_dir;
use kgraf_sandbox::build_prune::Pruned;
use kgraf_sandbox::toolchain_stamp::{read_stamp, write_stamp};
use kgraf_sandbox::warm_pool::{Leftovers, WARM_DIR};
use kgraf_sandbox::{
    KeepBuild, PoolInsert, PoolSeed, Reuse, RustToolchain, SeedReport, ToolchainProbe, WarmPool,
    Workspace, WorkspaceError, WorkspaceManager, WorkspaceSpec, workspace_build_dir,
};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Opens the project's pool; tests give their own limits and probes.
pub(crate) type OpenPool =
    Box<dyn Fn() -> Result<(WarmPool, Leftovers), WorkspaceError> + Send + Sync>;

/// The slot and whether the keeper is closed, under one lock: an offer and
/// a close never cross.
#[derive(Default)]
struct Slot {
    kept: Option<Workspace>,
    closed: bool,
}

pub(crate) struct ReuseKeeper {
    manager: Arc<WorkspaceManager>,
    problems: Problems,
    toolchain: Box<dyn ToolchainProbe>,
    /// Opened at the first use, or at start when the project has one.
    pool: Mutex<Option<WarmPool>>,
    open_pool: OpenPool,
    /// The released tree the next new attempt takes.
    slot: Mutex<Slot>,
    /// A pool refusal is said once per run, not at every release.
    refusal_said: AtomicBool,
    trace: Mutex<Vec<ClaimNotice>>,
    /// `Err(why)`: this backend does not confine a worker's writes
    /// completely, so reuse and the pool are off for the run.
    confinement: Result<(), String>,
    /// Trace notes already said this run: each is said once.
    said: Mutex<std::collections::HashSet<String>>,
    /// Where the size of a released build folder is noted for admission;
    /// unset, no folder is measured.
    sizes: std::sync::OnceLock<Arc<BuildSizes>>,
}

/// Whether this platform's sandbox backend confines every worker's writes
/// to its own roots. Reuse moves and prunes folders on the host's side; that
/// is sound only when no other live worker can write kGraf's folders, which
/// a partial backend (Windows, Linux without Landlock or seccomp) does not
/// promise. Read from the backend's own capability, not the system's name.
pub(crate) fn write_confinement() -> Result<(), String> {
    match kgraf_sandbox::platform_isolation() {
        Ok(s) if s.writes_confined => Ok(()),
        Ok(s) => Err(format!(
            "the sandbox backend ({:?}) does not confine writes completely",
            s.backend
        )),
        Err(e) => Err(format!("no sandbox backend: {e}")),
    }
}

impl ReuseKeeper {
    /// The keeper of the worktrees under `manager`, with the default pool
    /// limits and the toolchain of the user's checkout.
    pub(crate) fn new(manager: Arc<WorkspaceManager>, problems: Problems) -> Self {
        let base = manager.base().to_path_buf();
        let toolchain = Box::new(RustToolchain::new(manager.repo()));
        Self::with_parts(
            manager,
            problems,
            toolchain,
            Box::new(move || WarmPool::open(&base)),
            write_confinement(),
        )
    }

    pub(crate) fn with_parts(
        manager: Arc<WorkspaceManager>,
        problems: Problems,
        toolchain: Box<dyn ToolchainProbe>,
        open_pool: OpenPool,
        confinement: Result<(), String>,
    ) -> Self {
        let keeper = Self {
            manager,
            problems,
            toolchain,
            pool: Mutex::new(None),
            open_pool,
            slot: Mutex::new(Slot::default()),
            refusal_said: AtomicBool::new(false),
            trace: Mutex::new(Vec::new()),
            confinement,
            said: Mutex::new(std::collections::HashSet::new()),
            sizes: std::sync::OnceLock::new(),
        };
        // A project that has a pool has it opened now: the open removes what
        // a process stopped halfway left in it. One with none gets it when a
        // build folder first joins. Opening waits for the pool's lock and may
        // delete leftovers, so never on an async worker thread.
        if keeper.confinement.is_ok() && keeper.manager.base().join(WARM_DIR).is_dir() {
            crate::host::off_executor(|| keeper.with_pool(true, |_| ()));
        }
        keeper
    }

    /// Note the size of each build folder this keeper releases in `sizes`
    /// (once; a second call keeps the first).
    pub(crate) fn set_sizes(&self, sizes: Arc<BuildSizes>) {
        let _ = self.sizes.set(sizes);
    }

    /// Whether `ws` is worth keeping: it has a build folder, a real one (a
    /// worker can make its build folder a link to any folder). A tree
    /// without one saves only a checkout, which the spare already covers.
    pub(crate) fn wants(&self, ws: &Workspace) -> bool {
        if !self.reuse_allowed(ws.name()) {
            return false;
        }
        !self.slot().closed && is_real_dir(&workspace_build_dir(ws))
    }

    /// Keep `ws`, released for good, for the next new attempt. Its build
    /// folder is reduced to cargo's cache and stamped with the toolchain now;
    /// a tree kept before it gives its build folder to the pool and is
    /// removed. Blocking.
    pub(crate) fn offer(&self, ws: Workspace) {
        // Checked, reduced and stamped while no process runs in the tree,
        // in a folder no worker can reach (`WorkspaceManager::keep_build`).
        match self.manager.keep_build(&ws, self.toolchain.as_ref()) {
            Ok(KeepBuild::Kept { note, pruned }) => {
                if let Some(note) = note {
                    self.note_once(ws.name(), format!("worktree: kept for reuse; {note}"));
                }
                self.say_pruned(ws.name(), pruned);
            }
            Ok(KeepBuild::NotKept(why)) => {
                self.problems.push(format!(
                    "worktree {}: its build folder is not kept: {why}",
                    ws.name()
                ));
                self.remove(ws);
                return;
            }
            Ok(KeepBuild::Busy(why)) => {
                // Never touched under a running process: left as it is for
                // startup cleanup, as a busy removal leaves it.
                self.problems.push(format!(
                    "worktree {} is not kept and not removed, a process started in it still \
                     runs ({why}); the next start removes it",
                    ws.root().display()
                ));
                return;
            }
            Err(e) => {
                self.problems.push(format!(
                    "worktree {}: its build folder is not kept: {e}",
                    ws.name()
                ));
                self.remove(ws);
                return;
            }
        }
        let root = ws.root().to_path_buf();
        let before = {
            let mut slot = self.slot();
            if slot.closed {
                Err(ws)
            } else {
                Ok(slot.kept.replace(ws))
            }
        };
        match before {
            // Closed meanwhile: settled now, never left in the slot.
            Err(ws) => self.retire(ws),
            // The same tree offered again (reclaimed by name, then released)
            // is the one now kept, not one to remove.
            Ok(before) => {
                if let Some(before) = before.filter(|b| b.root() != root) {
                    self.retire(before);
                }
            }
        }
    }

    /// The kept tree named `name`, out of the slot and as it was, for a
    /// caller that reopens it by name.
    pub(crate) fn reclaim(&self, name: &str) -> Option<Workspace> {
        let mut slot = self.slot();
        if slot.kept.as_ref().is_some_and(|ws| ws.name() == name) {
            slot.kept.take()
        } else {
            None
        }
    }

    /// The workspace `spec` made from the kept tree, when one is kept:
    /// reused, or made fresh when the reuse fails a check (said in the
    /// report). `None` when no tree is kept. Blocking.
    pub(crate) fn take(
        &self,
        spec: &WorkspaceSpec<'_>,
    ) -> Option<Result<Workspace, WorkspaceError>> {
        let old = self.slot().kept.take()?;
        let (ws, reuse) = match self.manager.recycle(old, spec, self.toolchain.as_ref()) {
            Ok(done) => done,
            Err(e) => return Some(Err(e)),
        };
        if let Reuse::Reused {
            leftover: Some(why),
            ..
        } = &reuse
        {
            self.problems
                .push(format!("worktree {}: reused, but {why}", spec.name));
        }
        if let Reuse::Fresh(why) = &reuse {
            self.problems.push(format!(
                "worktree {}: the released worktree was not reused: {why}",
                spec.name
            ));
        }
        self.note(spec.name, reuse.to_string());
        if matches!(reuse, Reuse::Fresh(_)) {
            self.seed(&ws);
        }
        Some(Ok(ws))
    }

    /// Give the fresh workspace `ws` a build folder cloned from the warm
    /// pool, then mark its sources changed. Every way it ends without a
    /// clone is said: a cold build in the report, no entry of this
    /// toolchain in the trace. Blocking.
    pub(crate) fn seed(&self, ws: &Workspace) {
        if !self.reuse_allowed(ws.name()) {
            return;
        }
        if workspace_build_dir(ws).symlink_metadata().is_ok() {
            return;
        }
        let seeded = self.with_pool(false, |pool| {
            seed_from_pool(&self.manager, self.toolchain.as_ref(), pool, ws)
        });
        match seeded {
            None | Some(PoolSeeding::Skipped) => {}
            Some(PoolSeeding::Cloned { note, .. }) | Some(PoolSeeding::ColdNote(note)) => {
                self.note(ws.name(), note);
            }
            Some(PoolSeeding::ColdProblem(why)) => {
                self.problems.push(format!("worktree {}: {why}", ws.name()))
            }
        }
    }

    /// Stop keeping: the kept tree's build folder joins the pool and the
    /// tree is removed. Idempotent. The work waits for locks and deletes
    /// folders, so never on an async worker thread.
    pub(crate) fn close(&self) {
        let kept = {
            let mut slot = self.slot();
            slot.closed = true;
            slot.kept.take()
        };
        if let Some(ws) = kept {
            crate::host::off_executor(|| self.retire(ws));
        }
    }

    /// The trace lines recorded since the last call.
    pub(crate) fn take_trace_lines(&self) -> Vec<ClaimNotice> {
        std::mem::take(&mut *self.trace.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Give `ws`'s build folder to the pool, then remove `ws`.
    fn retire(&self, ws: Workspace) {
        // No process may run or start in the tree while its folder is read
        // and moved; a busy tree is left for the removal to report.
        let quiet = match self.manager.quiesce(&ws) {
            Ok(quiet) => quiet,
            // One line for one cause: a busy tree is neither pooled nor
            // removed, and a removal would only say Busy again.
            Err(e @ WorkspaceError::Busy { .. }) => {
                self.problems.push(format!(
                    "worktree {} is neither pooled nor removed: {e}; the next start removes it",
                    ws.root().display()
                ));
                return;
            }
            Err(e) => {
                self.problems.push(format!(
                    "worktree {}: its build folder did not join the warm pool: {e}",
                    ws.name()
                ));
                self.remove(ws);
                return;
            }
        };
        let build = workspace_build_dir(&ws);
        if is_real_dir(&build) {
            // Measured here, where nothing runs in the tree and the thread
            // may block, and only when admission listens.
            let measured = self.sizes.get().map(|sizes| {
                let bytes = tree_bytes(&build);
                sizes.note_released(bytes);
                (sizes, bytes)
            });
            match read_stamp(&build) {
                Ok(Some(stamp)) => self.pool_insert(&ws, &build, &stamp, measured),
                Ok(None) => self.problems.push(format!(
                    "worktree {}: its build folder did not join the warm pool: it has no \
                     toolchain stamp",
                    ws.name()
                )),
                Err(e) => self.problems.push(format!(
                    "worktree {}: its build folder did not join the warm pool: its stamp \
                     cannot be read: {e}",
                    ws.name()
                )),
            }
        }
        drop(quiet);
        self.remove(ws);
    }

    fn pool_insert(
        &self,
        ws: &Workspace,
        build: &Path,
        stamp: &str,
        measured: Option<(&Arc<BuildSizes>, u64)>,
    ) {
        let inserted = self.with_pool(true, |pool| pool.insert(build, stamp));
        match inserted {
            Some(Ok(PoolInsert::Added { .. })) => {
                if let Some((sizes, bytes)) = measured {
                    sizes.note_entry(bytes);
                }
            }
            None => {}
            Some(Ok(PoolInsert::Refused { reason, .. })) => {
                if !self.refusal_said.swap(true, Ordering::SeqCst) {
                    self.problems.push(format!(
                        "the warm build pool took no build folder ({reason}); each is \
                         deleted with its worktree"
                    ));
                }
            }
            Some(Err(e)) => self.problems.push(format!(
                "worktree {}: its build folder did not join the warm pool: {e}",
                ws.name()
            )),
        }
    }

    fn remove(&self, ws: Workspace) {
        let root = ws.root().display().to_string();
        if let Err(e) = self.manager.remove(ws) {
            self.problems.push(format!(
                "worktree {root} could not be removed: {e}; `kgraf clean` removes it"
            ));
        }
    }

    /// Run `f` on the pool, opening it first when `create` allows or it
    /// exists already. `None`: no pool (none yet and not to be made, or the
    /// open failed, which is reported). Leftovers the open could not remove
    /// are reported too.
    fn with_pool<T>(&self, create: bool, f: impl FnOnce(&WarmPool) -> T) -> Option<T> {
        let mut pool = self.pool.lock().unwrap_or_else(|p| p.into_inner());
        if pool.is_none() {
            if !create && !self.manager.base().join(WARM_DIR).is_dir() {
                return None;
            }
            match (self.open_pool)() {
                Ok((opened, found)) => {
                    for (path, why) in found.kept {
                        self.problems.push(format!(
                            "the warm build pool left {} in place, it could not be removed: \
                             {why}",
                            path.display()
                        ));
                    }
                    *pool = Some(opened);
                }
                Err(e) => {
                    self.problems
                        .push(format!("the warm build pool could not be opened: {e}"));
                    return None;
                }
            }
        }
        pool.as_ref().map(f)
    }

    /// Whether reuse is on for this run; the first time it is off, the
    /// trace says why, once.
    fn reuse_allowed(&self, name: &str) -> bool {
        match &self.confinement {
            Ok(()) => true,
            Err(why) => {
                self.note_once(
                    name,
                    format!(
                        "worktree: reuse and the warm build pool are off for this run: {why}; \
                         every attempt gets a fresh worktree"
                    ),
                );
                false
            }
        }
    }

    /// The trace note for what keeping a build folder pruned: the removed
    /// outputs at each keep that removed any or failed to; why nothing was
    /// removed, once per run for each reason.
    fn say_pruned(&self, name: &str, pruned: Pruned) {
        match pruned {
            Pruned::Done {
                entries: 0,
                failed: 0,
                error: None,
                ..
            } => {}
            Pruned::Done {
                entries,
                bytes,
                failed,
                error,
            } => {
                let failed = match (failed, error) {
                    (0, None) => String::new(),
                    (n, Some(e)) => format!("; {n} not removed, first: {e}"),
                    (n, None) => format!("; {n} not removed"),
                };
                self.note(
                    name,
                    format!(
                        "worktree: kept build folder pruned of {entries} old or unaccounted \
                         outputs ({:.1} MiB){failed}",
                        bytes as f64 / (1024.0 * 1024.0)
                    ),
                );
            }
            Pruned::Skipped(why) => self.note_once(
                name,
                format!(
                    "worktree: unaccounted build outputs are not pruned: {why}; the kept \
                     build folder stays as cargo left it"
                ),
            ),
        }
    }

    /// [`Self::note`], once per run for each text.
    fn note_once(&self, name: &str, detail: String) {
        let first = self
            .said
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(detail.clone());
        if first {
            self.note(name, detail);
        }
    }

    fn note(&self, name: &str, detail: String) {
        self.trace
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(ClaimNotice {
                at_ms: (crate::workspaces::now_nanos() / 1_000_000) as i64,
                worker: name.to_owned(),
                detail,
            });
    }

    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// How seeding a new workspace's build folder from the warm pool went.
pub(crate) enum PoolSeeding {
    /// Nothing was tried: the folder exists, or the pool has no entry.
    Skipped,
    /// The build folder is a clone of a pool entry, its sources marked
    /// changed.
    Cloned { report: SeedReport, note: String },
    /// The build starts cold, for an ordinary reason (no entry of this
    /// toolchain): a trace note.
    ColdNote(String),
    /// The build starts cold because something failed: a warning for the
    /// report, starting with "builds cold".
    ColdProblem(String),
}

/// Give the fresh workspace `ws` a build folder cloned from `pool`: the
/// newest entry made with this toolchain, by copy-on-write clone only. Its
/// sources are marked changed (the clone's outputs are older than nothing in
/// the tree until they are), and a tree whose sources cannot be marked does
/// not keep the clone. Shared by a run's attempts and `kgraf worker`.
/// Blocking.
pub(crate) fn seed_from_pool(
    manager: &WorkspaceManager,
    toolchain: &dyn ToolchainProbe,
    pool: &WarmPool,
    ws: &Workspace,
) -> PoolSeeding {
    let dest = workspace_build_dir(ws);
    if dest.symlink_metadata().is_ok() {
        return PoolSeeding::Skipped;
    }
    let entries = match pool.entries() {
        Ok(entries) => entries,
        Err(e) => {
            return PoolSeeding::ColdProblem(format!(
                "builds cold, the warm build pool cannot be read: {e}"
            ));
        }
    };
    if entries.is_empty() {
        return PoolSeeding::Skipped;
    }
    let id = match toolchain.id(ws.root()) {
        Ok(id) => id,
        Err(e) => {
            return PoolSeeding::ColdProblem(format!(
                "builds cold, the toolchain cannot be named: {e}"
            ));
        }
    };
    match pool.seed(&dest, &id) {
        Err(e) => PoolSeeding::ColdProblem(format!("builds cold, the warm build pool failed: {e}")),
        Ok(PoolSeed::Seeded { report, .. }) => {
            let marked = write_stamp(&dest, &id)
                .map_err(|e| e.to_string())
                .and_then(|()| manager.mark_sources_changed(ws).map_err(|e| e.to_string()));
            match marked {
                Ok(sources) => {
                    let note = format!(
                        "worktree: build folder cloned from the warm pool ({:?}, {} ms, {} \
                         sources marked changed)",
                        report.method,
                        report.elapsed.as_millis(),
                        sources.files
                    );
                    PoolSeeding::Cloned { report, note }
                }
                Err(e) => {
                    let _ = kgraf_sandbox::build_folder::remove_tree(&dest);
                    PoolSeeding::ColdProblem(format!(
                        "builds cold, its sources could not be marked changed after the \
                         clone: {e}"
                    ))
                }
            }
        }
        Ok(PoolSeed::Cold(why)) => PoolSeeding::ColdProblem(format!("builds cold: {why}")),
        Ok(PoolSeed::NoMatch { entries }) => PoolSeeding::ColdNote(format!(
            "worktree: builds cold, none of the {entries} warm build folders was made with this \
             toolchain"
        )),
        Ok(PoolSeed::Empty) => PoolSeeding::Skipped,
    }
}

/// What `kgraf worker` seeds a segment's build folder from: the project's
/// warm pool under the same rules as a run's attempts.
pub(crate) struct PoolSource {
    pub(crate) toolchain: Box<dyn ToolchainProbe>,
    pub(crate) open_pool: OpenPool,
    pub(crate) confinement: Result<(), String>,
}

impl PoolSource {
    /// The toolchain of the user's checkout and the pool under the manager's
    /// base, on this platform's backend.
    pub(crate) fn for_manager(manager: &WorkspaceManager) -> Self {
        let base = manager.base().to_path_buf();
        Self {
            toolchain: Box::new(RustToolchain::new(manager.repo())),
            open_pool: Box::new(move || WarmPool::open(&base)),
            confinement: write_confinement(),
        }
    }
}

/// Seed the new workspace `ws` from the project's warm pool when one exists,
/// and say how it went: a clone, or a cold build with the reason. Where the
/// backend does not confine writes completely, there is no pool (a pool
/// folder is moved and pruned on the host's side). Never fails: a failure is
/// a cold build, said. Blocking.
pub(crate) fn seed_new_workspace(
    manager: &WorkspaceManager,
    source: &PoolSource,
    ws: &Workspace,
) -> PoolSeeding {
    if let Err(why) = &source.confinement {
        return PoolSeeding::ColdNote(format!(
            "builds cold: the warm build pool is off on this platform: {why}"
        ));
    }
    if !manager.base().join(WARM_DIR).is_dir() {
        return PoolSeeding::Skipped;
    }
    let (pool, found) = match (source.open_pool)() {
        Ok(opened) => opened,
        Err(e) => {
            return PoolSeeding::ColdProblem(format!(
                "builds cold, the warm build pool could not be opened: {e}"
            ));
        }
    };
    let seeding = seed_from_pool(manager, source.toolchain.as_ref(), &pool, ws);
    match (found.kept.first(), seeding) {
        (Some((path, why)), PoolSeeding::Cloned { report, note }) => PoolSeeding::Cloned {
            report,
            note: format!(
                "{note}; the pool left {} in place, it could not be removed: {why}",
                path.display()
            ),
        },
        (_, seeding) => seeding,
    }
}

impl Drop for ReuseKeeper {
    fn drop(&mut self) {
        self.close();
    }
}
