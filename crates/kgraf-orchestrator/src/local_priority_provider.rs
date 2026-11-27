//! Provider wrappers that put [`crate::local_priority`] in the call path of a
//! shared local server (decision 0100, section 3).
//!
//! A worker's round is one model call, so the round boundary is the start of
//! a call. Wrapping the provider puts the hold and the worker limit in front
//! of every call a worker makes, streamed or not, with no change to the
//! worker loop, and the same wrapper type serves the planner and the box:
//!
//! - [`Role::Interactive`] marks the call as one a person waits on, for as
//!   long as the call runs. Worker calls that are about to start wait.
//! - [`Role::Worker`] waits at the boundary and for a free worker slot, then
//!   holds the slot for the call.
//!
//! Written new, in the shape of `kgraf_provider::RateLimited`, which wraps a
//! provider the same way and routes streaming through itself for the same
//! reason: a stream that bypassed the wrapper would be an unguarded path.

use crate::local_priority::SharedPriority;
use kgraf_core::Protocol;
use kgraf_provider::ratelimit::FailIfDropped;
use kgraf_provider::{
    CallToken, Capabilities, Provider, ProviderError, Request, Response, StreamEvent, Streaming,
};
use std::sync::Arc;

/// Which side of the shared server a wrapped provider serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The planner and the box: a call a person waits on.
    Interactive,
    /// A worker's call.
    Worker,
}

/// A provider whose calls take part in the local server's priority.
pub struct PrioritizedProvider {
    inner: Arc<dyn Provider>,
    shared: Arc<SharedPriority>,
    role: Role,
}

impl PrioritizedProvider {
    pub fn new(inner: Arc<dyn Provider>, shared: Arc<SharedPriority>, role: Role) -> Self {
        Self {
            inner,
            shared,
            role,
        }
    }
}

impl PrioritizedProvider {
    /// What the call holds while it runs: an interactive call's guard or a
    /// worker slot. Only its drop matters.
    ///
    /// A worker call that has to wait tells the ledger so, on the row the
    /// caller opened. While it waits the row carries a wait that has not
    /// ended; once it starts, the wait it served. The slowdown measurement
    /// starts a call's span after that wait (`local_priority_ratio.rs`), so
    /// the hold does not count as slow server time. A call dropped while it
    /// waits sent no request: its row is closed as failed, never left for
    /// the unknown-spend list.
    async fn enter(&self, token: &CallToken<'_>) -> Box<dyn Send> {
        match self.role {
            Role::Interactive => Box::new(self.shared.interactive_call()),
            Role::Worker => {
                if let Some(slot) = self.shared.try_worker_round() {
                    return Box::new(slot);
                }
                let mut guard = FailIfDropped::arm(token);
                let began = std::time::Instant::now();
                let (slot, _) = self.shared.worker_round().await;
                let waited = began.elapsed().as_millis().min(i64::MAX as u128) as i64;
                // The guard stays armed over this write: a cancel here still
                // closes the row as failed, since no request has left.
                if let Err(e) = token.record_queued_async(waited).await {
                    kgraf_diag::record(kgraf_diag::DiagEvent::error(
                        kgraf_diag::catch_all_for("kgraf-orchestrator").code,
                        "kgraf-orchestrator",
                        format!(
                            "could not record the priority wait on call {}: {e}",
                            token.id()
                        ),
                    ));
                }
                guard.disarm();
                Box::new(slot)
            }
        }
    }
}

#[async_trait::async_trait]
impl Provider for PrioritizedProvider {
    fn adapter(&self) -> &'static str {
        self.inner.adapter()
    }

    fn protocol(&self) -> Protocol {
        self.inner.protocol()
    }

    fn resends_reasoning(&self) -> bool {
        self.inner.resends_reasoning()
    }

    fn turns_reasoning_off(&self) -> bool {
        self.inner.turns_reasoning_off()
    }

    fn undelivered_output_tokens(&self, response: &Response) -> Option<u64> {
        self.inner.undelivered_output_tokens(response)
    }

    fn forces_tool_choice(&self) -> bool {
        self.inner.forces_tool_choice()
    }

    async fn complete(
        &self,
        request: &Request,
        token: &CallToken,
    ) -> Result<Response, ProviderError> {
        let _held = self.enter(token).await;
        self.inner.complete(request, token).await
    }

    fn capabilities(&self) -> Capabilities<'_> {
        let inner = self.inner.capabilities();
        Capabilities {
            streaming: inner.streaming.map(|_| self as &dyn Streaming),
            cache_control: inner.cache_control,
            reasoning: inner.reasoning,
        }
    }
}

#[async_trait::async_trait]
impl Streaming for PrioritizedProvider {
    async fn stream(
        &self,
        request: &Request,
        token: &CallToken,
        sink: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<Response, ProviderError> {
        let Some(inner) = self.inner.capabilities().streaming else {
            return Err(ProviderError::CapabilityNotHonored {
                adapter: self.inner.adapter(),
                capability: "streaming",
            });
        };
        let _held = self.enter(token).await;
        inner.stream(request, token, sink).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_priority::{InteractiveCall, PriorityConfig};
    use kgraf_core::TokenUsage;
    use kgraf_provider::Ledger;
    use kgraf_provider::message::{Content, StopReason};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;
    use tokio::sync::Notify;

    /// A server that answers when told to and counts calls running at once.
    struct Server {
        running: AtomicU32,
        peak: AtomicU32,
        started: AtomicU32,
        release: Notify,
        hold: bool,
        streams: bool,
    }

    impl Server {
        fn new(hold: bool) -> Arc<Self> {
            Arc::new(Self {
                running: AtomicU32::new(0),
                peak: AtomicU32::new(0),
                started: AtomicU32::new(0),
                release: Notify::new(),
                hold,
                streams: false,
            })
        }

        /// A server whose adapter streams: its calls come through `stream`.
        fn streaming(hold: bool) -> Arc<Self> {
            Arc::new(Self {
                running: AtomicU32::new(0),
                peak: AtomicU32::new(0),
                started: AtomicU32::new(0),
                release: Notify::new(),
                hold,
                streams: true,
            })
        }
    }

    #[async_trait::async_trait]
    impl Streaming for Server {
        async fn stream(
            &self,
            request: &Request,
            token: &CallToken,
            _sink: &mut (dyn FnMut(StreamEvent) + Send),
        ) -> Result<Response, ProviderError> {
            self.complete(request, token).await
        }
    }

    #[async_trait::async_trait]
    impl Provider for Server {
        fn adapter(&self) -> &'static str {
            "local"
        }
        fn protocol(&self) -> Protocol {
            Protocol::Additive
        }
        fn capabilities(&self) -> Capabilities<'_> {
            Capabilities {
                streaming: self.streams.then_some(self as &dyn Streaming),
                cache_control: None,
                reasoning: None,
            }
        }
        async fn complete(
            &self,
            request: &Request,
            token: &CallToken,
        ) -> Result<Response, ProviderError> {
            self.started.fetch_add(1, Ordering::SeqCst);
            let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(now, Ordering::SeqCst);
            if self.hold {
                self.release.notified().await;
            }
            self.running.fetch_sub(1, Ordering::SeqCst);
            let usage = TokenUsage {
                uncached_input: 1,
                text_output: 1,
                ..TokenUsage::default()
            };
            token.settle(&usage, None)?;
            Ok(Response {
                finish_reason: None,
                model: request.model.clone(),
                content: vec![Content::text("ok")],
                stop_reason: StopReason::EndTurn,
                usage,
                request_id: None,
            })
        }
    }

    fn in_force(slots: u32) -> Arc<SharedPriority> {
        let shared = SharedPriority::with_poll(
            PriorityConfig {
                enabled: true,
                slots: Some(slots),
                shared_local_route: true,
            },
            Duration::from_millis(5),
        );
        shared.set_slowdown(Some(12.0));
        shared
    }

    /// Run `n` calls through `p` at once, each on its own ledger row.
    fn spawn_calls(
        p: &Arc<PrioritizedProvider>,
        ledger: &Arc<Ledger>,
        n: usize,
    ) -> Vec<tokio::task::JoinHandle<()>> {
        (0..n)
            .map(|_| {
                let (p, ledger) = (p.clone(), ledger.clone());
                tokio::spawn(async move {
                    let token = ledger
                        .begin(p.adapter(), p.protocol(), "m", "agent", "task")
                        .expect("begin");
                    token.record_route_async("local").await.expect("route");
                    p.complete(&Request::new("m", "hi", 10), &token)
                        .await
                        .expect("call");
                })
            })
            .collect()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_worker_round_waits_at_the_boundary_while_the_planner_call_runs() {
        let shared = in_force(4);
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        let planner_side = Server::new(true);
        let worker_side = Server::new(false);
        let planner = Arc::new(PrioritizedProvider::new(
            planner_side.clone(),
            shared.clone(),
            Role::Interactive,
        ));
        let worker = Arc::new(PrioritizedProvider::new(
            worker_side.clone(),
            shared.clone(),
            Role::Worker,
        ));

        let interactive = spawn_calls(&planner, &ledger, 1);
        while planner_side.started.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let workers = spawn_calls(&worker, &ledger, 2);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            worker_side.started.load(Ordering::SeqCst),
            0,
            "no worker round starts while the planner call runs"
        );

        planner_side.release.notify_one();
        for h in interactive.into_iter().chain(workers) {
            tokio::time::timeout(Duration::from_secs(5), h)
                .await
                .expect("released")
                .expect("no panic");
        }
        assert_eq!(worker_side.started.load(Ordering::SeqCst), 2);
        assert!(
            shared.usage().total_held_slot_ms > 0,
            "the wait is booked against the cap"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_reserved_slot_caps_worker_calls_one_below_the_slot_count() {
        // Five slots: the reserve fits the cap. Input just now holds it.
        let shared = in_force(5);
        shared.note_user_input();
        assert_eq!(shared.decide().worker_limit, Some(4));
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        let server = Server::new(true);
        let worker = Arc::new(PrioritizedProvider::new(
            server.clone(),
            shared.clone(),
            Role::Worker,
        ));
        let calls = spawn_calls(&worker, &ledger, 7);
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(
            server.running.load(Ordering::SeqCst),
            4,
            "four of five slots run; one stays free for the user"
        );
        for _ in 0..7 {
            server.release.notify_one();
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        for h in calls {
            tokio::time::timeout(Duration::from_secs(5), h)
                .await
                .expect("all run in the end")
                .expect("no panic");
        }
        assert_eq!(server.peak.load(Ordering::SeqCst), 4, "never a fifth");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn with_the_setting_off_workers_run_unhindered_beside_an_interactive_call() {
        let shared = SharedPriority::with_poll(PriorityConfig::default(), Duration::from_millis(5));
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        let planner_side = Server::new(true);
        let worker_side = Server::new(false);
        let planner = Arc::new(PrioritizedProvider::new(
            planner_side.clone(),
            shared.clone(),
            Role::Interactive,
        ));
        let worker = Arc::new(PrioritizedProvider::new(
            worker_side.clone(),
            shared.clone(),
            Role::Worker,
        ));
        let interactive = spawn_calls(&planner, &ledger, 1);
        while planner_side.started.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        for h in spawn_calls(&worker, &ledger, 3) {
            tokio::time::timeout(Duration::from_secs(5), h)
                .await
                .expect("not held")
                .expect("no panic");
        }
        assert_eq!(worker_side.started.load(Ordering::SeqCst), 3);
        planner_side.release.notify_one();
        for h in interactive {
            h.await.expect("no panic");
        }
    }

    /// The slot count for a worker call to wait on: a held planner call.
    fn hold_for_planner(shared: &Arc<SharedPriority>) -> InteractiveCall {
        let guard = shared.interactive_call();
        assert!(shared.decide().hold_rounds);
        guard
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_worker_call_dropped_while_held_sends_nothing_and_is_not_unknown_spend() {
        let shared = in_force(4);
        let _planner = hold_for_planner(&shared);
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        let server = Server::new(false);
        let worker = Arc::new(PrioritizedProvider::new(
            server.clone(),
            shared.clone(),
            Role::Worker,
        ));
        let token = ledger
            .begin(worker.adapter(), worker.protocol(), "m", "agent", "task")
            .expect("begin");
        let request = Request::new("m", "hi", 10);
        let waited =
            tokio::time::timeout(Duration::from_millis(60), worker.complete(&request, &token))
                .await;
        assert!(waited.is_err(), "still held when cancelled");
        // What a stop does: the future is gone and the caller's token goes
        // with it, with no settlement of its own.
        drop(token);
        assert_eq!(server.started.load(Ordering::SeqCst), 0, "no request left");
        let calls = ledger.calls().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].settlement, kgraf_provider::Settlement::Failed);
        assert!(
            ledger.unreconciled().expect("unreconciled").is_empty(),
            "`kgraf unreconciled` lists nothing"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_held_streamed_call_waits_runs_inside_the_slot_and_frees_it() {
        let shared = in_force(4);
        let planner = hold_for_planner(&shared);
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        let server = Server::streaming(true);
        let worker = Arc::new(PrioritizedProvider::new(
            server.clone(),
            shared.clone(),
            Role::Worker,
        ));
        assert!(
            worker.capabilities().streaming.is_some(),
            "a streaming inner stays streaming"
        );
        let run = {
            let (worker, ledger) = (worker.clone(), ledger.clone());
            tokio::spawn(async move {
                let token = ledger
                    .begin(worker.adapter(), worker.protocol(), "m", "agent", "task")
                    .expect("begin");
                let streaming = worker.capabilities().streaming.expect("streams");
                let mut sink = |_: StreamEvent| {};
                streaming
                    .stream(&Request::new("m", "hi", 10), &token, &mut sink)
                    .await
                    .expect("streamed")
            })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            server.started.load(Ordering::SeqCst),
            0,
            "the streamed call waits at the boundary too"
        );
        drop(planner);
        while server.started.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(shared.decide().worker_limit, Some(4));
        server.release.notify_one();
        tokio::time::timeout(Duration::from_secs(5), run)
            .await
            .expect("finished")
            .expect("no panic");
        let calls = ledger.calls().expect("calls");
        assert!(
            calls[0].queued_ms.is_some_and(|ms| ms >= 50),
            "the wait is on the row: {:?}",
            calls[0].queued_ms
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn an_error_in_the_inner_call_frees_the_worker_slot() {
        struct Fails;
        #[async_trait::async_trait]
        impl Provider for Fails {
            fn adapter(&self) -> &'static str {
                "local"
            }
            fn protocol(&self) -> Protocol {
                Protocol::Additive
            }
            async fn complete(
                &self,
                _: &Request,
                _: &CallToken,
            ) -> Result<Response, ProviderError> {
                Err(ProviderError::CapabilityNotHonored {
                    adapter: "local",
                    capability: "x",
                })
            }
        }
        let shared = in_force(4);
        shared.note_user_input();
        let ledger = Ledger::open_in_memory().expect("ledger");
        let worker = PrioritizedProvider::new(Arc::new(Fails), shared.clone(), Role::Worker);
        let token = ledger
            .begin("local", Protocol::Additive, "m", "agent", "task")
            .expect("begin");
        assert!(
            worker
                .complete(&Request::new("m", "hi", 10), &token)
                .await
                .is_err()
        );
        // Four slots, all free again: four calls start at once.
        let held: Vec<_> = (0..4).filter_map(|_| shared.try_worker_round()).collect();
        assert_eq!(held.len(), 4, "the failed call kept no slot");
    }

    /// The cap ends a hold: a planner call longer than the cap stops holding
    /// once the held time reaches 20% of the slot-time.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_cap_ends_a_hold_while_the_planner_call_still_runs() {
        let shared = in_force(2);
        let _planner = hold_for_planner(&shared);
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        let server = Server::new(false);
        let worker = Arc::new(PrioritizedProvider::new(
            server.clone(),
            shared.clone(),
            Role::Worker,
        ));
        let calls = spawn_calls(&worker, &ledger, 1);
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(server.started.load(Ordering::SeqCst), 0, "held");
        // Two slots over ten minutes: the cap is 240 s. Book the rest of it.
        shared.book_held(240_000);
        for h in calls {
            tokio::time::timeout(Duration::from_secs(5), h)
                .await
                .expect("the hold ended at the cap")
                .expect("no panic");
        }
        assert_eq!(server.started.load(Ordering::SeqCst), 1);
        assert!(
            !shared.decide().hold_rounds,
            "past the cap the planner call takes its turn"
        );
    }

    /// The measurement does not count the hold: workers wait at the boundary
    /// beside a planner call that runs alone, and the ledger's own overlap
    /// flag calls that call overlapped, while the admitted spans do not.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn held_workers_do_not_make_the_planner_call_overlapped_or_slow() {
        use crate::local_priority_ratio::admitted_calls;
        let shared = in_force(4);
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        let planner_side = Server::new(true);
        let worker_side = Server::new(false);
        let planner = Arc::new(PrioritizedProvider::new(
            planner_side.clone(),
            shared.clone(),
            Role::Interactive,
        ));
        let worker = Arc::new(PrioritizedProvider::new(
            worker_side.clone(),
            shared.clone(),
            Role::Worker,
        ));
        for round in 1..=6 {
            let call = spawn_calls(&planner, &ledger, 1);
            while planner_side.started.load(Ordering::SeqCst) < round {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            let workers = spawn_calls(&worker, &ledger, 2);
            tokio::time::sleep(Duration::from_millis(150)).await;
            planner_side.release.notify_one();
            for h in call.into_iter().chain(workers) {
                h.await.expect("no panic");
            }
        }
        let rows = ledger.recent_route_calls(Some("local"), 200).expect("rows");
        assert_eq!(rows.len(), 18);
        let long: Vec<_> = rows
            .iter()
            .filter(|r| r.finished_ms - r.started_ms >= 100)
            .collect();
        assert_eq!(long.len(), 18, "every row spans the hold on the clock");
        assert!(long.iter().all(|r| r.overlapped), "the raw flag is fooled");
        let calls = admitted_calls(&rows);
        let planner_calls: Vec<_> = calls.iter().filter(|c| c.latency_ms >= 100).collect();
        assert_eq!(planner_calls.len(), 6, "{calls:?}");
        assert!(
            planner_calls.iter().all(|c| !c.overlapped),
            "the planner's calls ran alone: {planner_calls:?}"
        );
        assert_eq!(calls.iter().filter(|c| c.latency_ms < 100).count(), 12);
    }
}
