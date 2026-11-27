//! The check probe (`orchestrator/check_probe.rs`): a run with a time limit
//! and no measured check durations times the project's gate commands once,
//! and sizes the reserve the limit holds back from it.

mod support;

use kgraf_core::RunId;
use kgraf_orchestrator::{Orchestrator, OrchestratorConfig, TraceEvent, TraceLog};
use std::sync::Arc;
use std::time::Duration;
use support::*;

fn limited(seconds: Option<u64>) -> OrchestratorConfig {
    OrchestratorConfig {
        time_limit: seconds.map(Duration::from_secs),
        ..config()
    }
}

fn time_limits(trace: &[TraceEvent]) -> Vec<String> {
    trace
        .iter()
        .filter_map(|e| match e {
            TraceEvent::TimeLimit { action, .. } => Some(action.clone()),
            _ => None,
        })
        .collect()
}

/// A gate runner whose commands take `ms` and pass, and that counts its runs.
struct TimedGate {
    ms: u64,
    runs: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl kgraf_orchestrator::GateRunner for TimedGate {
    fn commands(&self) -> Vec<String> {
        vec!["cargo test".into()]
    }

    async fn run(
        &self,
        _: kgraf_orchestrator::GateRequest,
    ) -> Result<kgraf_orchestrator::GateVerdict, String> {
        self.runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(self.ms)).await;
        Ok(kgraf_orchestrator::GateVerdict {
            passed: true,
            by: "cargo test".into(),
            output: kgraf_orchestrator::UntrustedText::new("ok"),
        })
    }
}

/// A run with a time limit, a gate runner and `quick` before `long`, with
/// workers that take 400 ms a round.
async fn probe_run(
    dir: &std::path::Path,
    limit: Option<u64>,
    gate_ms: u64,
    solo: bool,
) -> (Vec<TraceEvent>, usize) {
    let mut contracts = serde_json::json!([
        {"id":"quick","instruction":"quick part WRITE src/quick.rs",
         "acceptance":"src/quick.rs exists",
         "writes":[{"path":"src/quick.rs"}],"tools":["write_file"]},
        {"id":"long","instruction":"LONGRUN part WRITE src/long.rs",
         "acceptance":"src/long.rs exists","depends_on":["quick"],
         "writes":[{"path":"src/long.rs"}],"tools":["write_file"]}
    ]);
    if solo {
        // Only `long`, with nothing before it.
        let long = contracts[1].take();
        contracts = serde_json::json!([long]);
        contracts[0]
            .as_object_mut()
            .expect("object")
            .remove("depends_on");
    }
    let plan = serde_json::json!({ "contracts": contracts }).to_string();
    let p = Parts::open(
        dir,
        move |_| plan.clone(),
        |_| SERVES.into(),
        Duration::from_millis(400),
    );
    let gate = Arc::new(TimedGate {
        ms: gate_ms,
        runs: Default::default(),
    });
    let o = Orchestrator::new(limited(limit), p.services(400_000))
        .expect("orchestrator")
        .with_gate_runner(gate.clone());
    tokio::time::timeout(
        Duration::from_secs(30),
        o.start(RunId::new("r1"), "two parts".into()),
    )
    .await
    .expect("the run ends")
    .expect("run");
    let trace = TraceLog::open(&p.dir.join("runs").join("r1").join("trace.jsonl"))
        .await
        .expect("trace")
        .load()
        .await
        .expect("load");
    (trace, gate.runs.load(std::sync::atomic::Ordering::SeqCst))
}

fn probe_records(trace: &[TraceEvent]) -> Vec<(String, Option<u64>)> {
    trace
        .iter()
        .filter_map(|e| match e {
            TraceEvent::Gate {
                gate,
                state,
                duration_ms,
                ..
            } if gate == "check-probe" => Some((state.clone(), *duration_ms)),
            _ => None,
        })
        .collect()
}

/// A fresh project (no earlier run) under a time limit: its gate commands are
/// timed once while the planner works, the measurement is traced, and the
/// attempts that start after it keep back a reserve sized from it. The gate
/// takes 300 ms, so the reserve is 2 x 300 ms with headroom (2.75 s of the 7 s
/// limit) instead of the fixed tenth (0.7 s): the second contract's worker,
/// which needs 11 rounds of 400 ms and starts after the first is verified,
/// stops at 4.25 s, not 6.3 s. Without the probe the worker is not stopped.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fresh_project_measures_its_checks_and_reserves_from_them() {
    let dir = tempfile::tempdir().expect("dir");
    let (trace, gate_runs) = probe_run(dir.path(), Some(7), 300, false).await;
    let probes = probe_records(&trace);
    assert_eq!(probes.len(), 1, "{probes:?}");
    assert_eq!(probes[0].0, "measured");
    assert!(
        probes[0].1.is_some_and(|ms| (300..2_000).contains(&ms)),
        "{probes:?}"
    );
    assert!(
        gate_runs >= 2,
        "the probe and the root gate ran: {gate_runs}"
    );
    let stop = trace.iter().find_map(|e| match e {
        TraceEvent::TimeLimit {
            action,
            worker,
            deadline_ms,
            ..
        } if action == "worker_stopped" && worker.contains("long") => Some(*deadline_ms),
        _ => None,
    });
    assert!(
        stop.is_some_and(|d| (4_200..=4_250).contains(&d)),
        "{:?}",
        time_limits(&trace)
    );
}

/// No time limit, no probe: the gate runs only as the run's own gate.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_a_time_limit_no_probe_runs() {
    let dir = tempfile::tempdir().expect("dir");
    let (trace, _) = probe_run(dir.path(), None, 10, false).await;
    assert_eq!(probe_records(&trace), vec![]);
}

/// A project with history is not probed: the earlier run's durations size the
/// reserve and no scratch run of the checks is made.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_project_with_measured_history_is_not_probed() {
    let dir = tempfile::tempdir().expect("dir");
    let prior = dir.path().join("runs").join("earlier");
    std::fs::create_dir_all(&prior).expect("prior run");
    std::fs::write(
        prior.join("trace.jsonl"),
        r#"{"event":"gate","at_ms":2,"duration_ms":100,"gate":"g","state":"passed","detail":""}"#,
    )
    .expect("prior trace");
    let (trace, _) = probe_run(dir.path(), Some(7), 10, false).await;
    assert_eq!(probe_records(&trace), vec![]);
}

/// The only contract of a fresh project starts at once in a run with no probe,
/// and so would be given the fixed tenth. It waits for the probe instead (the
/// gate takes 300 ms), and its deadline holds back the measured reserve: 6 s
/// limit, 2 x 300 ms with headroom is 2.75 s, so the worker deadline is 3.25 s,
/// not 5.4 s.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_first_attempt_waits_for_the_probe_and_gets_the_measured_reserve() {
    let dir = tempfile::tempdir().expect("dir");
    let (trace, _) = probe_run(dir.path(), Some(6), 300, true).await;
    assert_eq!(probe_records(&trace).len(), 1);
    let stop = trace.iter().find_map(|e| match e {
        TraceEvent::TimeLimit {
            action,
            deadline_ms,
            ..
        } if action == "worker_stopped" => Some(*deadline_ms),
        _ => None,
    });
    assert!(
        stop.is_some_and(|d| (3_200..=3_250).contains(&d)),
        "{:?}",
        time_limits(&trace)
    );
}
