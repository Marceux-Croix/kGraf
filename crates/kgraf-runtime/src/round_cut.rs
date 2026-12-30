//! The run's hard cut of a worker round (`deadline.rs`).
//!
//! The worker deadline stops a worker at a round boundary, and cuts a round
//! in flight in its model call and its tool calls. A round can also wait
//! elsewhere: on the reader storing the transcript before a request leaves,
//! on a bulk event slot, on the ledger's writer. A stalled disk or a starved
//! process holds those waits past the deadline, and the run then ends past
//! its limit. The hard cut stops the whole round at the run's limit
//! ([`crate::WorkerDeadline::hard_at`]), wherever it waits.
//!
//! ```text
//!   round runs --ends before the cut---------------> Ok(flow), as without a cut
//!   round runs --cut instant passes: stop flag set, round cancel tripped
//!        --round ends inside the reap window-------> Ok(flow)
//!        --still running at the window's end------> round dropped, Err(Overran)
//! ```
//!
//! **The reap window.** The deadline's own cut gives a writing tool call the
//! cancel grace and then a stop window, which with a short limit can outlast
//! the reserve. So at the hard cut the round's tool-call cancel
//! (`Worker::round_cancel`) is tripped first, and the round is polled for
//! [`REAP_WINDOW`] more: a running command then stops through its own cancel
//! path, which kills its whole process group (dropping the future alone kills
//! at most a direct child, `kill_on_drop`).
//!
//! **What a drop can leave.** A ledger row the round opened on this task is
//! minted (or still being begun) inside a stop scope whose flag is set at
//! the cut (`kgraf_provider::within_stop_scope`), so it settles cancelled,
//! never unreconciled; a request that never left is then settled as a known
//! zero by the caller. A file a tool was writing may be partial: the tree is
//! verified as it stands, as after any stop, and changes a dropped build
//! would have recorded are found by that verification, not by the worker's
//! own record. An event the round was sending when it was dropped may be
//! missing from the transcript: a waiting bulk event (a tool result, a
//! streamed delta, the settled message) is not sent, and a redaction count
//! due after it is not reported. The caller then sends a `RoundAbandoned`,
//! which closes the round and every call left open, so a resume reads those
//! calls as interrupted, which is what they were.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::time::Instant;

/// How long a round is polled after its cancel is tripped at the cut, for
/// its tool calls to stop through their own cancel paths. A command's group
/// kill and reap take milliseconds.
pub(crate) const REAP_WINDOW: Duration = Duration::from_millis(250);

/// What one round leads to.
pub(crate) enum RoundFlow {
    /// Go on to the next boundary.
    Next,
    /// The worker ends with this outcome and text. Boxed: the outcome is
    /// large, and `Next` is the common case.
    End(Box<(crate::brief::WorkerOutcome, String)>),
}

impl RoundFlow {
    /// The worker ends with `end`.
    pub(crate) fn end(end: (crate::brief::WorkerOutcome, String)) -> Self {
        Self::End(Box::new(end))
    }
}

/// The round was still running at the end of the reap window and was
/// dropped.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Overran;

/// Run `round` until it ends or `cut_at` passes. At the cut the stop flag
/// every ledger row minted inside `round` reads is set and `on_cut` is
/// cancelled; `round` then has `reap` to end, and is dropped if it has not.
pub(crate) async fn under_cut<F: Future>(
    cut_at: Instant,
    reap: Duration,
    on_cut: kgraf_tools::CancellationToken,
    round: F,
) -> Result<F::Output, Overran> {
    let stopped = Arc::new(AtomicBool::new(false));
    let probe = stopped.clone();
    let scoped = kgraf_provider::within_stop_scope(move || probe.load(Ordering::SeqCst), round);
    tokio::pin!(scoped);
    tokio::select! {
        // A round that ends in the same poll as the cut keeps its result.
        biased;
        out = &mut scoped => return Ok(out),
        () = tokio::time::sleep_until(cut_at) => {}
    }
    // Before any drop: an abandoned row reads this when it closes.
    stopped.store(true, Ordering::SeqCst);
    on_cut.cancel();
    tokio::time::timeout(reap, &mut scoped)
        .await
        .map_err(|_| Overran)
}

#[cfg(test)]
#[path = "round_cut_tests.rs"]
mod tests;
