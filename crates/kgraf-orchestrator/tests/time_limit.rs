//! The run's time limit applied to its workers (`run_deadline.rs`).
//!
//! A worker under a run with a time limit stops before the limit, and its
//! tree is verified and merged inside it; no attempt starts when the time
//! left cannot hold one round; a run without a limit is unchanged.

#[path = "time_limit/diag.rs"]
mod diag;
mod support;

use diag::{Stalls, timeline};
use kgraf_core::RunId;
use kgraf_orchestrator::{
    Clock, OpenContract, Orchestrator, OrchestratorConfig, RunReport, RunStatus, SystemClock,
    TraceEvent, TraceLog, Verdict, VerifiedCommit, Verifier,
};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::*;

fn plan(instruction: &str) -> String {
    serde_json::json!({"contracts":[
        {"id":"long","instruction":instruction,
         "acceptance":"src/long.rs exists",
         "writes":[{"path":"src/long.rs"}],"tools":["write_file"]}
    ]})
    .to_string()
}

fn limited(seconds: Option<u64>) -> OrchestratorConfig {
    OrchestratorConfig {
        time_limit: seconds.map(Duration::from_secs),
        ..config()
    }
}

async fn run(p: &Parts, config: OrchestratorConfig) -> (RunReport, Duration, Vec<TraceEvent>) {
    run_with(p, config, None).await
}

/// [`run`] with `verifier` in place of the harness's when set.
async fn run_with(
    p: &Parts,
    config: OrchestratorConfig,
    verifier: Option<Arc<dyn Verifier>>,
) -> (RunReport, Duration, Vec<TraceEvent>) {
    run_on(p, config, verifier, None).await
}

/// [`run_with`] on `clock` in place of the system clock when set.
async fn run_on(
    p: &Parts,
    config: OrchestratorConfig,
    verifier: Option<Arc<dyn Verifier>>,
    clock: Option<Arc<dyn Clock>>,
) -> (RunReport, Duration, Vec<TraceEvent>) {
    let mut services = p.services(200_000);
    if let Some(v) = verifier {
        services.verifier = v;
    }
    if let Some(c) = clock {
        services.clock = c;
    }
    let o = Orchestrator::new(config, services).expect("orchestrator");
    let started = Instant::now();
    let called_ms = now_ms();
    let stalls = Stalls::start(called_ms);
    let report = tokio::time::timeout(
        Duration::from_secs(30),
        o.start(RunId::new("r1"), "a long part".into()),
    )
    .await
    .expect("the run ends")
    .expect("run");
    let took = started.elapsed();
    stalls.report().await;
    let trace = TraceLog::open(&p.dir.join("runs").join("r1").join("trace.jsonl"))
        .await
        .expect("trace")
        .load()
        .await
        .expect("load");
    timeline(called_ms, took, &report, &trace);
    (report, took, trace)
}

fn time_limits(trace: &[TraceEvent]) -> Vec<(String, bool)> {
    trace
        .iter()
        .filter_map(|e| match e {
            TraceEvent::TimeLimit { action, cut, .. } => Some((action.clone(), *cut)),
            _ => None,
        })
        .collect()
}

fn finished(trace: &[TraceEvent]) -> Vec<(String, u32)> {
    trace
        .iter()
        .filter_map(|e| match e {
            TraceEvent::WorkerFinished { outcome, steps, .. } => Some((outcome.clone(), *steps)),
            _ => None,
        })
        .collect()
}

fn dispatches(trace: &[TraceEvent]) -> usize {
    trace
        .iter()
        .filter(|e| matches!(e, TraceEvent::Dispatch { .. }))
        .count()
}

/// The diagnosed failure, scaled down: a worker whose rounds take 400 ms needs
/// eleven of them (4.4 s) and the run has 4 s. It stops before the worker
/// deadline (3.6 s: the limit less its tenth held back), its tree is verified
/// as it stands and merged, and the run completes inside the limit. Without
/// the deadline it runs all eleven rounds, past the limit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_worker_under_a_time_limit_stops_before_it_and_its_tree_is_verified() {
    let dir = tempfile::tempdir().expect("dir");
    let instruction = "LONGRUN part WRITE src/long.rs";
    let p = Parts::open(
        dir.path(),
        move |_| plan(instruction),
        |_| SERVES.into(),
        Duration::from_millis(400),
    );
    let (report, took, trace) = run(&p, limited(Some(4))).await;
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(report.verified, vec!["long".to_owned()]);
    assert!(took < Duration::from_secs(4), "the run took {took:?}");

    let ended = finished(&trace);
    assert_eq!(ended.len(), 1, "one attempt: {ended:?}");
    assert_eq!(ended[0].0, "budget_exhausted");
    assert!(
        ended[0].1 < 11,
        "stopped before its eleven rounds: {ended:?}"
    );
    let stops = time_limits(&trace);
    assert_eq!(
        stops,
        vec![
            ("worker_stopped".to_owned(), false),
            ("tree_verified".to_owned(), false)
        ]
    );
    let stopped = trace
        .iter()
        .find_map(|e| match e {
            TraceEvent::TimeLimit {
                limit_ms,
                deadline_ms,
                elapsed_ms,
                remaining_ms,
                ..
            } => Some((*limit_ms, *deadline_ms, *elapsed_ms, *remaining_ms)),
            _ => None,
        })
        .expect("stop");
    assert_eq!((stopped.0, stopped.1), (4_000, 3_600));
    assert!(stopped.2 <= 3_700, "stopped {} ms in", stopped.2);
    assert!(stopped.3 <= 3_600);
    assert!(
        report
            .notices
            .iter()
            .any(|n| n.contains("stopped at its time limit") && n.contains("verified as it stands")),
        "{:?}",
        report.notices
    );
}

/// An earlier run of the project measured a 1 s verification and a 1 s gate
/// (its trace records the durations). A run under a 4 s limit keeps back that
/// time with headroom, held at half the limit (2 s), instead of the fixed
/// tenth (0.4 s): the worker deadline is 2 s, not 3.6 s, and the run still
/// ends inside its limit with the tree verified. Without the history the
/// deadline is the fixed 3.6 s (the test above).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_reserve_follows_the_checks_an_earlier_run_measured() {
    let dir = tempfile::tempdir().expect("dir");
    let prior = dir.path().join("runs").join("earlier");
    std::fs::create_dir_all(&prior).expect("prior run");
    std::fs::write(
        prior.join("trace.jsonl"),
        concat!(
            r#"{"event":"verdict","at_ms":1,"duration_ms":1000,"contract":"c","worker":"w","passed":true,"detail":"d"}"#,
            "\n",
            r#"{"event":"gate","at_ms":2,"duration_ms":1000,"gate":"g","state":"passed","detail":""}"#,
            "\n"
        ),
    )
    .expect("prior trace");
    let instruction = "LONGRUN part WRITE src/long.rs";
    let p = Parts::open(
        dir.path(),
        move |_| plan(instruction),
        |_| SERVES.into(),
        Duration::from_millis(400),
    );
    let (report, took, trace) = run(&p, limited(Some(4))).await;
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert!(took < Duration::from_secs(4), "the run took {took:?}");
    let deadline = trace.iter().find_map(|e| match e {
        TraceEvent::TimeLimit {
            action,
            deadline_ms,
            ..
        } if action == "worker_stopped" => Some(*deadline_ms),
        _ => None,
    });
    assert_eq!(deadline, Some(2_000), "{trace:?}");
}

/// A worker cut at the deadline with nothing written leaves the contract to
/// retry, and no time is left for a round: the retry is not started, a notice
/// and a trace record say so with the numbers, and the run ends with what it
/// has. Without the gate a second attempt is dispatched past the deadline.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_attempt_starts_when_the_time_left_is_below_the_floor() {
    let dir = tempfile::tempdir().expect("dir");
    let instruction = "HOLDME part WRITE src/long.rs";
    let p = Parts::open(
        dir.path(),
        move |_| plan(instruction),
        |_| SERVES.into(),
        Duration::from_millis(1),
    );
    // Never released: the first round runs until the deadline cuts it.
    let _held = p.hold_workers("HOLDME");
    let (report, took, trace) = run(&p, limited(Some(2))).await;
    assert!(took < Duration::from_secs(5), "the run took {took:?}");
    assert_eq!(dispatches(&trace), 1, "no second attempt");
    assert_eq!(
        time_limits(&trace),
        vec![
            ("worker_stopped".to_owned(), true),
            ("attempt_refused".to_owned(), false)
        ]
    );
    match &report.status {
        RunStatus::Blocked { reason } => {
            assert!(
                reason.contains("no attempt could start at the time limit"),
                "{reason}"
            );
        }
        other => panic!("expected blocked, got {other:?}"),
    }
    assert!(
        report
            .notices
            .iter()
            .any(|n| n.contains("no attempt was started at the time limit")),
        "{:?}",
        report.notices
    );
    assert!(report.verified.is_empty());
}

/// Without a time limit the same slow worker is not stopped: it runs all
/// eleven rounds and completes, and nothing about time is traced.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_a_time_limit_a_slow_worker_runs_to_its_answer() {
    let dir = tempfile::tempdir().expect("dir");
    let instruction = "LONGRUN part WRITE src/long.rs";
    let p = Parts::open(
        dir.path(),
        move |_| plan(instruction),
        |_| SERVES.into(),
        Duration::from_millis(50),
    );
    let (report, _, trace) = run(&p, limited(None)).await;
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(finished(&trace), vec![("completed".to_owned(), 11)]);
    assert!(time_limits(&trace).is_empty());
}

/// A verifier whose check is `true`: it passes any tree.
struct Vacuous;

#[async_trait::async_trait]
impl Verifier for Vacuous {
    async fn verify(
        &self,
        _contract: &OpenContract,
        _workspace: &std::path::Path,
        _result: &kgraf_runtime::WorkerResult,
    ) -> Result<Verdict, String> {
        Ok(Verdict::Pass {
            by: "true".into(),
            commit: None,
            notices: Vec::new(),
        })
    }

    async fn recheck(&self, _commit: &VerifiedCommit) -> Result<bool, String> {
        Ok(true)
    }
}

fn slow_part(dir: &std::path::Path) -> Parts {
    Parts::open(
        dir,
        move |_| plan("LONGRUN part WRITE src/long.rs"),
        |_| SERVES.into(),
        Duration::from_millis(400),
    )
}

fn verdicts(trace: &[TraceEvent]) -> Vec<(bool, String)> {
    trace
        .iter()
        .filter_map(|e| match e {
            TraceEvent::Verdict { passed, detail, .. } => Some((*passed, detail.clone())),
            _ => None,
        })
        .collect()
}

/// Whether the run's own `worker_stopped` record has the worker returning
/// after its deadline, as the run measured it.
fn worker_was_late(trace: &[TraceEvent]) -> bool {
    trace.iter().any(|e| {
        matches!(e, TraceEvent::TimeLimit { action, elapsed_ms, deadline_ms, .. }
            if action == "worker_stopped" && elapsed_ms > deadline_ms)
    })
}

/// Whether the run recorded that it ended past its limit.
fn overran(trace: &[TraceEvent]) -> bool {
    time_limits(trace).contains(&("limit_overrun".to_owned(), false))
}

/// The run said it ended past its limit: the `limit_overrun` record and a
/// notice with the overrun.
fn assert_overrun_said(report: &RunReport, trace: &[TraceEvent]) {
    assert!(overran(trace), "{:?}", time_limits(trace));
    assert!(
        report
            .notices
            .iter()
            .any(|n| n.contains("the run ended") && n.contains("past its 4 s time limit")),
        "{:?}",
        report.notices
    );
}

/// The overrun notice names the late worker as its cause.
fn assert_late_worker_named(report: &RunReport) {
    assert!(
        report.notices.iter().any(|n| n.contains("the run ended")
            && n.contains("worker r1-long-r0-a0 ended")
            && n.contains("past its deadline at 3600 ms")),
        "{:?}",
        report.notices
    );
}

/// The limit's promise as the run keeps it. A worker that returns by its
/// deadline leaves the reserve for verification and merge, and a round still
/// running at the limit is stopped there wherever it waits (the runtime's
/// hard cut), so a run ends inside its limit or says it did not. Without an
/// overrun record, the run's own clock (its session end less its start) must
/// read inside the limit; the test's wall clock, which also counts setup and
/// the report, is only a loose sanity bound. With one (a captured run, before
/// the hard cut, ended 1.05 s past the 4 s limit reporting "0 s before its
/// deadline"), the run must say so in a notice.
fn in_limit_or_said_late(p: &Parts, report: &RunReport, took: Duration, trace: &[TraceEvent]) {
    if overran(trace) {
        assert_overrun_said(report, trace);
        return;
    }
    let elapsed = run_clock_elapsed(p, trace);
    assert!(
        elapsed <= 4_000,
        "the run's clock read {elapsed} ms at its end"
    );
    // The test's wall clock also counts the setup before the run's clock
    // starts and the report after it ends: a loose sanity bound only.
    assert!(took < Duration::from_secs(6), "the run took {took:?}");
}

/// The run's own elapsed time at its end: its session end, less its start
/// (a `time_limit` record's time less its elapsed).
fn run_clock_elapsed(p: &Parts, trace: &[TraceEvent]) -> i64 {
    let started = trace
        .iter()
        .find_map(|e| match e {
            TraceEvent::TimeLimit {
                at_ms, elapsed_ms, ..
            } => Some(at_ms - i64::try_from(*elapsed_ms).expect("ms")),
            _ => None,
        })
        .expect("a time_limit record");
    let record = kgraf_orchestrator::RunStore::new(p.graph.clone())
        .load(&RunId::new("r1"))
        .expect("load")
        .expect("record");
    record.session_end_ms.expect("ended") - started
}

/// The system clock with an offset a test moves forward: the run's clock
/// jumps while the worker's runtime clock does not.
#[derive(Default)]
struct Jumping(std::sync::atomic::AtomicI64);

impl Clock for Jumping {
    fn now_ms(&self) -> i64 {
        SystemClock.now_ms() + self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// A worker returns past its deadline as the run measures it (the run's
/// clock jumps 2 s while the worker runs, as a round slowed outside its
/// cuttable calls makes it return late). The stop notice gives the
/// milliseconds past the deadline, and the run's end says it overran its
/// limit and names the worker, with a `limit_overrun` record. Without the
/// change the stop reads "0 s before its deadline" and nothing mentions the
/// overrun.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_that_ends_past_its_limit_says_so_and_names_the_late_worker() {
    let dir = tempfile::tempdir().expect("dir");
    let p = slow_part(dir.path());
    let clock = Arc::new(Jumping::default());
    let jump = clock.clone();
    // The jump lands once the worker has made its first request: after the
    // dispatch fixed its deadlines on the runtime's clock, and before it
    // stops (it runs for seconds).
    let stats = p.stats.clone();
    tokio::spawn(async move {
        while stats.requests().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        jump.0.store(2_000, std::sync::atomic::Ordering::SeqCst);
    });
    let (report, _, trace) = run_on(
        &p,
        limited(Some(4)),
        Some(Arc::new(Vacuous)),
        Some(clock as Arc<dyn Clock>),
    )
    .await;
    assert!(worker_was_late(&trace), "{:?}", time_limits(&trace));
    assert!(
        report
            .notices
            .iter()
            .any(|n| n.contains("stopped at its time limit")
                && n.contains("ms past its deadline at 3600 ms")),
        "{:?}",
        report.notices
    );
    assert_overrun_said(&report, &trace);
    assert_late_worker_named(&report);
}

/// A run that fails past its time limit still says it overran: its trace
/// holds the `limit_overrun` record. The planner answers no plan, and the
/// run's clock jumps 10 s as it is asked, so the failure comes past the 4 s
/// limit. Without the error path's report the trace has no such record.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_that_fails_past_its_limit_still_records_the_overrun() {
    let dir = tempfile::tempdir().expect("dir");
    let clock = Arc::new(Jumping::default());
    let jump = clock.clone();
    let p = Parts::open(
        dir.path(),
        move |_| {
            jump.0.store(10_000, std::sync::atomic::Ordering::SeqCst);
            "this is not a plan".into()
        },
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let mut services = p.services(200_000);
    services.clock = clock;
    let err = Orchestrator::new(limited(Some(4)), services)
        .expect("orchestrator")
        .start(RunId::new("r1"), "a long part".into())
        .await
        .expect_err("no plan");
    let trace = TraceLog::open(&p.dir.join("runs").join("r1").join("trace.jsonl"))
        .await
        .expect("trace")
        .load()
        .await
        .expect("load");
    assert!(overran(&trace), "{err}: {:?}", time_limits(&trace));
}

/// The diagnosed failure: the contract's check is `true`, so the stopped
/// worker's tree was refused as unjudgeable and the run delivered nothing.
/// With no attempt able to start, the tree is accepted on that check, and a
/// trace record and a notice say why. Without the change the verdict is a
/// failure ("checks nothing") and the run is blocked.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_stopped_at_the_limit_is_accepted_by_a_check_that_checks_nothing() {
    let dir = tempfile::tempdir().expect("dir");
    let p = slow_part(dir.path());
    let (report, took, trace) = run_with(&p, limited(Some(4)), Some(Arc::new(Vacuous))).await;
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(report.verified, vec!["long".to_owned()]);
    in_limit_or_said_late(&p, &report, took, &trace);
    assert!(
        time_limits(&trace).contains(&("tree_verified".to_owned(), false)),
        "{:?}",
        time_limits(&trace)
    );
    assert!(
        report
            .notices
            .iter()
            .any(|n| n.contains("no further attempt could run") && n.contains("checks nothing")),
        "{:?}",
        report.notices
    );
}

/// A stopped worker's tree that fails its check ends the run held, with the
/// verification's own reason, as today. Nothing is merged.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tree_stopped_at_the_limit_that_fails_its_check_ends_blocked_with_the_reason() {
    let dir = tempfile::tempdir().expect("dir");
    let p = slow_part(dir.path());
    *p.verifier.require.lock().expect("lock") = Some("NEVER PRESENT".into());
    let (report, _, trace) = run(&p, limited(Some(4))).await;
    assert!(
        matches!(report.status, RunStatus::Blocked { .. }),
        "{:?}",
        report.status
    );
    assert!(report.verified.is_empty());
    let v = verdicts(&trace);
    if worker_was_late(&trace) {
        // The worker returned past its deadline (see `in_limit_or_said_late`):
        // the little left of the limit may not hold the check, so the
        // verdict is the check's or the limit's. A run past its limit must
        // say so.
        if overran(&trace) {
            assert_overrun_said(&report, &trace);
        }
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(
            !v[0].0
                && (v[0].1.contains("missing or wrong")
                    || v[0].1.contains("before the run's time limit")),
            "{v:?}"
        );
        return;
    }
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(!v[0].0 && v[0].1.contains("missing or wrong"), "{v:?}");
    // The blocked reason keeps the time-limit part and names the contract and
    // the verification's own failure.
    let RunStatus::Blocked { reason } = &report.status else {
        unreachable!()
    };
    assert!(
        reason.contains("the tree stopped at the time limit was verified and refused: long: ")
            && reason.contains("missing or wrong"),
        "{reason}"
    );
}

/// The verification of a limit-stopped tree runs inside the time left to the
/// limit: a check that would outlast it is stopped and named, and the run
/// ends before its limit instead of after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_verification_of_a_tree_stopped_at_the_limit_never_runs_past_the_limit() {
    let dir = tempfile::tempdir().expect("dir");
    let p = slow_part(dir.path());
    *p.verifier.delay.lock().expect("lock") = Duration::from_secs(20);
    let (report, took, trace) = run(&p, limited(Some(4))).await;
    assert!(took < Duration::from_secs(5), "the run took {took:?}");
    assert!(
        matches!(report.status, RunStatus::Blocked { .. }),
        "{:?}",
        report.status
    );
    let v = verdicts(&trace);
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(
        !v[0].0 && v[0].1.contains("before the run's time limit"),
        "{v:?}"
    );
}
