//! The timing of a change's rewrite of queued work (B5, `queued_rewrite`) and
//! of its redirect of running work (B6, `running_redirect`), decision 0100,
//! section 1.
//!
//! ```text
//!   answer parsed --(card or cut wait: the wait is not kGraf's)--> ready
//!   ready --prepare, apply, save--> applied        B5 per queued amended contract
//!   applied --redirect row, handed to the injector--> B6 per running contract
//! ```
//!
//! **Where each starts.** B5 starts when the loop can apply the answer: the
//! answer parsed, or the loop step at which a card's answer or the end of the
//! workers it cut let it go on. A person's wait and a worker's wind-down are
//! not kGraf time, so neither is in it. The delta is applied whole, so every
//! rewriting op of it is usable from that moment; a streamed answer's ops are
//! not applied earlier.
//!
//! **Where B6 ends.** As for B15 (`direct_hooks.rs`), the loop's share: the
//! redirect handed to the worker's injector. The worker's own round after it
//! is model time and is not measured here. A redirect written for a worker
//! with no injector (one that resumes later) ends no B6.
//!
//! Only changes this process answered are timed: a resumed change has no
//! start on this clock.

use super::*;
use crate::delta::AppliedOps;
use std::time::Instant;

/// Loop-only clocks of the changes this process answered.
#[derive(Default)]
pub(super) struct LiveLatency {
    /// When each change's answer could last start applying, by number.
    ready: BTreeMap<u32, Instant>,
    /// Changes that waited (a card, cut workers) at their last step.
    waited: BTreeSet<u32>,
    /// When each change was applied, until its redirects are written.
    applied: BTreeMap<u32, Instant>,
}

impl LiveLatency {
    /// The change's answer was parsed and saved.
    pub(super) fn answered(&mut self, number: u32) {
        self.ready.insert(number, Instant::now());
        self.waited.remove(&number);
    }

    /// The change waits for a person or for workers it cut.
    pub(super) fn waits(&mut self, number: u32) {
        self.waited.insert(number);
    }

    /// The loop goes on with the change: a wait at the last step ends now.
    pub(super) fn goes_on(&mut self, number: u32) {
        if self.waited.remove(&number) && self.ready.contains_key(&number) {
            self.ready.insert(number, Instant::now());
        }
    }

    /// A card's yes was taken now: what follows is kGraf's.
    pub(super) fn card_answered(&mut self, number: u32) {
        if self.ready.contains_key(&number) {
            self.ready.insert(number, Instant::now());
        }
        self.waited.remove(&number);
    }

    /// The change was applied and saved: its B5 start, if timed here.
    pub(super) fn applied(&mut self, number: u32) -> Option<Instant> {
        self.waited.remove(&number);
        self.applied.insert(number, Instant::now());
        self.ready.remove(&number)
    }

    /// The change ended unapplied (refused or pending): its clocks go.
    pub(super) fn forget(&mut self, number: u32) {
        self.ready.remove(&number);
        self.waited.remove(&number);
        self.applied.remove(&number);
    }

    /// When the change was applied, if this process applied it.
    pub(super) fn applied_at(&self, number: u32) -> Option<Instant> {
        self.applied.get(&number).copied()
    }

    /// The change's redirects are all written.
    pub(super) fn outside_done(&mut self, number: u32) {
        self.applied.remove(&number);
    }
}

/// The queued contracts an applied change rewrote: amended, not running.
pub(super) fn queued_rewrites(applied: &AppliedOps) -> Vec<String> {
    applied
        .amended
        .iter()
        .filter(|id| !applied.redirected.contains(id))
        .cloned()
        .collect()
}

/// Microseconds from `start` to now.
fn since(start: Instant) -> i64 {
    i64::try_from(start.elapsed().as_micros()).unwrap_or(i64::MAX)
}

impl RunLoop {
    /// B5 for each queued contract change `number` rewrote, from `ready`.
    pub(super) async fn emit_queued_rewrites(
        &mut self,
        applied: &AppliedOps,
        ready: Option<Instant>,
    ) -> Result<(), OrchestratorError> {
        let Some(ready) = ready else {
            return Ok(());
        };
        let us = since(ready);
        for id in queued_rewrites(applied) {
            self.emit_latency(
                crate::latency::LatencyKind::QueuedRewrite,
                crate::latency::attribute(us, &[], &[]),
                Some(id),
            )
            .await?;
        }
        Ok(())
    }

    /// B6 for running contract `id`, when change `number` was applied by this
    /// process and its redirect reached at least one worker's injector.
    pub(super) async fn emit_running_redirect(
        &mut self,
        number: u32,
        id: &str,
        reached: usize,
    ) -> Result<(), OrchestratorError> {
        let Some(applied) = self.delta_rt.timing.applied_at(number) else {
            return Ok(());
        };
        if reached == 0 {
            return Ok(());
        }
        self.emit_latency(
            crate::latency::LatencyKind::RunningRedirect,
            crate::latency::attribute(since(applied), &[], &[]),
            Some(id.to_owned()),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queued_rewrite_is_an_amendment_of_work_that_was_not_running() {
        let applied = AppliedOps {
            amended: vec!["a".into(), "b".into()],
            redirected: vec!["a".into()],
            ..AppliedOps::default()
        };
        assert_eq!(queued_rewrites(&applied), vec!["b".to_owned()]);
    }

    #[test]
    fn a_wait_moves_the_start_and_a_resumed_change_has_none() {
        let mut t = LiveLatency::default();
        assert_eq!(t.applied(7), None, "not answered here: no start");
        t.answered(1);
        let first = t.ready[&1];
        t.waits(1);
        std::thread::sleep(Duration::from_millis(2));
        t.goes_on(1);
        assert!(t.ready[&1] > first, "the wait is not in B5");
        let ready = t.applied(1).expect("timed");
        assert!(ready > first);
        assert!(t.applied_at(1).is_some());
        t.outside_done(1);
        assert!(t.applied_at(1).is_none());
    }

    #[test]
    fn a_change_that_ends_unapplied_keeps_no_clock() {
        let mut t = LiveLatency::default();
        t.answered(3);
        t.waits(3);
        t.forget(3);
        assert!(t.ready.is_empty() && t.waited.is_empty() && t.applied.is_empty());
        assert_eq!(
            t.applied(3),
            None,
            "a later apply is not timed from a stale start"
        );
    }

    #[test]
    fn going_on_without_a_wait_keeps_the_parse_time() {
        let mut t = LiveLatency::default();
        t.answered(2);
        let first = t.ready[&2];
        t.goes_on(2);
        assert_eq!(t.ready[&2], first);
    }
}
