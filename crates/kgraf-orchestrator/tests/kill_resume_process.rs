//! Kill and resume across real processes: a child process runs a real run
//! over fake providers and holds a worker call open; the test kills it with
//! SIGKILL inside that call; a second child resumes the run from the files the
//! first left. The ledger then shows no paid call repeated: every call that
//! was counted before the kill is recorded once, the killed call stays on
//! record as one unreconciled row, and the counted rows per task match an
//! uninterrupted run of the same plan.
//!
//! The children are this test binary run again with `KGRAF_KILL_RESUME_ROLE`
//! set. The held call never ends on its own, so the kill always lands inside
//! the call and the first child cannot finish by itself.
//!
//! Unix only: the test asserts the child died of signal 9, which has no
//! Windows counterpart. The in-process restart tests cover the same record
//! logic on every platform.
#![cfg(unix)]

mod support;

use kgraf_core::RunId;
use kgraf_orchestrator::{Orchestrator, OrchestratorConfig, RunStatus, RunStore};
use kgraf_provider::{CallRecord, Settlement};
use std::collections::BTreeMap;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use support::*;

const WINDOW: u64 = 200_000;
/// Short leases, so the killed process's run lease lapses in the test's time.
const LEASE_TTL_MS: i64 = 300;
/// A guard against a hang, not a budget.
const HANG_GUARD: Duration = Duration::from_secs(60);
const ROLE_VAR: &str = "KGRAF_KILL_RESUME_ROLE";
const DIR_VAR: &str = "KGRAF_KILL_RESUME_DIR";

fn cfg() -> OrchestratorConfig {
    let mut c = config();
    c.lease_ttl_ms = LEASE_TTL_MS;
    c
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
}

fn plan() -> String {
    plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("b", "make b HANG", "src/b.rs", &[]),
    ])
}

fn parts(dir: &Path) -> Parts {
    Parts::open_with(
        dir,
        |_| plan(),
        |_| SERVES.into(),
        Duration::from_millis(5),
        true,
    )
}

fn model_calls_in(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .map(|t| t.matches(r#""type":"model_call""#).count())
        .unwrap_or(0)
}

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + HANG_GUARD;
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The first process: `a` finishes, `b` sits inside its second model call. It
/// tells the parent through a file, then waits to be killed.
fn first_process(dir: &Path) {
    let rt = runtime();
    let p = parts(dir);
    p.alpha.hang.store(true, Ordering::SeqCst);
    p.beta.hang.store(true, Ordering::SeqCst);
    let o = Orchestrator::new(cfg(), p.services(WINDOW)).expect("orchestrator");
    rt.spawn(o.start(RunId::new("r1"), "make a and b".into()));

    let transcript = dir.join("runs/r1/workers/r1-b-r0-a0.jsonl");
    let store = RunStore::new(p.graph.clone());
    wait_for("the held call", || {
        let a_verified = store
            .load(&RunId::new("r1"))
            .ok()
            .flatten()
            .is_some_and(|r| r.is_verified("a"));
        let held = p.alpha.hang_reached.load(Ordering::SeqCst)
            || p.beta.hang_reached.load(Ordering::SeqCst);
        a_verified && held && model_calls_in(&transcript) == 2
    });
    std::fs::write(dir.join("held"), b"1").expect("signal");
    // Waits for the kill. The parent kills it long before this ends.
    std::thread::sleep(HANG_GUARD);
    panic!("the first process was not killed");
}

/// The second process: resumes the run and writes what it saw to a file.
fn second_process(dir: &Path) {
    let rt = runtime();
    let p = Parts::open_with(
        dir,
        |_| panic!("the resumed run must not decompose again"),
        |_| SERVES.into(),
        Duration::from_millis(5),
        true,
    );
    let report = rt
        .block_on(async {
            Orchestrator::new(cfg(), p.services(WINDOW))
                .expect("orchestrator")
                .resume(RunId::new("r1"))
                .await
        })
        .expect("resume");
    let mut out = format!(
        "status={:?}\nverified={}\nplanner_calls={}\n",
        report.status,
        report.verified.join(","),
        p.planner.calls()
    );
    for (_, instruction, round) in p.stats.requests() {
        out.push_str(&format!("request={round}:{instruction}\n"));
    }
    std::fs::write(dir.join("second.txt"), out).expect("result");
}

/// Entry point of both children. Without the role variable it does nothing,
/// so a plain test run passes through it.
#[test]
fn child_process_entry() {
    let (Ok(role), Ok(dir)) = (std::env::var(ROLE_VAR), std::env::var(DIR_VAR)) else {
        return;
    };
    let dir = PathBuf::from(dir);
    match role.as_str() {
        "first" => first_process(&dir),
        "second" => second_process(&dir),
        other => panic!("unknown role {other}"),
    }
}

fn spawn_child(role: &str, dir: &Path) -> std::process::Child {
    Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "child_process_entry",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(ROLE_VAR, role)
        .env(DIR_VAR, dir)
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn child")
}

fn counted_per_task(calls: &[CallRecord]) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for c in calls.iter().filter(|c| c.settlement == Settlement::Counted) {
        *m.entry(c.task_id.clone()).or_insert(0) += 1;
    }
    m
}

/// An uninterrupted run of the same plan: the counted rows a run needs.
fn control_counts() -> BTreeMap<String, usize> {
    let dir = tempfile::tempdir().expect("dir");
    let rt = runtime();
    let p = parts(dir.path());
    let report = rt
        .block_on(async {
            Orchestrator::new(cfg(), p.services(WINDOW))
                .expect("orchestrator")
                .start(RunId::new("r1"), "make a and b".into())
                .await
        })
        .expect("control run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    counted_per_task(&p.ledger.calls().expect("calls"))
}

#[test]
fn a_sigkill_inside_a_worker_call_resumes_with_no_paid_call_repeated() {
    let control = control_counts();

    let dir = tempfile::tempdir().expect("dir");
    let mut first = spawn_child("first", dir.path());
    wait_for("the first process to hold a call", || {
        dir.path().join("held").exists() || first.try_wait().expect("wait").is_some()
    });
    assert!(
        first.try_wait().expect("wait").is_none(),
        "the first process ended before the kill"
    );
    first.kill().expect("SIGKILL");
    let status = first.wait().expect("wait");
    assert_eq!(status.signal(), Some(9), "the child died of SIGKILL");

    // The ledger as the kill left it: the held call is open.
    let before = parts(dir.path()).ledger.calls().expect("calls");
    assert_eq!(
        before
            .iter()
            .filter(|c| c.task_id == "r1/b" && c.settlement == Settlement::Unreconciled)
            .count(),
        1,
        "the killed call is open in the ledger: {before:?}"
    );

    std::thread::sleep(Duration::from_millis(LEASE_TTL_MS as u64 + 150));
    let mut second = spawn_child("second", dir.path());
    wait_for("the second process", || {
        second.try_wait().expect("wait").is_some()
    });
    let status = second.wait().expect("wait");
    assert!(status.success(), "the resume process failed: {status:?}");

    let result = std::fs::read_to_string(dir.path().join("second.txt")).expect("result");
    assert!(result.contains("status=Completed"), "{result}");
    assert!(result.contains("verified=a,b"), "{result}");
    assert!(
        result.contains("planner_calls=0"),
        "no second plan: {result}"
    );
    assert!(
        !result.contains("make a"),
        "the verified contract ran again: {result}"
    );
    assert_eq!(
        result.matches("request=").count(),
        1,
        "only the killed round is issued again: {result}"
    );

    let p = parts(dir.path());
    let after = p.ledger.calls().expect("calls");

    // No row twice, and every row from before the kill is still there once.
    let mut ids: Vec<String> = after.iter().map(|c| format!("{:?}", c.id)).collect();
    let total = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), total, "a call id repeats: {after:?}");
    for c in &before {
        assert_eq!(
            after.iter().filter(|x| x.id == c.id).count(),
            1,
            "call {:?} is recorded once",
            c.id
        );
    }
    // Every row is attributed to an agent and to this run.
    for c in &after {
        assert!(!c.agent_id.is_empty(), "unattributed row: {c:?}");
        assert!(
            c.task_id.starts_with("r1/") || c.agent_id == "orchestrator:r1",
            "row outside the run: {c:?}"
        );
    }
    // The counted worker rows per task equal an uninterrupted run's: nothing
    // was paid for twice. The orchestrator's own rows are one decomposition and
    // one re-grounding, which a resume adds on purpose.
    let mut workers = counted_per_task(&after);
    workers.remove("r1");
    let mut control_workers = control.clone();
    control_workers.remove("r1");
    assert_eq!(workers, control_workers, "{after:?}");
    let planner_kinds: Vec<_> = after
        .iter()
        .filter(|c| c.task_id == "r1" && c.settlement == Settlement::Counted)
        .filter_map(|c| c.trace.kind.clone())
        .collect();
    assert_eq!(planner_kinds, ["decompose", "reground"], "{after:?}");
    // The killed call is kept once, as the unreconciled spend that
    // `kgraf unreconciled` lists.
    let open = p.ledger.unreconciled().expect("unreconciled");
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0].task_id, "r1/b");
    assert_eq!(
        after.iter().filter(|c| c.task_id == "r1/b").count(),
        control["r1/b"] + 1,
        "b has its rounds plus the one killed call: {after:?}"
    );
}
