//! Live amendment of a running run and direct talk to a work node (decision
//! 0100, sections 4 and 7a), through the real loop with fake providers.
//!
//! Order is asserted, never wall time: "before the delta answer" is checked
//! with the delta call held by a semaphore the test releases, and "waits for
//! `Finished`" by the order of the trace's records.

mod support;

use kgraf_core::{AgentId, RunId};
use kgraf_orchestrator::delta::ChangeState;
use kgraf_orchestrator::latency::LatencyKind;
use kgraf_orchestrator::run_intake::CHANGE_NOTED;
use kgraf_orchestrator::{
    Closure, InboundKind, Orchestrator, OrchestratorConfig, PortClient, RunStateRecord, RunStatus,
    RunStore, TraceEvent, TraceLog, channel_port,
};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::*;

const WINDOW: u64 = 200_000;
const CHANGE_MARK: &str = "<change>";
const HANG_GUARD: Duration = Duration::from_secs(20);

fn live() -> OrchestratorConfig {
    let mut c = config();
    c.live_changes = true;
    c
}

async fn bounded<T>(f: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), f)
        .await
        .expect("finished within 60 s")
}

/// The planner: a delta prompt gets `delta`, any other prompt `plan`.
fn planner(plan: String, delta: String) -> impl Fn(&str) -> String + Send + Sync + 'static {
    move |prompt: &str| {
        if prompt.contains(CHANGE_MARK) {
            delta.clone()
        } else {
            plan.clone()
        }
    }
}

fn record_of(p: &Parts) -> RunStateRecord {
    RunStore::new(p.graph.clone())
        .load(&RunId::new("r1"))
        .expect("load")
        .expect("record")
}

async fn trace_of(p: &Parts) -> Vec<TraceEvent> {
    let path = p.dir.join("runs").join("r1").join("trace.jsonl");
    let started = Instant::now();
    loop {
        match TraceLog::open(&path).await {
            Ok(log) => return log.load().await.expect("load"),
            Err(_) if started.elapsed() < HANG_GUARD => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(e) => panic!("trace: {e:?}"),
        }
    }
}

fn replan_calls(p: &Parts) -> usize {
    p.ledger
        .calls()
        .expect("calls")
        .into_iter()
        .filter(|c| c.agent_id.starts_with("orchestrator:"))
        .filter(|c| c.trace.kind.as_deref() == Some("replan_delta"))
        .count()
}

fn worker_of(p: &Parts, contract: &str) -> AgentId {
    record_of(p)
        .contract(contract)
        .and_then(|c| c.workers.first().cloned())
        .unwrap_or_else(|| panic!("{contract} has no worker yet"))
}

fn undelivered(p: &Parts, worker: &AgentId) -> Vec<kgraf_core::session::InboxItem> {
    p.graph
        .lock()
        .expect("graph")
        .inbox_undelivered(worker)
        .expect("inbox")
}

async fn reply_to(client: &PortClient, id: &str) -> String {
    let started = Instant::now();
    loop {
        if let Some(r) = client
            .drain_replies()
            .into_iter()
            .find(|r| r.in_reply_to == id)
        {
            return r.text;
        }
        assert!(started.elapsed() < HANG_GUARD, "no reply to {id}");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

fn amend_json(id: &str, instruction: &str, path: &str) -> serde_json::Value {
    amend_json_after(id, instruction, path, &[])
}

fn amend_json_after(id: &str, instruction: &str, path: &str, deps: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "spec": {
            "id": id,
            "instruction": instruction,
            "acceptance": format!("{path} exists"),
            "writes": [{"path": path}],
            "depends_on": deps,
            "tools": ["write_file"],
        },
        "why": "the user asked",
    })
}

fn orchestrator_with(p: &Parts, cfg: OrchestratorConfig) -> Orchestrator {
    Orchestrator::new(cfg, p.services(WINDOW)).expect("orchestrator")
}

fn modes(manual: bool) -> Arc<kgraf_tools::PermissionControl> {
    let control = Arc::new(kgraf_tools::PermissionControl::manual());
    if !manual {
        control
            .set_mode(
                kgraf_tools::PermissionMode::OrchestratorDecides,
                kgraf_tools::ModeSource::UserInterface,
            )
            .expect("mode");
    }
    control
}

fn trace_steps(events: &[TraceEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            TraceEvent::Change { step, .. } => Some(step.clone()),
            _ => None,
        })
        .collect()
}

/// With live changes off, a line typed as a change is a note, as it always
/// was: no change is logged and no delta call is made.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_live_changes_off_a_change_line_is_a_note() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(plan, "{}".into()),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, config());
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    let id = client
        .send(InboundKind::Change, "use postgres", 1)
        .expect("send");
    let ack = reply_to(&client, &id).await;
    assert!(!ack.contains("change to the plan"), "{ack}");
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed);
    let r = record_of(&p);
    assert!(r.changes.is_empty(), "no change was logged");
    assert!(r.notes.iter().any(|n| n.id == id), "the line is a note");
    assert_eq!(replan_calls(&p), 0);
}

fn record_of_opt(p: &Parts) -> Option<RunStateRecord> {
    RunStore::new(p.graph.clone())
        .load(&RunId::new("r1"))
        .ok()
        .flatten()
}

/// B6a: a change that names the file a running worker writes reaches that
/// worker before the delta answer; the delta call is still held.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_naming_a_running_workers_file_reaches_it_before_the_delta_answer() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(
            plan,
            serde_json::json!({"kind": "no_change", "answer": "fine"}).to_string(),
        ),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let worker_hold = p.hold_workers("make a");
    let delta_hold = p.planner.hold(CHANGE_MARK);
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live());
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    let worker = worker_of(&p, "a");
    let id = client
        .send(InboundKind::Change, "log every error in src/a.rs", 1)
        .expect("send");
    assert_eq!(reply_to(&client, &id).await, CHANGE_NOTED);
    until("the delta call is held", || replan_started(&p)).await;
    let rows = undelivered(&p, &worker);
    assert!(
        rows.iter()
            .any(|r| r.id.starts_with("live-") && r.text.contains("log every error")),
        "the worker was told before the delta answered: {rows:?}"
    );
    assert_eq!(
        rows[0].mode,
        kgraf_core::session::InjectMode::AtBoundary,
        "at its next boundary"
    );
    delta_hold.add_permits(16);
    worker_hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed);
}

fn interrupt_row(p: &Parts, worker: &AgentId) -> Option<kgraf_core::session::InboxItem> {
    let store = p.graph.lock().expect("store");
    let rows = store.intake_after("r1", 0).expect("rows");
    rows.iter().find_map(|r| {
        store
            .inbox_item(&format!("live-{}-{worker}", r.id))
            .ok()
            .flatten()
    })
}

/// A delta call is in the planner's hands once the fake has counted a second
/// prompt (the first is the plan).
fn replan_started(p: &Parts) -> bool {
    p.planner.calls() >= 2
}

/// `/now` makes the redirect an interrupt; a line without it waits for the
/// worker's boundary.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn now_makes_the_worker_note_an_interrupt() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(
            plan,
            serde_json::json!({"kind": "no_change", "answer": "ok"}).to_string(),
        ),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let worker_hold = p.hold_workers("make a");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live());
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    let worker = worker_of(&p, "a");
    client
        .send(InboundKind::Change, "/now stop touching src/a.rs", 1)
        .expect("send");
    // The worker is interrupted at once, so the row may already be delivered:
    // it is read by its id, not from the undelivered list.
    until("the interrupt row is written", || {
        interrupt_row(&p, &worker).is_some()
    })
    .await;
    let row = interrupt_row(&p, &worker).expect("row");
    assert_eq!(row.mode, kgraf_core::session::InjectMode::Interrupt);
    assert!(row.text.contains("stop touching src/a.rs"));
    worker_hold.add_permits(16);
    let _ = bounded(run).await.expect("join").expect("run");
}

/// B5 and B6: a queued contract the change rewrites is amended in the
/// record, and a running one gets a redirect row at its boundary; both in
/// one applied change, before the worker finishes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_rewrites_the_queued_contract_and_redirects_the_running_one() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a LATEA TOOLROUND", "src/a.rs", &[]),
        c("b", "make b", "src/b.rs", &["a"]),
    ]);
    let delta = serde_json::json!({
        "kind": "delta",
        "change": [
            amend_json(
                "a",
                "make a LATEA TOOLROUND WRITE src/a.rs and log it",
                "src/a.rs",
            ),
            amend_json_after("b", "make b WRITE src/b.rs and log it", "src/b.rs", &["a"]),
        ],
    })
    .to_string();
    let p = Parts::open(
        dir.path(),
        planner(plan, delta),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let worker_hold = p.hold_workers_late("LATEA");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live()).with_permissions(modes(false));
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a then b".into()));
    until("a parks in round 1", || p.late_parked()).await;
    let worker = worker_of(&p, "a");
    client
        .send(InboundKind::Change, "log what each contract does", 1)
        .expect("send");
    until("the change is applied", || {
        record_of_opt(&p).is_some_and(|r| {
            r.changes
                .first()
                .is_some_and(|c| c.state == ChangeState::Applied && c.outside_done)
        })
    })
    .await;
    let r = record_of(&p);
    assert!(
        r.contract("b")
            .expect("b")
            .instruction
            .contains("and log it"),
        "the queued contract was rewritten"
    );
    assert_eq!(
        r.changes[0].applied.as_ref().expect("applied").redirected,
        vec!["a".to_owned()]
    );
    let row = {
        let g = p.graph.lock().expect("graph");
        g.inbox_item(&format!("change-1-{worker}")).expect("read")
    }
    .expect("a redirect row for the running worker");
    assert_eq!(row.kind, kgraf_core::session::InboxKind::Redirect);
    assert!(row.text.contains("and log it"));
    worker_hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    // The running worker took the redirect at a round boundary: delivered,
    // not left in its inbox.
    let row = {
        let g = p.graph.lock().expect("graph");
        g.inbox_item(&format!("change-1-{worker}")).expect("read")
    }
    .expect("the redirect row");
    assert!(
        row.delivered.is_some(),
        "the running worker never saw the redirect: {row:?}"
    );
    // B5 for the queued contract the change rewrote, B6 for the running one
    // it redirected; each all kGraf time, after the change was answered.
    let events = trace_of(&p).await;
    let latency = |kind: LatencyKind| -> Vec<Option<String>> {
        events
            .iter()
            .filter_map(|e| match e {
                TraceEvent::Latency(l) if l.kind == kind => {
                    assert_eq!(l.model_us, 0, "{l:?}");
                    assert_eq!(l.kgraf_us + l.tools_us, l.wall_us, "{l:?}");
                    Some(l.contract.clone())
                }
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        latency(LatencyKind::QueuedRewrite),
        vec![Some("b".to_owned())],
        "one B5, for the queued contract"
    );
    assert_eq!(
        latency(LatencyKind::RunningRedirect),
        vec![Some("a".to_owned())],
        "one B6, for the running contract"
    );
}

/// A supersession of a running contract cuts its worker; the contract is
/// closed and its worktree discarded only after the worker has finished, and
/// nothing the worker made is verified or merged. The trace shows the order.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_supersession_of_running_work_closes_it_only_after_its_worker_finished() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let delta = serde_json::json!({
        "kind": "delta",
        "change": [amend_json("a", "make a WRITE src/d.rs", "src/d.rs")],
    })
    .to_string();
    let p = Parts::open(
        dir.path(),
        planner(plan, delta),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let _worker_hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live()).with_permissions(modes(false));
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(InboundKind::Change, "write d instead of a", 1)
        .expect("send");
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let r = record_of(&p);
    let old = r
        .coordination
        .closed
        .iter()
        .find(|c| c.contract == "a")
        .expect("a closed");
    assert_eq!(old.closure, Closure::Replaced);
    assert!(
        !r.is_verified("a"),
        "what the cut worker made is not verified"
    );
    assert!(r.is_verified("d1.a"), "the new revision ran: {report:?}");
    let steps = trace_steps(&trace_of(&p).await);
    let pos = |s: &str| steps.iter().position(|x| x == s);
    let (cut, finished, applied) = (
        pos("cut").expect("cut"),
        pos("cut_finished").expect("cut_finished"),
        pos("applied").expect("applied"),
    );
    assert!(
        cut < finished && finished < applied,
        "cut, then the worker's end, then the change applies: {steps:?}"
    );
}

/// Removing a running contract cuts it the same way and leaves no unsettled
/// ledger row.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn removing_a_running_contract_cancels_its_call_and_closes_it_removed() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("c", "make c", "src/c.rs", &[]),
    ]);
    let delta = serde_json::json!({
        "kind": "delta",
        "remove": [{"id": "a", "why": "not wanted"}],
    })
    .to_string();
    let p = Parts::open(
        dir.path(),
        planner(plan, delta),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let _hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live()).with_permissions(modes(false));
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a and c".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client.send(InboundKind::Change, "drop a", 1).expect("send");
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let r = record_of(&p);
    let old = r
        .coordination
        .closed
        .iter()
        .find(|c| c.contract == "a")
        .expect("a closed");
    assert_eq!(old.closure, Closure::Removed);
    assert!(r.is_verified("c"));
    // The cut worker's held call settles cancelled, with what it used: it
    // is never left unreconciled, which would list kGraf's own cut as
    // unknown spend.
    let cut_worker = old.workers.first().expect("a had a worker").to_string();
    let rows: Vec<_> = p
        .ledger
        .calls()
        .expect("calls")
        .into_iter()
        .filter(|c| c.agent_id == cut_worker)
        .collect();
    assert!(!rows.is_empty(), "the cut worker made a call");
    for row in &rows {
        assert_ne!(
            row.settlement,
            kgraf_provider::Settlement::Unreconciled,
            "{row:?}"
        );
    }
    assert!(
        rows.iter()
            .any(|c| c.settlement == kgraf_provider::Settlement::Cancelled),
        "the call cut mid-flight settles cancelled: {rows:?}"
    );
    assert!(
        p.ledger
            .calls()
            .expect("calls")
            .iter()
            .all(|c| c.settlement != kgraf_provider::Settlement::Unreconciled),
        "no row of the run is unreconciled"
    );
}

/// A box-typed change to verified work becomes a follow-up that depends on
/// it: the verified contract stays verified and merged, never reopened.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_live_change_to_verified_work_becomes_a_follow_up() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("b", "make b", "src/b.rs", &["a"]),
    ]);
    let delta = serde_json::json!({
        "kind": "delta",
        "change": [amend_json("a", "make a WRITE src/a.rs with a helper", "src/a.rs")],
    })
    .to_string();
    let p = Parts::open(
        dir.path(),
        planner(plan, delta),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make b");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live()).with_permissions(modes(false));
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a then b".into()));
    until("a is verified and b runs", || {
        record_of_opt(&p).is_some_and(|r| {
            r.is_verified("a") && r.contract("b").is_some_and(|c| !c.workers.is_empty())
        })
    })
    .await;
    client
        .send(InboundKind::Change, "give a a helper", 1)
        .expect("send");
    until("the change is applied", || {
        record_of_opt(&p).is_some_and(|r| {
            r.changes
                .first()
                .is_some_and(|c| c.state == ChangeState::Applied)
        })
    })
    .await;
    let r = record_of(&p);
    let applied = r.changes[0].applied.clone().expect("applied");
    assert_eq!(applied.followups.len(), 1, "{applied:?}");
    let (of, follow) = &applied.followups[0];
    assert_eq!(of, "a");
    assert!(applied.amended.is_empty(), "verified work is not amended");
    assert!(r.is_verified("a"), "a stays verified");
    assert!(r.contract("a").is_none(), "a is not reopened");
    let f = r.contract(follow).expect("the follow-up is open");
    assert!(f.instruction.contains("with a helper"), "{}", f.instruction);
    assert!(
        r.plan_specs
            .get(follow)
            .is_some_and(|s| s.depends_on.contains(&"a".to_owned())),
        "the follow-up depends on the verified work"
    );
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let r = record_of(&p);
    assert!(r.is_verified(follow), "the follow-up ran: {report:?}");
}

/// An ask never holds the loop: in Manual a cutting change waits on its card
/// while another contract is verified and merged.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_card_that_asks_does_not_hold_the_loop() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("c", "make c", "src/c.rs", &["a"]),
        c("e", "make e", "src/e.rs", &[]),
    ]);
    let delta = serde_json::json!({
        "kind": "delta",
        "change": [amend_json("a", "make a WRITE src/d.rs", "src/d.rs")],
    })
    .to_string();
    let p = Parts::open(
        dir.path(),
        planner(plan, delta),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    // Only a's worker is held; e runs and is verified meanwhile.
    let hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live())
        .with_question_attendance(kgraf_orchestrator::QuestionAttendance::Box);
    let desk = o.review_desk();
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a, c and e".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(InboundKind::Change, "write d instead of a", 1)
        .expect("send");
    until("the card", || desk.pending_change().is_some()).await;
    until("e is verified while the card waits", || {
        record_of_opt(&p).is_some_and(|r| r.is_verified("e"))
    })
    .await;
    assert!(
        desk.pending_change().is_some(),
        "the card still waits; the loop did not"
    );
    let card = desk.pending_change().expect("card");
    assert_eq!(card.class, "cutting");
    desk.answer_change(card.number, true).expect("answer");
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert!(record_of(&p).is_verified("d1.a"));
}

/// The loop stays attached after `Completed`: the next change runs, and
/// `close` ends the session with the run complete.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_attached_loop_takes_a_change_after_completed_and_ends_at_close() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let delta = serde_json::json!({
        "kind": "delta",
        "add": [{
            "id": "b",
            "instruction": "make b WRITE src/b.rs",
            "acceptance": "src/b.rs exists",
            "writes": [{"path": "src/b.rs"}],
            "depends_on": ["a"],
            "tools": ["write_file"],
        }],
    })
    .to_string();
    let p = Parts::open(
        dir.path(),
        planner(plan, delta),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let mut cfg = live();
    cfg.stay_attached = true;
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, cfg).with_permissions(modes(false));
    o.attach_port(port);
    let handle = o.handle();
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    bounded(handle.published(|s| {
        s.live
            && s.status
                .as_ref()
                .is_some_and(|st| st.status == RunStatus::Completed)
    }))
    .await;
    assert!(!run.is_finished(), "the loop waits for the next change");
    let id = client
        .send(InboundKind::Change, "also make b", 1)
        .expect("send");
    assert_eq!(
        reply_to(&client, &id).await,
        CHANGE_NOTED,
        "a completed, attached run takes the line in"
    );
    let started = Instant::now();
    while !record_of_opt(&p).is_some_and(|r| r.is_verified("d1.b")) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "d1.b is not verified: {:?}",
            record_of_opt(&p).map(|r| (
                r.status.clone(),
                r.changes
                    .iter()
                    .map(|c| (c.number, c.state.clone()))
                    .collect::<Vec<_>>(),
                r.open_contracts
                    .iter()
                    .map(|c| (c.contract.clone(), c.status.clone()))
                    .collect::<Vec<_>>(),
            ))
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!run.is_finished());
    handle.close().await;
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
}

/// A close while a worker still runs cuts nothing: the worker finishes and is
/// verified, and the session ends with the run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_close_during_work_cuts_no_worker_and_ends_when_the_run_does() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(plan, "{}".into()),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a");
    let mut cfg = live();
    cfg.stay_attached = true;
    let o = orchestrator_with(&p, cfg).with_permissions(modes(false));
    let handle = o.handle();
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    handle.close().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!run.is_finished(), "the run is not stopped by a close");
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert!(record_of(&p).is_verified("a"));
}

/// With live changes off a close is not a command: the run is untouched.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_live_changes_off_a_close_does_nothing() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(plan, "{}".into()),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a");
    let o = orchestrator_with(&p, config());
    let handle = o.handle();
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    handle.close().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert!(record_of(&p).is_verified("a"));
}

/// A change typed with `/now` that amends a running contract interrupts its
/// worker; the same change without it waits for the boundary.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_now_change_that_amends_running_work_interrupts_its_worker() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a LATEA TOOLROUND", "src/a.rs", &[])]);
    let delta = serde_json::json!({
        "kind": "delta",
        "change": [amend_json(
            "a",
            "make a LATEA TOOLROUND WRITE src/a.rs and log it",
            "src/a.rs",
        )],
    })
    .to_string();
    let p = Parts::open(
        dir.path(),
        planner(plan, delta),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let worker_hold = p.hold_workers_late("LATEA");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live()).with_permissions(modes(false));
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("a parks in round 1", || p.late_parked()).await;
    let worker = worker_of(&p, "a");
    client
        .send(InboundKind::Change, "/now log what a does", 1)
        .expect("send");
    until("the change is applied", || {
        record_of_opt(&p).is_some_and(|r| {
            r.changes
                .first()
                .is_some_and(|c| c.state == ChangeState::Applied && c.outside_done)
        })
    })
    .await;
    let row = {
        let g = p.graph.lock().expect("graph");
        g.inbox_item(&format!("change-1-{worker}")).expect("read")
    }
    .expect("a redirect row");
    assert_eq!(row.mode, kgraf_core::session::InjectMode::Interrupt);
    worker_hold.add_permits(16);
    let _ = bounded(run).await.expect("join").expect("run");
}

/// A change that cuts running `a` and rewrites queued `b` (which waits on
/// `e`): `b` never runs on its old text, whatever order `e`'s end, the user's
/// yes and `a`'s cut come in.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queued_contract_a_change_rewrites_never_runs_its_old_text() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("e", "make e", "src/e.rs", &[]),
        c("b", "make b OLDTEXT", "src/b.rs", &["e"]),
    ]);
    let delta = serde_json::json!({
        "kind": "delta",
        "change": [
            amend_json("a", "make a WRITE src/d.rs", "src/d.rs"),
            amend_json_after("b", "make b NEWTEXT WRITE src/b.rs", "src/b.rs", &["e"]),
        ],
    })
    .to_string();
    let p = Parts::open(
        dir.path(),
        planner(plan, delta),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live())
        .with_question_attendance(kgraf_orchestrator::QuestionAttendance::Box);
    let desk = o.review_desk();
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a, e and b".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(
            InboundKind::Change,
            "write d instead of a, and say NEWTEXT in b",
            1,
        )
        .expect("send");
    until("the card", || desk.pending_change().is_some()).await;
    let card = desk.pending_change().expect("card");
    desk.answer_change(card.number, true).expect("answer");
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let r = record_of(&p);
    assert!(r.is_verified("d1.a"), "{:?}", r.verified_contracts);
    assert!(
        p.stats
            .requests
            .lock()
            .expect("lock")
            .iter()
            .all(|(_, instruction, _)| !instruction.contains("OLDTEXT")),
        "a worker ran b's old text"
    );
}

/// A rate-limited delta call is asked again after the vendor's wait, not
/// slept on by the loop: another contract is verified and merged meanwhile.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_loop_serves_finishes_while_a_limited_delta_waits_to_be_asked_again() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("e", "make e", "src/e.rs", &[]),
    ]);
    let seen = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counter = seen.clone();
    let p = Parts::open(
        dir.path(),
        move |prompt: &str| {
            if prompt.contains(CHANGE_MARK) {
                if counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                    "HTTP_STATUS:429:4000".to_owned()
                } else {
                    serde_json::json!({"kind": "no_change", "answer": "ok"}).to_string()
                }
            } else {
                plan.clone()
            }
        },
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live()).with_permissions(modes(false));
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a and e".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(InboundKind::Change, "rename the log", 1)
        .expect("send");
    until("the first delta call was refused", || {
        seen.load(std::sync::atomic::Ordering::SeqCst) >= 1
    })
    .await;
    let started = Instant::now();
    until(
        "e is verified while the change waits to be asked again",
        || record_of_opt(&p).is_some_and(|r| r.is_verified("e")),
    )
    .await;
    let r = record_of(&p);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "the loop slept on the retry"
    );
    assert_eq!(
        seen.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the second attempt waits for the vendor's retry-after"
    );
    assert!(!matches!(r.changes[0].state, ChangeState::Applied));
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 2);
}

/// `/close` lets a pending delta call go: the loop of a completed, attached
/// run ends at once instead of waiting for the planner.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_close_cuts_the_delta_call_a_change_waits_on() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(
            plan,
            serde_json::json!({"kind": "no_change", "answer": "ok"}).to_string(),
        ),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    // The delta call is held for good: only a cut ends it.
    let _never = p.planner.hold(CHANGE_MARK);
    let mut cfg = live();
    cfg.stay_attached = true;
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, cfg).with_permissions(modes(false));
    o.attach_port(port);
    let handle = o.handle();
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    bounded(handle.published(|s| {
        s.live
            && s.status
                .as_ref()
                .is_some_and(|st| st.status == RunStatus::Completed)
    }))
    .await;
    client
        .send(InboundKind::Change, "also make b", 1)
        .expect("send");
    until("the delta call is in the planner's hands", || {
        replan_started(&p)
    })
    .await;
    handle.close().await;
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
}

fn count_planner_cuts(events: &[TraceEvent]) -> usize {
    events
        .iter()
        .filter(|e| {
            matches!(e, TraceEvent::PlannerTask { kind, outcome, .. }
                if kind == "replan_delta" && outcome == "cancelled")
        })
        .count()
}

/// After `/close` the session's close token stays cancelled. A change that
/// arrives then is left as it is (a resume asks again); it is not sent to
/// the planner, cut at once, and asked again at every loop step.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_after_a_close_is_not_asked_again_at_every_step() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(
            plan,
            serde_json::json!({"kind": "no_change", "answer": "ok"}).to_string(),
        ),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a");
    let mut cfg = live();
    cfg.stay_attached = true;
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, cfg).with_permissions(modes(false));
    o.attach_port(port);
    let handle = o.handle();
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    handle.close().await;
    let id = client
        .send(InboundKind::Change, "also make b", 1)
        .expect("send");
    reply_to(&client, &id).await;
    // The loop steps several times while the worker is held.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(
        count_planner_cuts(&trace_of(&p).await),
        0,
        "no delta call was made and cut after the close"
    );
    assert_eq!(replan_calls(&p), 0);
}

/// Changes are planned and applied one at a time, in the order typed: while
/// change 1 waits for its card, change 2 is not asked, and the desk shows
/// card 1 until it is answered, then card 2.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_change_waits_for_the_first_ones_card() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("e", "make e", "src/e.rs", &[]),
        c("b", "make b OLDTEXT", "src/b.rs", &["e"]),
    ]);
    let first = serde_json::json!({
        "kind": "delta",
        "change": [amend_json("a", "make a WRITE src/d.rs", "src/d.rs")],
    })
    .to_string();
    let second = serde_json::json!({
        "kind": "delta",
        "change": [amend_json_after("b", "make b NEWTEXT WRITE src/b.rs", "src/b.rs", &["e"])],
    })
    .to_string();
    let seen = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counter = seen.clone();
    let p = Parts::open(
        dir.path(),
        move |prompt: &str| {
            if prompt.contains(CHANGE_MARK) {
                if counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                    first.clone()
                } else {
                    second.clone()
                }
            } else {
                plan.clone()
            }
        },
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live())
        .with_question_attendance(kgraf_orchestrator::QuestionAttendance::Box);
    let desk = o.review_desk();
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a, e and b".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(InboundKind::Change, "write d instead of a", 1)
        .expect("send");
    until("card 1", || desk.pending_change().is_some()).await;
    client
        .send(InboundKind::Change, "and say NEWTEXT in b", 2)
        .expect("send");
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        seen.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "change 2 was planned while change 1 waits for its card"
    );
    let card = desk.pending_change().expect("card");
    assert_eq!(card.number, 1, "card 1 is still the one shown");
    desk.answer_change(1, true).expect("answer");
    hold.add_permits(16);
    until("card 2", || {
        desk.pending_change().is_some_and(|c| c.number == 2)
    })
    .await;
    desk.answer_change(2, true).expect("answer");
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let r = record_of(&p);
    assert!(
        r.changes.iter().all(|c| c.state == ChangeState::Applied),
        "{:?}",
        r.changes
            .iter()
            .map(|c| (c.number, c.state.clone()))
            .collect::<Vec<_>>()
    );
}

/// A change that waits out a rate limit holds the ones typed after it: the
/// second is not asked before the first has been asked again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_limited_change_is_not_overtaken_by_the_next_one() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("e", "make e", "src/e.rs", &[]),
    ]);
    let prompts = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let log = prompts.clone();
    let p = Parts::open(
        dir.path(),
        move |prompt: &str| {
            if prompt.contains(CHANGE_MARK) {
                let mut seen = log.lock().expect("lock");
                seen.push(prompt.to_owned());
                if seen.len() == 1 {
                    "HTTP_STATUS:429:1500".to_owned()
                } else {
                    serde_json::json!({"kind": "no_change", "answer": "ok"}).to_string()
                }
            } else {
                plan.clone()
            }
        },
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live()).with_permissions(modes(false));
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a and e".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(InboundKind::Change, "FIRSTLINE rename the log", 1)
        .expect("send");
    until("the first call was refused", || {
        !prompts.lock().expect("lock").is_empty()
    })
    .await;
    client
        .send(InboundKind::Change, "SECONDLINE rename the cache", 2)
        .expect("send");
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        prompts.lock().expect("lock").len(),
        1,
        "the second change was asked before the first was asked again"
    );
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let seen = prompts.lock().expect("lock").clone();
    assert!(
        seen.len() >= 3 && !seen[1].contains("SECONDLINE") && seen[2].contains("SECONDLINE"),
        "order of the delta calls: {} prompts",
        seen.len()
    );
}

/// The planner: a delta prompt is answered by `deltas` in turn (the last one
/// repeats), and each delta call's start is kept.
fn planner_in_turn(
    plan: String,
    deltas: Vec<String>,
    starts: Arc<std::sync::Mutex<Vec<Instant>>>,
) -> impl Fn(&str) -> String + Send + Sync + 'static {
    move |prompt: &str| {
        if !prompt.contains(CHANGE_MARK) {
            return plan.clone();
        }
        let mut s = starts.lock().expect("starts");
        s.push(Instant::now());
        let n = s.len() - 1;
        deltas[n.min(deltas.len() - 1)].clone()
    }
}

/// A box-typed change whose delta call is rate limited once is asked once
/// more, no sooner than the vendor's retry-after, in the live loop, and
/// applied; the run goes on and completes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_limited_live_change_is_asked_once_more_after_the_retry_after_and_applied() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let starts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let p = Parts::open(
        dir.path(),
        planner_in_turn(
            plan,
            vec![
                "HTTP_STATUS:429:400".to_owned(),
                serde_json::json!({"kind": "no_change", "answer": "ok"}).to_string(),
            ],
            starts.clone(),
        ),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live()).with_permissions(modes(false));
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(InboundKind::Change, "rename the log", 1)
        .expect("send");
    until("the change is applied", || {
        record_of_opt(&p).is_some_and(|r| {
            r.changes
                .first()
                .is_some_and(|c| c.state == ChangeState::Applied)
        })
    })
    .await;
    let s = starts.lock().expect("starts").clone();
    assert_eq!(s.len(), 2, "one call and exactly one further attempt");
    assert!(
        s[1].duration_since(s[0]) >= Duration::from_millis(400),
        "the further attempt honors the retry-after: {:?}",
        s[1].duration_since(s[0])
    );
    assert_eq!(
        record_of(&p).changes[0].calls.len(),
        2,
        "both are the change's"
    );
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
}

/// A retry-after past the ceiling of the one further attempt gets no early,
/// doomed attempt: the change is pending at once, kept, and said; the run
/// goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_retry_after_past_the_ceiling_leaves_the_change_pending_with_no_second_call() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let starts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let p = Parts::open(
        dir.path(),
        planner_in_turn(
            plan,
            vec!["HTTP_STATUS:429:60000".to_owned()],
            starts.clone(),
        ),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let o = orchestrator_with(&p, live()).with_permissions(modes(false));
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("a is running", || {
        record_of_opt(&p).is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(InboundKind::Change, "rename the log", 1)
        .expect("send");
    until("the change is pending", || {
        record_of_opt(&p).is_some_and(|r| {
            r.changes
                .first()
                .is_some_and(|c| matches!(c.state, ChangeState::Pending { .. }))
        })
    })
    .await;
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(starts.lock().expect("starts").len(), 1, "no second call");
    assert!(
        report.notices.iter().any(|n| n.contains("pending")
            && n.contains("wait 60.0 s")
            && n.contains("until you send it again")),
        "said, with the vendor's wait and what to do: {:?}",
        report.notices
    );
}
