//! The run's use of the sandbox's spare worktree: refill off the dispatch
//! path, claim at prepare, one trace line per claim, removal at close.
//!
//! The sandbox keeps at most one spare per repository, at one base commit,
//! and refuses a spare whose commit is not the wanted one. This module
//! decides only when to refill (at run open, and after every claim, at the
//! integration tip then) and what to say about each claim.

use crate::workspaces::Problems;
use kgraf_sandbox::{
    FreshReason, SpareClaim, Workspace, WorkspaceError, WorkspaceManager, WorkspaceSpec,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// One claim, as a trace notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClaimLine {
    pub(crate) at_ms: i64,
    pub(crate) worker: String,
    /// `worktree: claimed the spare`, or `worktree: made fresh, spare not
    /// used: <why>`.
    pub(crate) detail: String,
}

pub(crate) struct SpareKeeper {
    manager: Arc<WorkspaceManager>,
    /// Set by [`Self::close`]. A refill that finishes after the close removes
    /// what it made, so no spare outlives the run.
    closed: Arc<AtomicBool>,
    /// One line per claim, in order, for the run's trace.
    trace: Mutex<Vec<ClaimLine>>,
    problems: Problems,
}

impl SpareKeeper {
    pub(crate) fn new(manager: Arc<WorkspaceManager>, problems: Problems) -> Self {
        Self {
            manager,
            closed: Arc::new(AtomicBool::new(false)),
            trace: Mutex::new(Vec::new()),
            problems,
        }
    }

    /// Make a spare at `base` on a detached thread, unless the keeper is
    /// closed. A base that differs from the ready spare's replaces it.
    pub(crate) fn refill(&self, base: String) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let manager = self.manager.clone();
        let closed = self.closed.clone();
        let spawned = std::thread::Builder::new()
            .name("kgraf-spare-refill".into())
            .spawn(move || {
                if let Err(e) = manager.prepare_spare(&base) {
                    eprintln!("kgraf: spare worktree not prepared: {e}");
                }
                // Order matters: `close` sets the flag before it discards, so
                // either it saw this spare or this check sees the flag.
                if closed.load(Ordering::SeqCst)
                    && let Err(e) = manager.discard_spare()
                {
                    eprintln!("kgraf: spare worktree not removed: {e}");
                }
            });
        if let Err(e) = spawned {
            self.problems
                .push(format!("the spare worktree refill did not start: {e}"));
        }
    }

    /// [`WorkspaceManager::create_with_spare`], with the claim written to the
    /// trace lines. A spare that was damaged (dirty, unusable) is also a
    /// problem for the run's report: it was removed and a fresh worktree made,
    /// and that is worth a word.
    pub(crate) fn create(&self, spec: &WorkspaceSpec<'_>) -> Result<Workspace, WorkspaceError> {
        let (ws, claim) = self.manager.create_with_spare(spec)?;
        self.note(spec.name, &claim);
        Ok(ws)
    }

    fn note(&self, name: &str, claim: &SpareClaim) {
        if let SpareClaim::Fresh(why @ (FreshReason::Dirty(_) | FreshReason::Unusable(_))) = claim {
            self.problems
                .push(format!("worktree {name}: the spare was discarded: {why}"));
        }
        self.trace
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(ClaimLine {
                at_ms: (crate::workspaces::now_nanos() / 1_000_000) as i64,
                worker: name.to_owned(),
                detail: claim.to_string(),
            });
    }

    /// The claim lines recorded since the last call.
    pub(crate) fn take_trace_lines(&self) -> Vec<ClaimLine> {
        std::mem::take(&mut *self.trace.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Remove the spare and stop refilling. Idempotent.
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Err(e) = self.manager.discard_spare() {
            self.problems
                .push(format!("the spare worktree could not be removed: {e}"));
        }
    }
}

impl Drop for SpareKeeper {
    fn drop(&mut self) {
        self.close();
    }
}

/// Append `lines` to the run's trace file as notices, through the trace log
/// itself, so sequence numbers and the file lock are the log's own.
///
/// The caller is synchronous and may sit on a runtime thread, so the log is
/// opened on a short-lived thread with its own runtime. Called after the
/// run's orchestrator has closed its log.
pub(crate) fn append_notices(path: &std::path::Path, lines: &[ClaimLine]) -> Result<(), String> {
    let path = path.to_path_buf();
    let events: Vec<kgraf_orchestrator::TraceEvent> = lines
        .iter()
        .map(|l| kgraf_orchestrator::TraceEvent::Notice {
            at_ms: l.at_ms,
            contract: String::new(),
            worker: l.worker.clone(),
            detail: l.detail.clone(),
        })
        .collect();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        runtime.block_on(async {
            let mut log = kgraf_orchestrator::TraceLog::open(&path)
                .await
                .map_err(|e| e.to_string())?;
            for event in events {
                log.record(event).await.map_err(|e| e.to_string())?;
            }
            Ok(())
        })
    })
    .join()
    .map_err(|_| "the trace writer panicked".to_owned())?
}
