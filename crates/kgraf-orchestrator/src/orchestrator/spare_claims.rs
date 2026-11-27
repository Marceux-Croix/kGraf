//! Spare-worktree claims, written to the trace when they happen.
//!
//! A worktree provider that keeps a spare checked out at the integration tip
//! hands one to the next attempt instead of making it from scratch, and says
//! which it did. [`crate::Workspaces::take_claim_notices`] returns those
//! lines; the loop writes each one to the trace right after the call that
//! made the worktree, so the trace shows the claim before the attempt's own
//! records and a run that stops early still has every claim made so far.

use super::*;

/// One worktree made for an attempt: `detail` is `worktree: claimed the
/// spare`, or `worktree: made fresh, spare not used: <why>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimNotice {
    pub at_ms: i64,
    pub worker: String,
    pub detail: String,
}

impl RunLoop {
    /// Trace the claims made since the last call. A trace that cannot be
    /// written is said in the run's report, never dropped.
    pub(super) async fn trace_spare_claims(&mut self) {
        for claim in self.s.workspaces.take_claim_notices() {
            let written = self
                .trace(TraceEvent::Notice {
                    at_ms: claim.at_ms,
                    contract: String::new(),
                    worker: claim.worker,
                    detail: claim.detail,
                })
                .await;
            if let Err(e) = written {
                self.notices
                    .insert(format!("a spare worktree claim was not traced: {e}"));
            }
        }
    }
}
