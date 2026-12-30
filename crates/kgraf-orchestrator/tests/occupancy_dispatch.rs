//! The occupancy hold through the real dispatch loop (`occupancy_gate.rs`).
//!
//! Two independent contracts. The work-item cap starts at one, so the first
//! contract runs alone and parks in round 1 (it stays live for the whole test).
//! The test waits until that worker's usage is on the occupancy board, then
//! raises the cap, as the settings slider does, so the second contract becomes
//! dispatchable while the first worker is the only live one. With the first
//! worker at a high occupancy the dispatch waits, is traced, and goes ahead when
//! the hold's limit passes with the first worker still live. At a low occupancy
//! it dispatches at once.

mod support;

use kgraf_core::RunId;
use kgraf_orchestrator::{
    DeferReason, Limits, Orchestrator, OrchestratorConfig, OrchestratorError, OrchestratorHandle,
    RunReport, TraceEvent,
};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use support::*;

const WINDOW: u64 = 200_000;
const MAX_HOLD: Duration = Duration::from_secs(3);
const PREFIX: &str = "occupancy hold:";
type Running = tokio::task::JoinHandle<Result<RunReport, OrchestratorError>>;

fn config(percent: Option<u64>) -> OrchestratorConfig {
    OrchestratorConfig {
        tick: Duration::from_millis(10),
        step_budget: 6,
        speculate_every: None,
        // The costly worker carries 50,000 tokens of an 80,000 stop point (62
        // percent) and the cheap one 100: a threshold of 10 percent separates
        // them.
        occupancy_hold_percent: percent,
        occupancy_max_hold: MAX_HOLD,
        ..OrchestratorConfig::default()
    }
}

/// The occupancy deferrals so far.
///
/// The trace file is read as plain lines: the run holds the trace's lock until
/// it ends, and `TraceLog::open` refuses a locked file.
fn occupancy_events(p: &Parts) -> Vec<String> {
    let text = std::fs::read_to_string(p.dir.join("runs").join("r1").join("trace.jsonl"))
        .unwrap_or_default();
    text.lines()
        // Each line is `{"seq": n, "event": {...}}`.
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| serde_json::from_value::<TraceEvent>(v["event"].clone()).ok())
        .filter_map(|e| match e {
            TraceEvent::Deferred {
                reason: DeferReason::Capacity,
                detail,
                ..
            } if detail.starts_with(PREFIX) => Some(detail),
            _ => None,
        })
        .collect()
}

/// How many different workers have sent a request.
fn dispatched(p: &Parts) -> usize {
    let mut seen: Vec<String> = p.stats.requests().into_iter().map(|r| r.1).collect();
    seen.sort();
    seen.dedup();
    seen.len()
}

async fn wait_for(what: &str, limit: Duration, mut ok: impl AsyncFnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !ok().await {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn stop(p: &Parts, handle: OrchestratorHandle, running: Running) {
    p.alpha.fail_parked.store(true, Ordering::SeqCst);
    p.beta.fail_parked.store(true, Ordering::SeqCst);
    handle.stop().await;
    let _ = running.await;
}

/// Starts the run at a work-item cap of one, waits until the one live worker's
/// usage is on the board, raises the cap, and returns the moment it did.
async fn raise_cap_with_one_live_worker(
    dir: &std::path::Path,
    instruction: &str,
    percent: Option<u64>,
) -> (Parts, OrchestratorHandle, Running, Instant) {
    let first = format!("{instruction} one");
    let second = format!("{instruction} two");
    let plan = plan_json(&[
        c("a", &first, "src/a.rs", &[]),
        c("b", &second, "src/b.rs", &[]),
    ]);
    let mut p = Parts::open(
        dir,
        move |_| plan.clone(),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    p.admission = admission(Limits::new(1, 8).expect("limits"));
    p.alpha.hang.store(true, Ordering::SeqCst);
    p.beta.hang.store(true, Ordering::SeqCst);
    let o = Orchestrator::new(config(percent), p.services(WINDOW)).expect("orchestrator");
    let handle = o.handle();
    let running = tokio::spawn(o.start(RunId::new("r1"), "make a b".into()));
    wait_for(
        "a worker on the board",
        Duration::from_secs(20),
        async || {
            let status = handle.status().await.expect("status");
            status.occupancy.iter().any(|o| o.context_tokens > 0)
                && (p.alpha.hang_reached.load(Ordering::SeqCst)
                    || p.beta.hang_reached.load(Ordering::SeqCst))
        },
    )
    .await;
    assert_eq!(dispatched(&p), 1, "the cap of one admits one worker");
    p.admission
        .gate()
        .set_limits(Limits::new(8, 8).expect("limits"));
    (p, handle, running, Instant::now())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dispatch_waits_while_every_live_worker_is_near_its_stop_point() {
    let dir = tempfile::tempdir().expect("dir");
    let (p, handle, running, released) =
        raise_cap_with_one_live_worker(dir.path(), "COSTLY HANG make", Some(10)).await;

    // The hold is traced, with the worker's figure, and nothing dispatched.
    wait_for(
        "the hold in the trace",
        Duration::from_secs(20),
        async || !occupancy_events(&p).is_empty(),
    )
    .await;
    let events = occupancy_events(&p);
    assert!(events[0].contains("% of its stop point"), "{events:?}");
    assert_eq!(dispatched(&p), 1, "the second dispatch must wait");
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(dispatched(&p), 1, "still inside the hold limit");
    // Traced once for the whole hold, not once per loop tick.
    assert_eq!(occupancy_events(&p).len(), 1);

    // The hold ends on its own: the second worker starts while the first is
    // still parked.
    wait_for(
        "the dispatch after the hold",
        Duration::from_secs(20),
        async || dispatched(&p) == 2,
    )
    .await;
    assert!(
        released.elapsed() >= MAX_HOLD - Duration::from_millis(200),
        "went ahead after {:?}, before the hold limit",
        released.elapsed()
    );
    assert!(
        !p.alpha.live.lock().expect("lock").is_empty()
            || !p.beta.live.lock().expect("lock").is_empty(),
        "the first worker is still live when the second dispatches"
    );
    let events = occupancy_events(&p);
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(events[1].contains("ended after"), "{events:?}");
    stop(&p, handle, running).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dispatch_goes_ahead_at_once_when_the_live_worker_has_room() {
    let dir = tempfile::tempdir().expect("dir");
    let (p, handle, running, released) =
        raise_cap_with_one_live_worker(dir.path(), "HANG make", Some(10)).await;
    wait_for("the second dispatch", Duration::from_secs(20), async || {
        dispatched(&p) == 2
    })
    .await;
    assert!(
        released.elapsed() < MAX_HOLD - Duration::from_millis(500),
        "waited {:?} with room on the board",
        released.elapsed()
    );
    assert!(occupancy_events(&p).is_empty());
    stop(&p, handle, running).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_hold_is_off_when_the_threshold_is_none() {
    let dir = tempfile::tempdir().expect("dir");
    let (p, handle, running, released) =
        raise_cap_with_one_live_worker(dir.path(), "COSTLY HANG make", None).await;
    wait_for("the second dispatch", Duration::from_secs(20), async || {
        dispatched(&p) == 2
    })
    .await;
    assert!(released.elapsed() < MAX_HOLD - Duration::from_millis(500));
    assert!(occupancy_events(&p).is_empty());
    stop(&p, handle, running).await;
}
