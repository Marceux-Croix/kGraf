//! Intake rows the loop never uses or loses: a planner answer nothing asks
//! for is resolved so the watermark passes it, and a loop dropped between a
//! row's append and its fold folds the row exactly once on resume.
//!
//! Order is asserted, never wall time.

mod support;

use kgraf_core::RunId;
use kgraf_orchestrator::{
    InboundKind, Orchestrator, OrchestratorConfig, RunStatus, RunStore, channel_port,
};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::*;

const WINDOW: u64 = 200_000;
const HANG_GUARD: Duration = Duration::from_secs(20);

fn concurrent() -> OrchestratorConfig {
    OrchestratorConfig {
        reground_every: 1,
        concurrent_planner: true,
        ..config()
    }
}

fn record_of(p: &Parts) -> kgraf_orchestrator::RunStateRecord {
    RunStore::new(p.graph.clone())
        .load(&RunId::new("r1"))
        .expect("load")
        .expect("record")
}

fn record_on_disk(dir: &std::path::Path) -> Option<kgraf_orchestrator::RunStateRecord> {
    let g = kgraf_graph::GraphStore::open_read_only(&dir.join("graph.db"), dir).ok()?;
    RunStore::new(Arc::new(std::sync::Mutex::new(g)))
        .load(&RunId::new("r1"))
        .ok()
        .flatten()
}

/// What a dead process's leases come to for a resume (this test process is
/// alive, so they are released the way a takeover releases them).
fn release_killed_leases(p: &Parts) {
    let g = p.graph.lock().expect("lock");
    let reg = kgraf_graph::LeaseRegistry::new(&g);
    let holders: std::collections::BTreeSet<String> = reg
        .all()
        .expect("leases")
        .into_iter()
        .map(|l| l.agent_id)
        .collect();
    for h in holders {
        reg.release_all(&h).expect("release");
    }
}

fn snapshot(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).expect("mkdir");
    for entry in std::fs::read_dir(from).expect("read dir") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("type").is_dir() {
            snapshot(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copy");
        }
    }
}

/// A planner answer for a contract no step will ask for: a killed process
/// appended it, and the resume has no use for it. Its row is resolved, so
/// the watermark passes it (unresolved, it held the watermark below it for
/// the rest of the run, and every fold read everything past it again), and
/// its ledger call is charged once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_planner_answer_nothing_asks_for_is_resolved() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let planner = {
        let plan = plan.clone();
        move |_: &str| plan.clone()
    };
    let row_id;
    let cost;
    {
        let p = Parts::open_with(
            dir.path(),
            planner.clone(),
            |_| SERVES.into(),
            Duration::from_millis(20),
            true,
        );
        let _held = p.hold_workers("make a");
        let o = Orchestrator::new(concurrent(), p.services(WINDOW)).expect("orchestrator");
        let handle = o.handle();
        let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
        handle
            .published(|s| s.status.as_ref().is_some_and(|s| !s.in_flight.is_empty()))
            .await;
        handle.stop().await;
        let report = run.await.expect("join").expect("run");
        assert_eq!(report.status, RunStatus::Stopped);
        let ledger = p.ledger.clone();
        let call = tokio::task::spawn_blocking(move || {
            let token = ledger
                .begin(
                    "fake-plan",
                    kgraf_core::Protocol::Additive,
                    PLAN_MODEL,
                    "orchestrator:r1",
                    "r1",
                )
                .expect("begin");
            let id = token.id().clone();
            token
                .settle(
                    &kgraf_core::TokenUsage {
                        uncached_input: 200_000_000,
                        text_output: 50,
                        ..Default::default()
                    },
                    None,
                )
                .expect("settle");
            id
        })
        .await
        .expect("join");
        cost = p
            .ledger
            .spend_of(std::slice::from_ref(&call), &prices())
            .expect("spend")
            .total;
        let body = serde_json::json!({
            "key": {"kind": "reground", "subject": "gone", "generation": 0},
            "answer": {"Reground": {
                "verdict": {"Ok": [true, "on track", call, []]},
                "calls": [call],
                "note_ids": [],
                "trigger": "cadence"
            }}
        })
        .to_string();
        row_id = p
            .graph
            .lock()
            .expect("graph")
            .append_intake(&kgraf_graph::NewIntakeRow {
                run: "r1",
                kind: "planner_answer",
                target: "reground:gone",
                channel: "planner",
                message_id: "",
                received_ms: now_ms(),
                body: &body,
            })
            .expect("append");
    }
    let p = Parts::open_with(
        dir.path(),
        planner,
        |_| SERVES.into(),
        Duration::from_millis(20),
        true,
    );
    let held = p.hold_workers("make a");
    let o = Orchestrator::new(concurrent(), p.services(WINDOW)).expect("orchestrator");
    let handle = o.handle();
    let run = tokio::spawn(o.resume(RunId::new("r1")));
    handle
        .published(|s| s.status.as_ref().is_some_and(|s| !s.in_flight.is_empty()))
        .await;
    held.add_permits(100);
    let report = tokio::time::timeout(HANG_GUARD, run)
        .await
        .expect("the run ends")
        .expect("join")
        .expect("resume");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let record = record_of(&p);
    assert!(
        record.intake_folded.is_some_and(|f| f >= row_id),
        "the watermark passed the orphan row {row_id}: {:?} above {:?}",
        record.intake_folded,
        record.intake_above
    );
    let spent = p.admission.budget().spent_run("r1");
    assert!(
        spent >= cost && spent.micros() < 2 * cost.micros(),
        "charged once: spent {spent}, the answer's call {cost}"
    );
}

/// The loop is dropped, not stopped, between a note's append and its fold
/// (every save of it waits, as in a process killed there): the resume folds
/// the note exactly once.
#[test]
fn a_loop_dropped_between_append_and_fold_folds_the_row_once_on_resume() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let enter = rt.enter();
    let p = {
        let plan = plan.clone();
        Parts::open_with(
            dir.path(),
            move |_| plan.clone(),
            |_| SERVES.into(),
            Duration::from_millis(20),
            true,
        )
    };
    let _held = p.hold_workers("make a");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = Orchestrator::new(concurrent(), p.services(WINDOW)).expect("orchestrator");
    o.attach_port(port);
    let handle = o.handle();
    drop(enter);
    rt.spawn(o.start(RunId::new("r1"), "make a".into()));
    rt.block_on(handle.published(|s| s.status.as_ref().is_some_and(|s| !s.in_flight.is_empty())));
    // Every save of the first process waits from here, for good.
    let guard = p.graph.lock().expect("graph");
    let n = client
        .send(InboundKind::Note, "keep the old flag", 1)
        .expect("send");
    let started = Instant::now();
    while !client.drain_replies().iter().any(|r| r.in_reply_to == n) {
        assert!(started.elapsed() < HANG_GUARD, "no reply to {n}");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(300));
    let copy = tempfile::tempdir().expect("copy");
    snapshot(dir.path(), copy.path());
    // Dropped where it stands: no stop, no last save.
    rt.shutdown_background();
    std::mem::forget(guard);
    let dir = copy;
    let before = record_on_disk(dir.path()).expect("record");
    assert!(
        before.notes.iter().all(|note| note.id != n),
        "the note was not folded before the drop"
    );
    let rows = kgraf_graph::IntakeWriter::open(&dir.path().join("graph.db"))
        .expect("reader")
        .after("r1", 0)
        .expect("rows");
    assert!(
        rows.iter().any(|r| r.message_id == n),
        "the row was appended before the drop"
    );

    let p2 = {
        let plan = plan.clone();
        Parts::open_with(
            dir.path(),
            move |_| plan.clone(),
            |_| SERVES.into(),
            Duration::from_millis(20),
            true,
        )
    };
    release_killed_leases(&p2);
    let rt2 = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let o = {
        let _enter = rt2.enter();
        Orchestrator::new(concurrent(), p2.services(WINDOW)).expect("orchestrator")
    };
    let report = rt2
        .block_on(async { tokio::time::timeout(HANG_GUARD, o.resume(RunId::new("r1"))).await })
        .expect("the resume ends")
        .expect("resume");
    rt2.shutdown_background();
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let record = record_on_disk(dir.path()).expect("record");
    assert_eq!(
        record.notes.iter().filter(|note| note.id == n).count(),
        1,
        "{:?}",
        record.notes
    );
    let row = rows.iter().find(|r| r.message_id == n).expect("row");
    assert!(record.intake_folded.is_some_and(|f| f >= row.id));
    drop(p);
}
