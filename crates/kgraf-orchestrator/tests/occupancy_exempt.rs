//! Contracts the occupancy hold never holds (`occupancy_gate::Exemption`).
//!
//! A re-split remainder, a merge-conflict resolver and a gate remediation wait
//! on work whose leases stay held, so a hold on them would only lengthen that
//! wait. Each scenario runs a worker `x` that parks beside the work under test
//! with its occupancy past the hold threshold, so every live worker is full
//! when the exempt contract becomes ready. A rendezvous of first requests keeps
//! `x`'s usage off the board until every other first-round worker has been
//! dispatched, so no first dispatch is held and the order is fixed. A hold that
//! did occur would also open the gate for the rest of the test, so each test
//! asserts that no contract at all was held before the exempt one, except where
//! it names the ordinary contract it expects held.

mod support;

use kgraf_core::RunId;
use kgraf_orchestrator::{
    DeferReason, GateRequest, GateRunner, GateVerdict, Orchestrator, OrchestratorConfig,
    OrchestratorError, OrchestratorHandle, RunReport, RunStore, TraceEvent, UntrustedText,
};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use support::*;

const MAX_HOLD: Duration = Duration::from_secs(3);
const PREFIX: &str = "occupancy hold:";
type Running = tokio::task::JoinHandle<Result<RunReport, OrchestratorError>>;

fn config(percent: u64, split_depth: Option<u32>) -> OrchestratorConfig {
    OrchestratorConfig {
        tick: Duration::from_millis(10),
        step_budget: 6,
        speculate_every: None,
        max_retries: 2,
        max_split_depth: split_depth.unwrap_or(OrchestratorConfig::default().max_split_depth),
        occupancy_hold_percent: Some(percent),
        occupancy_max_hold: MAX_HOLD,
        ..OrchestratorConfig::default()
    }
}

/// The contracts the occupancy hold has deferred so far, from the trace file
/// (read as plain lines: the run holds the trace's lock until it ends).
fn held_contracts(p: &Parts) -> Vec<String> {
    let text = std::fs::read_to_string(p.dir.join("runs").join("r1").join("trace.jsonl"))
        .unwrap_or_default();
    text.lines()
        // Each line is `{"seq": n, "event": {...}}`.
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| serde_json::from_value::<TraceEvent>(v["event"].clone()).ok())
        .filter_map(|e| match e {
            TraceEvent::Deferred {
                contract,
                reason: DeferReason::Capacity,
                detail,
                ..
            } if detail.starts_with(PREFIX) => Some(contract),
            _ => None,
        })
        .collect()
}

async fn wait_for(what: &str, limit: Duration, mut ok: impl AsyncFnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !ok().await {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn verified(p: &Parts) -> Vec<String> {
    RunStore::new(p.graph.clone())
        .load(&RunId::new("r1"))
        .ok()
        .flatten()
        .map(|r| r.verified_contracts)
        .unwrap_or_default()
}

struct Setup {
    window: u64,
    /// First requests that meet before any worker's round 0 answers.
    parties: usize,
    /// The hold threshold, in percent of the stop point.
    percent: u64,
    /// `Some(0)` makes a hand-back child a plain contract; `None` keeps the default.
    split_depth: Option<u32>,
    integration: Option<Arc<FakeIntegration>>,
    gate: Option<Arc<dyn GateRunner>>,
}

/// Runs the plan with worker `x` parked beside it. Returns once `x`'s usage is
/// on the occupancy board.
async fn start(
    dir: &std::path::Path,
    plan: impl Fn(&str) -> String + Send + Sync + 'static,
    setup: Setup,
) -> (Parts, OrchestratorHandle, Running) {
    let p = Parts::open(dir, plan, |_| SERVES.into(), Duration::from_millis(5));
    p.stats
        .rendezvous_parties
        .store(setup.parties, Ordering::SeqCst);
    p.alpha.hang.store(true, Ordering::SeqCst);
    p.beta.hang.store(true, Ordering::SeqCst);
    let mut services = p.services(setup.window);
    if let Some(i) = setup.integration {
        services.workspaces = i;
    }
    let mut o = Orchestrator::new(config(setup.percent, setup.split_depth), services)
        .expect("orchestrator");
    if let Some(g) = setup.gate {
        o = o.with_gate_runner(g);
    }
    let handle = o.handle();
    let running = tokio::spawn(o.start(RunId::new("r1"), "make all".into()));
    wait_for("x on the board", Duration::from_secs(20), async || {
        let s = handle.status().await.expect("status");
        s.occupancy
            .iter()
            .any(|o| o.worker.contains("-x-") && o.context_tokens > 0)
    })
    .await;
    (p, handle, running)
}

async fn stop(p: &Parts, handle: OrchestratorHandle, running: Running) {
    p.alpha.fail_parked.store(true, Ordering::SeqCst);
    p.beta.fail_parked.store(true, Ordering::SeqCst);
    handle.stop().await;
    let _ = running.await;
}

/// A gate runner whose gate `gate:h` fails once, then passes.
struct FailOnce {
    runs: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl GateRunner for FailOnce {
    fn commands(&self) -> Vec<String> {
        vec!["cargo test --workspace".into()]
    }

    async fn run(&self, request: GateRequest) -> Result<GateVerdict, String> {
        let first_of_h = {
            let mut runs = self.runs.lock().expect("lock");
            let first = request.gate == "gate:h" && !runs.contains(&request.gate);
            runs.push(request.gate.clone());
            first
        };
        Ok(GateVerdict {
            passed: !first_of_h,
            by: "cargo test --workspace".into(),
            output: UntrustedText::new(if first_of_h { "error: failed" } else { "ok" }),
        })
    }
}

/// A re-split remainder: `big` hands back and its child `big.h1` is ready while
/// `x` is the one live worker, past the threshold. The small window makes the
/// 9,000-token round 0 of `BIG` pass the stop point (8,000); `x`'s 100 tokens are 1.25
/// percent of it, past the threshold of 1.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_remainder_dispatches_during_a_hold() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("x", "HANG make x", "src/x.rs", &[]),
        c("big", "BIG part", "src/big.rs", &[]),
    ]);
    let began = Instant::now();
    let (p, handle, running) = start(
        dir.path(),
        move |_| plan.clone(),
        Setup {
            window: 10_000,
            parties: 2,
            percent: 1,
            split_depth: Some(0),
            integration: None,
            gate: None,
        },
    )
    .await;
    wait_for(
        "the remainder verified",
        Duration::from_secs(20),
        async || verified(&p).iter().any(|c| c == "big.h1"),
    )
    .await;
    assert!(
        began.elapsed() < MAX_HOLD,
        "the remainder waited {:?}",
        began.elapsed()
    );
    assert!(held_contracts(&p).is_empty(), "{:?}", held_contracts(&p));
    stop(&p, handle, running).await;
}

/// A merge-conflict resolver dispatches while every live worker is full.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_resolver_dispatches_during_a_hold() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("x", "COSTLY HANG xw", "src/x.rs", &[]),
        c("a", "make a", "src/a.rs", &[]),
    ]);
    let integration = FakeIntegration::new(dir.path().join("worktrees"));
    integration
        .conflict_once
        .lock()
        .expect("lock")
        .insert("a".into());
    let began = Instant::now();
    let (p, handle, running) = start(
        dir.path(),
        move |_| plan.clone(),
        Setup {
            window: 200_000,
            parties: 2,
            percent: 10,
            split_depth: None,
            integration: Some(integration),
            gate: None,
        },
    )
    .await;
    wait_for("a verified", Duration::from_secs(20), async || {
        verified(&p).iter().any(|c| c == "a")
    })
    .await;
    assert!(
        began.elapsed() < MAX_HOLD,
        "the resolver waited {:?}",
        began.elapsed()
    );
    assert!(held_contracts(&p).is_empty(), "{:?}", held_contracts(&p));
    stop(&p, handle, running).await;
}

/// A gate remediation (`fix-h-1`) dispatches while every live worker is full,
/// and `z`, an ordinary contract that becomes ready in the same state, is held.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_remediation_dispatches_during_a_hold_and_an_ordinary_contract_waits() {
    let dir = tempfile::tempdir().expect("dir");
    let huge = format!("huge {}", "x ".repeat(75_000));
    let top = serde_json::json!({"contracts":[
        {"id":"x","instruction":"COSTLY HANG xw WRITE src/x.rs","acceptance":"ok","writes":[{"path":"src/x.rs"}]},
        {"id":"h","instruction": huge,"acceptance":"ok","writes":[{"path":"src/h.rs"}]},
        {"id":"z","instruction":"z WRITE src/z.rs","acceptance":"ok","writes":[{"path":"src/z.rs"}],
         "depends_on":["h"],"tools":["write_file"]}
    ]})
    .to_string();
    // The two parts are independent: both are dispatched with `x` (three first
    // requests meet), before `x`'s usage reaches the board.
    let split = plan_json(&[
        c("p1", "part one", "src/h1.rs", &[]),
        c("p2", "part two", "src/h2.rs", &[]),
    ]);
    let integration = FakeIntegration::new(dir.path().join("worktrees"));
    let gate: Arc<dyn GateRunner> = Arc::new(FailOnce {
        runs: Mutex::new(Vec::new()),
    });
    let (p, handle, running) = start(
        dir.path(),
        move |prompt| {
            if prompt.contains("Split this contract") {
                split.clone()
            } else {
                top.clone()
            }
        },
        Setup {
            window: 200_000,
            parties: 3,
            percent: 10,
            split_depth: None,
            integration: Some(integration),
            gate: Some(gate),
        },
    )
    .await;
    wait_for("z held", Duration::from_secs(30), async || {
        held_contracts(&p).iter().any(|c| c == "z")
    })
    .await;
    let held = held_contracts(&p);
    assert!(
        held.iter().all(|c| c == "z"),
        "only the ordinary contract is held: {held:?}"
    );
    let trace = std::fs::read_to_string(p.dir.join("runs").join("r1").join("trace.jsonl"))
        .unwrap_or_default();
    assert!(
        trace.contains(r#""event":"dispatch","at_ms"#)
            && trace
                .lines()
                .any(|l| l.contains(r#""event":"dispatch""#)
                    && l.contains(r#""contract":"fix-h-1""#)),
        "the remediation was dispatched while every live worker was full"
    );
    stop(&p, handle, running).await;
}
