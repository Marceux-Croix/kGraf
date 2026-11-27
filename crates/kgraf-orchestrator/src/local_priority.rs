//! Interactive priority on a shared local server (decision 0100, section 3).
//!
//! A local model server has a few parallel slots. When the planner and the
//! workers share it, a user's interactive call that overlaps worker calls is
//! slow: measured, a small call took 4.0 s alone and 48.6 s overlapped. Two
//! measures give the interactive call the server, and both count against one
//! cap of 20% of the workers' slot-seconds over any 10 minutes:
//!
//! - **The round hold.** While an interactive call runs, a worker round that
//!   is about to start waits at its boundary. Rounds in flight finish.
//!   Counted: each waiting round's wait, one slot for its length.
//! - **The reserved slot.** Worker concurrency is kept one below the slot
//!   count, only while the session had user input in the last 10 minutes.
//!   Counted: one slot for the whole time it is held. One slot of `n` is
//!   within a 20% cap only when `n` is 5 or more, so on 2 to 4 slots only the
//!   round hold runs. At exactly 5 slots a reserve held for the whole window
//!   uses the whole cap, and the round hold waits until that share falls.
//!
//! Past the cap an interactive call takes its turn like any other. The whole
//! mechanism is off, and [`LocalPriority::off_reason`] says why, unless the
//! user turned it on, a local server is configured with 2 or more slots, and
//! overlapped calls measured more than twice as slow as lone ones.
//!
//! The hosted-route counterpart (the one-request reserve in the shared rate
//! limit store) is a different mechanism: it spaces requests in time, where
//! this one bounds concurrency on one server, so the two share no code.
//!
//! [`LocalPriority`] is pure: every method takes the time. [`SharedPriority`]
//! is the handle the loop, the interactive path and the workers share.

use crate::route_speed::RouteSpeed;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Overlapped calls must be slower than lone ones by more than this factor.
pub const OVERLAP_SLOWDOWN: f64 = 2.0;
/// The cap, in thousandths of the workers' slot-time in the window.
pub const CAP_PERMILLE: u64 = 200;
/// The span the cap is measured over.
pub const WINDOW_MS: i64 = 10 * 60 * 1000;
/// How long after the last user input the reserved slot is held. Equal to the
/// cap's window, so the cap measures the span the reserve is held for.
pub const INPUT_WINDOW_MS: i64 = WINDOW_MS;
/// How often a held round looks again.
pub const POLL: Duration = Duration::from_millis(250);

/// What the user and the run file set. Off by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PriorityConfig {
    /// The switch (`--local-priority`). Benchmark drivers leave it off.
    pub enabled: bool,
    /// The local server's parallel slots, as configured. `None` is unknown:
    /// kGraf does not control the server's own count, so it cannot reserve
    /// one slot of it.
    pub slots: Option<u32>,
    /// Whether a local route is configured and the planner shares it with
    /// workers. Without that there is nothing to hold.
    pub shared_local_route: bool,
}

/// Why interactive priority is not in force. Shown to the user, never silent.
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum OffReason {
    #[error("interactive priority is off (not turned on)")]
    NotEnabled,
    #[error("interactive priority is off: no local server shared with the planner")]
    NoSharedLocalRoute,
    #[error("interactive priority is off: the local server's slot count is not configured")]
    SlotsUnknown,
    #[error("interactive priority is off: the local server has {0} slot, so nothing can be held")]
    SingleSlot(u32),
    #[error(
        "interactive priority is off: overlapped calls are not measured more than twice as slow \
         as lone calls ({})",
        match .0 { Some(r) => format!("{r:.1}x"), None => "not measured".to_owned() }
    )]
    NotSlowerWhenOverlapped(Option<f64>),
}

/// The ratio of overlapped to lone median latency, when both are measured.
pub fn overlap_slowdown(speed: &RouteSpeed) -> Option<f64> {
    let over = speed.overlapped.as_ref()?.p50_ms as f64;
    let lone = speed.lone.as_ref()?.p50_ms as f64;
    (lone > 0.0).then(|| over / lone)
}

/// The decision at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decision {
    /// `None`: in force. `Some`: off, and why.
    pub off: Option<OffReason>,
    /// A new worker round on the server waits at its boundary.
    pub hold_rounds: bool,
    /// The most worker calls to run on the server now. `None`: no limit from
    /// this mechanism.
    pub worker_limit: Option<u32>,
}

/// Slot-time counted against the cap, in slot-milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Held rounds' waits in the window.
    pub held_slot_ms: u64,
    /// Time the reserved slot was held in the window.
    pub reserved_slot_ms: u64,
    /// The cap over the window: 20% of the workers' slot-time.
    pub cap_slot_ms: u64,
    /// The same two since the start, for the run record.
    pub total_held_slot_ms: u64,
    pub total_reserved_slot_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Held,
    Reserved,
}

/// The state machine. Time is milliseconds on any one monotonic clock.
#[derive(Debug)]
pub struct LocalPriority {
    cfg: PriorityConfig,
    slowdown: Option<f64>,
    interactive: u32,
    last_input_ms: Option<i64>,
    /// Whether the reserved slot was held since `accrued_to_ms`.
    reserve_on: bool,
    accrued_to_ms: i64,
    /// Slot-time entries, dated at their end. An entry counts whole until its
    /// end leaves the window; entries are short (one poll), so the error at
    /// the window's edge is one poll.
    ledger: VecDeque<(i64, u64, Kind)>,
    total_held: u64,
    total_reserved: u64,
    /// Worker calls running on the server now (see [`SharedPriority::worker_round`]).
    workers: u32,
}

/// What a worker round that asks to start is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admit {
    /// The round starts; the caller owns one worker slot until it ends.
    Started,
    /// An interactive call runs: wait at the boundary. The wait is booked.
    Held,
    /// The reserved slot is held back: wait until a worker call ends.
    Limited,
}

impl LocalPriority {
    pub fn new(cfg: PriorityConfig, now_ms: i64) -> Self {
        Self {
            cfg,
            slowdown: None,
            interactive: 0,
            last_input_ms: None,
            reserve_on: false,
            accrued_to_ms: now_ms,
            ledger: VecDeque::new(),
            total_held: 0,
            total_reserved: 0,
            workers: 0,
        }
    }

    /// A worker round asks to start at `now_ms`. The hold is checked first,
    /// then the worker limit; `Started` takes a slot, released by
    /// [`Self::worker_ended`].
    pub fn try_begin_worker(&mut self, now_ms: i64) -> Admit {
        let d = self.decide(now_ms);
        if d.hold_rounds {
            return Admit::Held;
        }
        if d.worker_limit.is_some_and(|limit| self.workers >= limit) {
            return Admit::Limited;
        }
        self.workers += 1;
        Admit::Started
    }

    pub fn worker_ended(&mut self) {
        self.workers = self.workers.saturating_sub(1);
    }

    /// The latest overlapped-over-lone ratio ([`overlap_slowdown`]).
    pub fn set_slowdown(&mut self, ratio: Option<f64>) {
        self.slowdown = ratio;
    }

    pub fn note_user_input(&mut self, now_ms: i64) {
        self.last_input_ms = Some(now_ms);
    }

    pub fn interactive_began(&mut self) {
        self.interactive += 1;
    }

    pub fn interactive_count(&self) -> u32 {
        self.interactive
    }

    pub fn interactive_ended(&mut self) {
        self.interactive = self.interactive.saturating_sub(1);
    }

    /// Why the mechanism is off, or `None` when it is in force.
    pub fn off_reason(&self) -> Option<OffReason> {
        if !self.cfg.enabled {
            return Some(OffReason::NotEnabled);
        }
        if !self.cfg.shared_local_route {
            return Some(OffReason::NoSharedLocalRoute);
        }
        match self.cfg.slots {
            None | Some(0) => return Some(OffReason::SlotsUnknown),
            Some(1) => return Some(OffReason::SingleSlot(1)),
            Some(_) => {}
        }
        match self.slowdown {
            Some(r) if r > OVERLAP_SLOWDOWN => None,
            other => Some(OffReason::NotSlowerWhenOverlapped(other)),
        }
    }

    /// Book the reserved slot's time up to `now_ms`, and drop old entries.
    fn accrue(&mut self, now_ms: i64) {
        let dt = now_ms - self.accrued_to_ms;
        if dt > 0 {
            if self.reserve_on {
                self.push(now_ms, dt as u64, Kind::Reserved);
            }
            self.accrued_to_ms = now_ms;
        }
        while self
            .ledger
            .front()
            .is_some_and(|(end, _, _)| *end <= now_ms - WINDOW_MS)
        {
            self.ledger.pop_front();
        }
    }

    fn push(&mut self, end_ms: i64, slot_ms: u64, kind: Kind) {
        match kind {
            Kind::Held => self.total_held += slot_ms,
            Kind::Reserved => self.total_reserved += slot_ms,
        }
        self.ledger.push_back((end_ms, slot_ms, kind));
    }

    fn cap_slot_ms(&self) -> u64 {
        let slots = u64::from(self.cfg.slots.unwrap_or(0));
        slots * WINDOW_MS as u64 * CAP_PERMILLE / 1000
    }

    fn window_sum(&self, kind: Kind) -> u64 {
        self.ledger
            .iter()
            .filter(|(_, _, k)| *k == kind)
            .map(|(_, ms, _)| ms)
            .sum()
    }

    /// Slot-time against the cap at `now_ms`.
    pub fn usage(&mut self, now_ms: i64) -> Usage {
        self.accrue(now_ms);
        Usage {
            held_slot_ms: self.window_sum(Kind::Held),
            reserved_slot_ms: self.window_sum(Kind::Reserved),
            cap_slot_ms: self.cap_slot_ms(),
            total_held_slot_ms: self.total_held,
            total_reserved_slot_ms: self.total_reserved,
        }
    }

    /// Book one held round's wait: one slot for `waited_ms`.
    pub fn record_held(&mut self, now_ms: i64, waited_ms: u64) {
        self.accrue(now_ms);
        self.push(now_ms, waited_ms, Kind::Held);
    }

    /// The decision at `now_ms`. Books the reserved slot's time up to now
    /// first, so the cap sees what the reserve has already used.
    pub fn decide(&mut self, now_ms: i64) -> Decision {
        self.accrue(now_ms);
        let off = self.off_reason();
        let (Some(slots), None) = (self.cfg.slots, off) else {
            self.reserve_on = false;
            return Decision {
                off,
                hold_rounds: false,
                worker_limit: None,
            };
        };
        let u = self.usage(now_ms);
        let within_cap = u.held_slot_ms + u.reserved_slot_ms < u.cap_slot_ms;
        // One slot of `slots` fits a 20% cap only from 5 slots.
        let reserve_fits = u64::from(slots) * CAP_PERMILLE >= 1000;
        let recent_input = self
            .last_input_ms
            .is_some_and(|t| now_ms - t < INPUT_WINDOW_MS);
        self.reserve_on = reserve_fits && recent_input && within_cap;
        Decision {
            off: None,
            hold_rounds: self.interactive > 0 && within_cap,
            worker_limit: Some(if self.reserve_on { slots - 1 } else { slots }),
        }
    }
}

/// The handle the run shares: the loop, the interactive path and the workers.
#[derive(Debug)]
pub struct SharedPriority {
    inner: Mutex<LocalPriority>,
    start: Instant,
    poll: Duration,
}

/// An interactive call in progress. Dropping it ends the call, whatever way
/// the call ends.
#[must_use = "the round hold lasts while this guard lives"]
pub struct InteractiveCall {
    shared: Arc<SharedPriority>,
}

/// A worker call's slot on the local server. Dropping it frees the slot.
#[must_use = "the worker slot is held while this guard lives"]
pub struct WorkerRound {
    shared: Arc<SharedPriority>,
}

impl Drop for WorkerRound {
    fn drop(&mut self) {
        self.shared.with(|p, _| p.worker_ended());
    }
}

impl Drop for InteractiveCall {
    fn drop(&mut self) {
        self.shared.with(|p, _| p.interactive_ended());
    }
}

impl SharedPriority {
    pub fn new(cfg: PriorityConfig) -> Arc<Self> {
        Self::with_poll(cfg, POLL)
    }

    pub fn with_poll(cfg: PriorityConfig, poll: Duration) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(LocalPriority::new(cfg, 0)),
            start: Instant::now(),
            poll,
        })
    }

    fn with<R>(&self, f: impl FnOnce(&mut LocalPriority, i64) -> R) -> R {
        let now = self.start.elapsed().as_millis() as i64;
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut g, now)
    }

    pub fn note_user_input(&self) {
        self.with(|p, now| p.note_user_input(now));
    }

    /// Book a held wait without sleeping, to put a test past the cap.
    #[cfg(test)]
    pub(crate) fn book_held(&self, waited_ms: u64) {
        self.with(|p, now| p.record_held(now, waited_ms));
    }

    /// Interactive calls running now.
    pub fn interactive_calls(&self) -> u32 {
        self.with(|p, _| p.interactive_count())
    }

    pub fn set_slowdown(&self, ratio: Option<f64>) {
        self.with(|p, _| p.set_slowdown(ratio));
    }

    /// An interactive call starts: worker rounds hold until the guard drops.
    pub fn interactive_call(self: &Arc<Self>) -> InteractiveCall {
        self.with(|p, _| p.interactive_began());
        InteractiveCall {
            shared: self.clone(),
        }
    }

    pub fn decide(&self) -> Decision {
        self.with(|p, now| p.decide(now))
    }

    pub fn usage(&self) -> Usage {
        self.with(|p, now| p.usage(now))
    }

    pub fn off_reason(&self) -> Option<OffReason> {
        self.with(|p, _| p.off_reason())
    }

    /// Called before a worker call starts on the local server: waits at the
    /// boundary while an interactive call runs (the wait is booked against the
    /// cap), then until a worker slot is free under the limit. The slot is
    /// held while the guard lives. Returns the guard and how long it waited.
    /// Off, it returns at once and holds nothing back.
    pub async fn worker_round(self: &Arc<Self>) -> (WorkerRound, Duration) {
        let began = Instant::now();
        loop {
            match self.with(|p, now| p.try_begin_worker(now)) {
                Admit::Started => {
                    let guard = WorkerRound {
                        shared: self.clone(),
                    };
                    return (guard, began.elapsed());
                }
                verdict => {
                    let slept = Instant::now();
                    tokio::time::sleep(self.poll).await;
                    if verdict == Admit::Held {
                        let waited = slept.elapsed().as_millis() as u64;
                        self.with(|p, now| p.record_held(now, waited));
                    }
                }
            }
        }
    }

    /// A worker slot at once, or `None` when the call would have to wait.
    /// Never waits and books nothing; the caller that gets `None` takes
    /// [`Self::worker_round`].
    pub fn try_worker_round(self: &Arc<Self>) -> Option<WorkerRound> {
        match self.with(|p, now| p.try_begin_worker(now)) {
            Admit::Started => Some(WorkerRound {
                shared: self.clone(),
            }),
            Admit::Held | Admit::Limited => None,
        }
    }

    /// Called by a worker before it starts a round on the local server:
    /// returns at once, or after the hold lifts. Returns how long it waited.
    pub async fn round_boundary(&self) -> Duration {
        let began = Instant::now();
        loop {
            if !self.decide().hold_rounds {
                return began.elapsed();
            }
            let slept = Instant::now();
            tokio::time::sleep(self.poll).await;
            let waited = slept.elapsed().as_millis() as u64;
            self.with(|p, now| p.record_held(now, waited));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;

    fn cfg(slots: Option<u32>) -> PriorityConfig {
        PriorityConfig {
            enabled: true,
            slots,
            shared_local_route: true,
        }
    }

    /// A mechanism in force on `slots` slots, with the measured slowdown.
    fn on(slots: u32) -> LocalPriority {
        let mut p = LocalPriority::new(cfg(Some(slots)), 0);
        p.set_slowdown(Some(12.0));
        p
    }

    #[test]
    fn it_is_off_by_default_and_says_why() {
        let mut p = LocalPriority::new(PriorityConfig::default(), 0);
        p.set_slowdown(Some(12.0));
        p.interactive_began();
        let d = p.decide(1000);
        assert_eq!(d.off, Some(OffReason::NotEnabled));
        assert!(!d.hold_rounds, "off holds nothing");
        assert_eq!(d.worker_limit, None);
        assert!(OffReason::NotEnabled.to_string().contains("off"));
    }

    #[test]
    fn it_is_off_without_a_shared_local_route_or_a_known_slot_count() {
        let mut none = PriorityConfig {
            enabled: true,
            slots: Some(4),
            shared_local_route: false,
        };
        let mut p = LocalPriority::new(none, 0);
        p.set_slowdown(Some(12.0));
        assert_eq!(p.off_reason(), Some(OffReason::NoSharedLocalRoute));

        none.shared_local_route = true;
        for slots in [None, Some(0)] {
            none.slots = slots;
            let mut p = LocalPriority::new(none, 0);
            p.set_slowdown(Some(12.0));
            assert_eq!(p.off_reason(), Some(OffReason::SlotsUnknown));
        }
        none.slots = Some(1);
        let mut p = LocalPriority::new(none, 0);
        p.set_slowdown(Some(12.0));
        assert_eq!(p.off_reason(), Some(OffReason::SingleSlot(1)));
    }

    #[test]
    fn it_needs_overlapped_calls_measured_more_than_twice_as_slow() {
        let mut p = LocalPriority::new(cfg(Some(4)), 0);
        assert_eq!(
            p.off_reason(),
            Some(OffReason::NotSlowerWhenOverlapped(None)),
            "not measured is off"
        );
        p.set_slowdown(Some(2.0));
        assert!(p.off_reason().is_some(), "exactly twice is not more than");
        p.set_slowdown(Some(2.01));
        assert_eq!(p.off_reason(), None);
    }

    #[test]
    fn the_slowdown_is_the_overlapped_median_over_the_lone_median() {
        use crate::answer_wait::{LatencyHistory, RouteCall, SizeClass};
        use crate::route_speed::RouteClass;
        let call = |overlapped: bool, latency_ms: u64| RouteCall {
            route: "r".into(),
            latency_ms,
            overlapped,
            output_tokens: 10,
            ttft_ms: None,
            queued_ms: None,
            throttled: None,
        };
        let mut history = LatencyHistory::default();
        for _ in 0..6 {
            history.route_calls.push(call(false, 4_000));
            history.route_calls.push(call(true, 48_000));
        }
        let speed = RouteSpeed::from_history(&history, "r", RouteClass::Local, SizeClass::Small);
        let ratio = overlap_slowdown(&speed).expect("both measured");
        assert!((ratio - 12.0).abs() < 1e-9, "{ratio}");
        let few = RouteSpeed::from_history(
            &LatencyHistory::default(),
            "r",
            RouteClass::Local,
            SizeClass::Small,
        );
        assert_eq!(overlap_slowdown(&few), None, "too few calls");
    }

    #[test]
    fn rounds_hold_only_while_an_interactive_call_runs() {
        let mut p = on(3);
        assert!(!p.decide(1000).hold_rounds, "no interactive call");
        p.interactive_began();
        let d = p.decide(2000);
        assert!(d.hold_rounds);
        assert_eq!(d.worker_limit, Some(3), "no reserve below 5 slots");
        p.interactive_ended();
        assert!(!p.decide(3000).hold_rounds, "the call ended");
        p.interactive_ended();
        assert!(
            !p.decide(4000).hold_rounds,
            "an extra end does not underflow"
        );
    }

    #[test]
    fn the_reserved_slot_needs_five_slots_and_recent_input() {
        for slots in 2..=4 {
            let mut p = on(slots);
            p.note_user_input(0);
            assert_eq!(p.decide(1000).worker_limit, Some(slots), "{slots} slots");
        }
        let mut p = on(6);
        assert_eq!(p.decide(1000).worker_limit, Some(6), "no input yet");
        p.note_user_input(2000);
        assert_eq!(p.decide(3000).worker_limit, Some(5), "one below the count");
        assert_eq!(
            p.decide(2000 + INPUT_WINDOW_MS - 1).worker_limit,
            Some(5),
            "still inside the window"
        );
        assert_eq!(
            p.decide(2000 + INPUT_WINDOW_MS).worker_limit,
            Some(6),
            "a session left alone gets every slot back"
        );
    }

    #[test]
    fn the_reserve_counts_one_slot_for_the_whole_time_it_is_held() {
        let mut p = on(10);
        p.note_user_input(0);
        p.decide(0);
        let u = p.usage(3 * MIN);
        assert_eq!(u.reserved_slot_ms, 3 * MIN as u64);
        assert_eq!(u.held_slot_ms, 0);
        assert_eq!(u.cap_slot_ms, 10 * 10 * MIN as u64 / 5, "20% of 10 slots");
    }

    #[test]
    fn a_hold_counts_each_waiting_round_and_stops_at_the_cap() {
        // 2 slots: cap is 0.2 * 2 * 600 s = 240 s of slot-time.
        let mut p = on(2);
        p.interactive_began();
        let mut now = 0;
        assert!(p.decide(now).hold_rounds);
        for _ in 0..3 {
            now += 60_000;
            p.record_held(now, 60_000);
        }
        assert!(p.decide(now).hold_rounds, "180 s of 240 s");
        now += 60_000;
        p.record_held(now, 60_000);
        let d = p.decide(now);
        assert!(!d.hold_rounds, "past the cap the call takes its turn");
        assert_eq!(p.usage(now).held_slot_ms, 240_000);
        // The window moves on and the cap frees up.
        assert!(p.decide(now + WINDOW_MS).hold_rounds);
    }

    #[test]
    fn at_five_slots_a_reserve_held_the_whole_window_leaves_no_room_for_the_hold() {
        let mut p = on(5);
        p.interactive_began();
        // Input never stops: the reserve is held, minute by minute.
        let mut now = 0;
        p.note_user_input(now);
        assert_eq!(p.decide(now).worker_limit, Some(4));
        for _ in 0..10 {
            now += MIN;
            p.note_user_input(now);
            p.decide(now);
        }
        let u = p.usage(now);
        assert_eq!(u.reserved_slot_ms, u.cap_slot_ms, "the reserve is the cap");
        let d = p.decide(now);
        assert!(!d.hold_rounds, "the hold waits for the reserve's share");
        assert_eq!(
            d.worker_limit,
            Some(5),
            "past the cap the slot is given back"
        );
        // Input stops; the window moves; the hold has room again.
        let later = now + WINDOW_MS + MIN;
        assert!(p.decide(later).hold_rounds);
    }

    #[test]
    fn what_was_held_and_reserved_stays_in_the_run_totals() {
        let mut p = on(10);
        p.note_user_input(0);
        p.decide(0);
        p.interactive_began();
        p.record_held(MIN, 5_000);
        let u = p.usage(2 * MIN);
        assert_eq!(u.total_held_slot_ms, 5_000);
        assert_eq!(u.total_reserved_slot_ms, 2 * MIN as u64);
        // Entries older than the window leave the cap's sum, not the totals.
        let u = p.usage(30 * MIN);
        assert_eq!(u.held_slot_ms, 0);
        assert_eq!(u.total_held_slot_ms, 5_000);
    }

    #[tokio::test]
    async fn a_worker_round_waits_for_the_interactive_call_and_the_wait_is_booked() {
        let shared = SharedPriority::with_poll(cfg(Some(4)), Duration::from_millis(10));
        shared.set_slowdown(Some(12.0));
        // No interactive call: the boundary returns at once.
        assert!(shared.round_boundary().await < Duration::from_millis(5));

        let call = shared.interactive_call();
        let waiter = {
            let shared = shared.clone();
            tokio::spawn(async move { shared.round_boundary().await })
        };
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(!waiter.is_finished(), "the round is held");
        drop(call);
        let waited = tokio::time::timeout(Duration::from_secs(5), waiter)
            .await
            .expect("released after the call")
            .expect("no panic");
        assert!(waited >= Duration::from_millis(50), "{waited:?}");
        assert!(
            shared.usage().total_held_slot_ms >= 40,
            "the wait is recorded: {:?}",
            shared.usage()
        );
    }

    #[tokio::test]
    async fn an_off_mechanism_never_holds_a_round_even_during_an_interactive_call() {
        let shared =
            SharedPriority::with_poll(PriorityConfig::default(), Duration::from_millis(10));
        let _call = shared.interactive_call();
        assert!(shared.round_boundary().await < Duration::from_millis(5));
        assert_eq!(shared.off_reason(), Some(OffReason::NotEnabled));
        assert_eq!(shared.usage().total_held_slot_ms, 0);
    }
}
