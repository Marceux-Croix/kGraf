//! Rate-limit waits reach the trace while the run is still going, not only at
//! its end: a benchmark run killed at its time limit has no end record, so the
//! waits written when a worker finishes are the only ones it keeps.

mod support;

use kgraf_core::RunId;
use kgraf_orchestrator::{
    Limits, Orchestrator, OrchestratorConfig, RateLimitWaitsSource, RouteWaits, RunStatus,
    TraceEvent, TraceLog,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use support::*;

const WINDOW: u64 = 200_000;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_waiting_route_is_recorded_when_a_worker_finishes_not_only_at_run_end() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        move |_| plan.clone(),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    // A limiter whose totals grow on every read, as a busy route's would.
    let reads = Arc::new(AtomicU64::new(0));
    let counter = reads.clone();
    let source: RateLimitWaitsSource = Arc::new(move || {
        let n = counter.fetch_add(1, Ordering::SeqCst) + 1;
        vec![RouteWaits {
            route: "slow".into(),
            waited_ms: 100 * n,
            waits: n,
        }]
    });
    let config = OrchestratorConfig {
        tick: Duration::from_millis(10),
        step_budget: 6,
        speculate_every: None,
        ..OrchestratorConfig::default()
    };
    let _ = Limits::default();
    let o = Orchestrator::new(config, p.services(WINDOW))
        .expect("orchestrator")
        .with_rate_limit_waits(source);
    let report = o
        .start(RunId::new("r1"), "make a".into())
        .await
        .expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");

    let trace = TraceLog::open(&p.dir.join("runs").join("r1").join("trace.jsonl"))
        .await
        .expect("trace")
        .load()
        .await
        .expect("load");
    let first_wait = trace
        .iter()
        .position(|e| matches!(e, TraceEvent::RateLimitWaits { .. }))
        .expect("a rate_limit_waits record");
    let first_merge = trace
        .iter()
        .position(|e| matches!(e, TraceEvent::Integration { .. }))
        .expect("an integration record");
    assert!(
        first_wait < first_merge,
        "the wait record came after the merge-back: {first_wait} vs {first_merge}"
    );
    let totals: Vec<u64> = trace
        .iter()
        .filter_map(|e| match e {
            TraceEvent::RateLimitWaits { waited_ms, .. } => Some(*waited_ms),
            _ => None,
        })
        .collect();
    assert!(totals.len() >= 2, "a record per change: {totals:?}");
    assert!(
        totals.windows(2).all(|w| w[0] < w[1]),
        "running totals only grow: {totals:?}"
    );
}
