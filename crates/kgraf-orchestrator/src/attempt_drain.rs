//! The bound on draining a worker's events into its transcript under a run
//! time limit.
//!
//! An attempt's events are written to its transcript as they arrive, and the
//! worker's result is read only once its event channel closes. A stalled
//! transcript write (a disk held by other work) then holds the attempt past
//! the run's limit even after the runtime cut the worker's round there: the
//! worker waits on the same writes. So the drain stops at the worker's hard
//! cut plus [`DRAIN_GRACE`], the transcript is left short, and that is said
//! (`cut_short_note`): a resume of that transcript would replay a shorter
//! conversation than the worker had.

use std::future::Future;
use std::time::Duration;
use tokio::time::Instant;

/// After the hard cut, how long the drain waits for the worker's last events
/// (its out-of-time notice, the round's abandon) before it stops.
pub(crate) const DRAIN_GRACE: Duration = Duration::from_millis(500);

/// Run `drain` to its end, or until `cut` plus [`DRAIN_GRACE`] passes.
/// `true` when it was cut short. Without a cut it always runs to its end.
pub(crate) async fn bounded(cut: Option<Instant>, drain: impl Future<Output = ()>) -> bool {
    match cut {
        Some(at) => tokio::time::timeout_at(at + DRAIN_GRACE, drain)
            .await
            .is_err(),
        None => {
            drain.await;
            false
        }
    }
}

/// The note a transcript cut short at the limit leaves on the attempt.
pub(crate) fn cut_short_note(path: &std::path::Path) -> String {
    format!(
        "transcript {}: cut short at the run's time limit, because writing it was stalled; \
         the worker's last events are not in it",
        path.display()
    )
}

/// Whether `note` is a [`cut_short_note`].
pub(crate) fn is_cut_short(note: &str) -> bool {
    note.contains(": cut short at the run's time limit")
}

#[cfg(test)]
#[path = "attempt_drain_tests.rs"]
mod tests;
