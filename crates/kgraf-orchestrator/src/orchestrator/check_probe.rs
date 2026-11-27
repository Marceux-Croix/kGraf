//! The run loop's side of the check probe: with a time limit and no check
//! durations measured in the project's earlier runs (`check_history.rs`), the
//! project's gate commands run once on the integration tip in a scratch
//! worktree while the planner works, no model involved, and the time they take
//! sizes the reserve the limit holds back (`run_deadline.rs`).
//!
//! The gate commands are the whole project's checks, so they bound a
//! verification (one contract's narrower check) as well as the gate itself;
//! the reserve is sized from twice their time (a verification, then the gate;
//! the merge-back is small beside them).
//!
//! A deadline is fixed when a worker starts, so an attempt that starts before
//! the probe ends would keep the fixed share, which is the share a slow gate
//! overruns. No attempt starts while the probe runs, for the fixed reserve at
//! most (a probe slower than that means the checks do not fit the fixed
//! reserve either, and the work is worth more than the wait); an attempt then
//! starts with the fixed share, and the attempts after it with the measured one
//! (`RunDeadline::observe_check`). Terminal-Bench's gate commands take
//! milliseconds, so the wait there is none.
//!
//! The probe is bounded by half the limit. A probe that is cut at the bound
//! says the checks cannot be measured in that time: the reserve is then held
//! at its ceiling (half the limit). Without a time limit, with a gate runner
//! that has no commands, or with a measurement already read from history,
//! nothing runs.

use super::*;
use crate::gates::GateRequest;
use std::time::{Duration, Instant};

use crate::check_history::PROBE_GATE;

/// How many times the probe's duration is held back: a verification and the
/// gate each take about as long as the project's gate commands.
pub(crate) const PROBE_FACTOR: u64 = 2;

/// The loop's state for the probe.
#[derive(Default)]
pub(super) struct ProbeState {
    /// While set, no attempt starts before this time (ms on the run's clock):
    /// the probe is running and a worker started now would be given the fixed
    /// reserve, which a slow gate overruns. Cleared when the probe ends, or
    /// when the time passes, whichever is first.
    hold_until_ms: Option<i64>,
}

/// The probe's result, back on the loop.
pub(super) struct ProbeDone {
    /// Wall time of the run of the commands, in milliseconds.
    pub(super) took_ms: u64,
    pub(super) outcome: ProbeOutcome,
}

pub(super) enum ProbeOutcome {
    /// The commands ran and passed: their time is the measure.
    Measured,
    /// The commands failed or could not run, so their time says little (a
    /// command that fails at once is fast): not used.
    Unusable(String),
    /// The bound passed with the commands still running.
    Cut { bound_ms: u64 },
}

impl RunLoop {
    /// Start the probe when the run has a time limit and nothing is measured.
    pub(super) fn start_check_probe(&mut self) {
        let Some(d) = self.run_deadline.as_ref() else {
            return;
        };
        if d.is_measured() {
            return;
        }
        let Some(runner) = self.coord.gate_runner.clone() else {
            return;
        };
        let commands = runner.commands();
        if commands.is_empty() {
            return;
        }
        let bound = Duration::from_millis(d.limit_ms() / 2);
        // The wait is the fixed reserve at most: a probe slower than that
        // means the checks do not fit the fixed reserve either, and the work
        // is worth more than the wait.
        let hold = i64::try_from(d.reserve_ms()).unwrap_or(i64::MAX);
        self.check_probe.hold_until_ms = Some(self.now().saturating_add(hold));
        let tx = self.tx.clone();
        let request = GateRequest {
            gate: PROBE_GATE.to_owned(),
            covers: Vec::new(),
            commands,
            pinned: None,
        };
        // A task of its own, with its own panic boundary: whatever happens to
        // the probe, the run goes on with the fixed share.
        tokio::spawn(async move {
            let started = Instant::now();
            let ran = tokio::spawn(async move { runner.run(request).await });
            let outcome = match tokio::time::timeout(bound, ran).await {
                Err(_) => ProbeOutcome::Cut {
                    bound_ms: u64::try_from(bound.as_millis()).unwrap_or(u64::MAX),
                },
                Ok(Ok(Ok(v))) if v.passed => ProbeOutcome::Measured,
                Ok(Ok(Ok(v))) => ProbeOutcome::Unusable(format!("the commands failed: {}", v.by)),
                Ok(Ok(Err(e))) => ProbeOutcome::Unusable(e),
                Ok(Err(e)) => ProbeOutcome::Unusable(format!("the probe task ended: {e}")),
            };
            let took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let _ = tx
                .send(LoopMsg::CheckProbe(Box::new(ProbeDone {
                    took_ms,
                    outcome,
                })))
                .await;
        });
    }

    /// Whether an attempt must wait for the probe now. When it does, the
    /// loop is woken at the hold's end.
    pub(super) fn check_probe_holds(&mut self) -> bool {
        let Some(until) = self.check_probe.hold_until_ms else {
            return false;
        };
        let now = self.now();
        if now >= until {
            self.check_probe.hold_until_ms = None;
            return false;
        }
        self.wake_at = Some(self.wake_at.map_or(until, |w| w.min(until)));
        true
    }

    /// The probe ended: raise the reserve, and trace what was measured.
    pub(super) async fn on_check_probe(
        &mut self,
        done: ProbeDone,
    ) -> Result<(), OrchestratorError> {
        self.check_probe.hold_until_ms = None;
        let at = self.now();
        let (state, detail, duration_ms) = match done.outcome {
            ProbeOutcome::Measured => {
                if let Some(d) = self.run_deadline.as_mut() {
                    d.observe_check(done.took_ms.saturating_mul(PROBE_FACTOR));
                }
                (
                    "measured",
                    format!(
                        "the project's gate commands took {} s on the integration tip; the \
                         time limit's reserve is sized from it",
                        crate::run_deadline::secs(done.took_ms)
                    ),
                    Some(done.took_ms),
                )
            }
            ProbeOutcome::Cut { bound_ms } => {
                if let Some(d) = self.run_deadline.as_mut() {
                    d.observe_check(bound_ms.saturating_mul(PROBE_FACTOR));
                }
                (
                    "cut",
                    format!(
                        "the project's gate commands were still running after {} s, half the \
                         time limit: the reserve is held at its ceiling",
                        crate::run_deadline::secs(bound_ms)
                    ),
                    None,
                )
            }
            ProbeOutcome::Unusable(why) => (
                "unmeasured",
                format!(
                    "the project's checks could not be timed ({why}); the reserve stays at the \
                     fixed share"
                ),
                None,
            ),
        };
        self.trace(TraceEvent::Gate {
            at_ms: at,
            duration_ms,
            gate: PROBE_GATE.to_owned(),
            state: state.to_owned(),
            detail: kgraf_secrets::scrub_persist_owned(detail),
        })
        .await
    }
}
