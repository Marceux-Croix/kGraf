//! A run that ended past its time limit, and why (`run_deadline.rs`).
//!
//! The limit is kept by stopping workers at their deadline, dropping a round
//! still running at the limit (the runtime's hard cut), and holding a
//! reserve for what follows them. A round slowed outside its model and tool
//! calls (a starved process, a stalled disk) returns after the deadline, up
//! to the limit, and the verification, merge and gate after it can outrun
//! the reserve. Such a run still ends, later than promised, and says so: a
//! notice and a `limit_overrun` trace record with the numbers and the cause,
//! never a report that reads as if the limit held.

use crate::run_deadline::secs;

/// A worker that stopped after its deadline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LateStop {
    pub contract: String,
    pub worker: String,
    /// Time into the run when it stopped.
    pub elapsed_ms: u64,
    /// Its deadline, from when the run opened.
    pub deadline_ms: u64,
}

impl LateStop {
    /// How far past its deadline the worker stopped.
    pub(crate) fn late_ms(&self) -> u64 {
        self.elapsed_ms.saturating_sub(self.deadline_ms)
    }
}

/// The run ended `over_ms` past its limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Overrun {
    pub limit_ms: u64,
    pub elapsed_ms: u64,
    pub reserve_ms: u64,
    /// The latest worker that ended after its deadline, when one did and its
    /// lateness is what ran the run over (see [`Overrun::at_end`]).
    pub late: Option<LateStop>,
}

impl Overrun {
    /// `Some` when the run, ending `elapsed_ms` in, is past its limit. The
    /// late worker is kept as the cause only when what followed it fit the
    /// reserve: a worker a little late, after which the checks ran long, is
    /// not what ran the run over.
    pub(crate) fn at_end(
        limit_ms: u64,
        elapsed_ms: u64,
        reserve_ms: u64,
        late: Option<LateStop>,
    ) -> Option<Self> {
        let late = late.filter(|l| l.elapsed_ms.saturating_add(reserve_ms) >= elapsed_ms);
        (elapsed_ms > limit_ms).then_some(Self {
            limit_ms,
            elapsed_ms,
            reserve_ms,
            late,
        })
    }

    pub(crate) fn over_ms(&self) -> u64 {
        self.elapsed_ms.saturating_sub(self.limit_ms)
    }

    /// The run notice. Milliseconds, not rounded seconds: an overrun under
    /// a second rounds to "0 s" and would read as no overrun.
    pub(crate) fn describe(&self) -> String {
        let cause = match &self.late {
            Some(l) => format!(
                "contract {}: worker {} ended {} ms into the run, {} ms past its deadline at \
                 {} ms",
                l.contract,
                l.worker,
                l.elapsed_ms,
                l.late_ms(),
                l.deadline_ms
            ),
            None => format!(
                "what followed the workers took longer than the {} ms held back for it",
                self.reserve_ms
            ),
        };
        format!(
            "the run ended {} ms past its {} s time limit ({} ms in): {cause}",
            self.over_ms(),
            secs(self.limit_ms),
            self.elapsed_ms
        )
    }
}

#[cfg(test)]
#[path = "limit_overrun_tests.rs"]
mod tests;
