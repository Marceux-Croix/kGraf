//! Direct talk to a work node (decision 0100, section 7a), through the real
//! loop with fake providers: a message to one node skips the planner, the
//! rules judge it small or big, a conflict is refused and undone, and the
//! orchestrator keeps oversight through the change log and the trace.

mod support;

use kgraf_core::session::{InboxItem, InjectMode};
use kgraf_core::{AgentId, RunId};
use kgraf_orchestrator::delta::{ChangeSource, ChangeState};
use kgraf_orchestrator::latency::LatencyKind;
use kgraf_orchestrator::run_intake::NODE_NOTED;
use kgraf_orchestrator::{
    InboundKind, Orchestrator, OrchestratorConfig, PortClient, RunStateRecord, RunStatus, RunStore,
    TraceEvent, TraceLog, channel_port,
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

fn planner(plan: String) -> impl Fn(&str) -> String + Send + Sync + 'static {
    move |prompt: &str| {
        if prompt.contains(CHANGE_MARK) {
            serde_json::json!({"kind": "no_change", "answer": "nothing to change"}).to_string()
        } else {
            plan.clone()
        }
    }
}

fn record_of(p: &Parts) -> Option<RunStateRecord> {
    RunStore::new(p.graph.clone())
        .load(&RunId::new("r1"))
        .ok()
        .flatten()
}

fn running(p: &Parts, contract: &str) -> bool {
    record_of(p).is_some_and(|r| r.contract(contract).is_some_and(|c| !c.workers.is_empty()))
}

fn worker_of(p: &Parts, contract: &str) -> AgentId {
    record_of(p)
        .and_then(|r| {
            r.contract(contract)
                .and_then(|c| c.workers.first().cloned())
        })
        .unwrap_or_else(|| panic!("{contract} has no worker"))
}

fn inbox(p: &Parts, worker: &AgentId) -> Vec<InboxItem> {
    p.graph
        .lock()
        .expect("graph")
        .inbox_undelivered(worker)
        .expect("inbox")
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

fn direct_changes(r: &RunStateRecord) -> Vec<&kgraf_orchestrator::delta::RecordedChange> {
    r.changes
        .iter()
        .filter(|c| c.source == ChangeSource::Direct)
        .collect()
}

fn modes() -> Arc<kgraf_tools::PermissionControl> {
    let control = Arc::new(kgraf_tools::PermissionControl::manual());
    control
        .set_mode(
            kgraf_tools::PermissionMode::OrchestratorDecides,
            kgraf_tools::ModeSource::UserInterface,
        )
        .expect("mode");
    control
}

/// A run with `plan` and a port for the box and one for each node in `nodes`.
struct Rig {
    run: tokio::task::JoinHandle<
        Result<kgraf_orchestrator::RunReport, kgraf_orchestrator::OrchestratorError>,
    >,
    handle: kgraf_orchestrator::OrchestratorHandle,
    nodes: Vec<PortClient>,
}

fn start(p: &Parts, nodes: &[&str]) -> Rig {
    let o = Orchestrator::new(live(), p.services(WINDOW))
        .expect("orchestrator")
        .with_permissions(modes());
    let mut clients = Vec::new();
    for n in nodes {
        let (port, client) = channel_port(&format!("direct:{n}"), Arc::new(|| {}));
        o.attach_port(port);
        clients.push(client);
    }
    let handle = o.handle();
    let run = tokio::spawn(o.start(RunId::new("r1"), "make the plan".into()));
    Rig {
        run,
        handle,
        nodes: clients,
    }
}

/// A small message to a running node: injected at its next boundary, the
/// contract's instruction takes it as an additive amendment, the change log
/// names it, and no planner call is made.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_small_message_to_a_running_node_is_injected_and_amends_with_no_planner_call() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(plan),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a");
    let mut rig = start(&p, &["a"]);
    until("a is running", || running(&p, "a")).await;
    let worker = worker_of(&p, "a");
    let id = rig.nodes[0]
        .send(InboundKind::Direct, "keep the functions short", 1)
        .expect("send");
    assert_eq!(reply_to(&rig.nodes[0], &id).await, NODE_NOTED);
    until("the message is injected", || {
        inbox(&p, &worker)
            .iter()
            .any(|r| r.id.starts_with("direct-"))
    })
    .await;
    let row = inbox(&p, &worker)
        .into_iter()
        .find(|r| r.id.starts_with("direct-"))
        .expect("row");
    assert_eq!(row.mode, InjectMode::AtBoundary);
    assert!(row.text.contains("keep the functions short"));
    // The record is saved once the message is classified and applied.
    until("the message is applied", || {
        record_of(&p).is_some_and(|r| {
            direct_changes(&r)
                .first()
                .is_some_and(|c| c.state == ChangeState::Applied)
        })
    })
    .await;
    let r = record_of(&p).expect("record");
    let a = r.contract("a").expect("a");
    assert!(
        a.instruction
            .ends_with("From the user, directly: keep the functions short"),
        "{}",
        a.instruction
    );
    let log = direct_changes(&r);
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].state, ChangeState::Applied);
    assert_eq!(replan_calls(&p), 0, "no planner call on the path");
    assert_eq!(p.planner.calls(), 1, "only the first plan");
    hold.add_permits(16);
    let report = bounded(rig.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed);
    // The trace is read once the run ended and released its file.
    let events = trace_of(&p).await;
    let steps: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            TraceEvent::Change { step, .. } => Some(step.clone()),
            _ => None,
        })
        .collect();
    assert!(steps.contains(&"direct_small".to_owned()), "{steps:?}");
    // B14 (the message acknowledged) and B15 (handed to the worker holding
    // the node), once each, all kGraf time, and never a box line's B1.
    let count = |kind: LatencyKind| {
        events
            .iter()
            .filter(|e| match e {
                TraceEvent::Latency(l) if l.kind == kind => {
                    assert_eq!(l.model_us, 0, "{l:?}");
                    assert_eq!(l.kgraf_us + l.tools_us, l.wall_us, "{l:?}");
                    true
                }
                _ => false,
            })
            .count()
    };
    assert_eq!(count(LatencyKind::NodeNoteAck), 1, "one B14");
    assert_eq!(count(LatencyKind::NodeNoteDelivered), 1, "one B15");
    assert_eq!(count(LatencyKind::NoteAck), 0, "the message is not a B1");
}

/// A small message to a queued node amends its instruction directly, with no
/// worker to inject into.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_small_message_to_a_queued_node_amends_its_instruction_directly() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("b", "make b", "src/b.rs", &["a"]),
    ]);
    let p = Parts::open(
        dir.path(),
        planner(plan),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a");
    let mut rig = start(&p, &["b"]);
    until("a is running", || running(&p, "a")).await;
    let id = rig.nodes[0]
        .send(InboundKind::Direct, "name the helper parse_line", 1)
        .expect("send");
    reply_to(&rig.nodes[0], &id).await;
    until("b is amended", || {
        record_of(&p).is_some_and(|r| {
            r.contract("b")
                .is_some_and(|c| c.instruction.contains("name the helper parse_line"))
        })
    })
    .await;
    assert!(
        !record_of(&p)
            .expect("record")
            .contract("b")
            .expect("b")
            .instruction
            .is_empty()
    );
    assert_eq!(replan_calls(&p), 0);
    hold.add_permits(16);
    let report = bounded(rig.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed);
    // The worker that ran b read the amended instruction.
    assert!(
        p.stats
            .requests()
            .iter()
            .any(|(_, instruction, _)| instruction.contains("name the helper parse_line")),
        "b's worker was given the amendment"
    );
}

/// Rule 1: a path outside the contract's scope makes the message big. The
/// worker goes on, is told to report `direct_change`, and exactly one
/// background `replan_delta` call reconciles the plan.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_big_message_starts_one_background_delta_and_the_worker_keeps_running() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(plan),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a");
    let mut rig = start(&p, &["a"]);
    until("a is running", || running(&p, "a")).await;
    let worker = worker_of(&p, "a");
    let id = rig.nodes[0]
        .send(InboundKind::Direct, "also change src/other.rs to match", 1)
        .expect("send");
    reply_to(&rig.nodes[0], &id).await;
    until("one background delta call", || replan_calls(&p) == 1).await;
    let row = inbox(&p, &worker)
        .into_iter()
        .find(|r| r.id.starts_with("direct-"))
        .expect("the worker was told");
    assert!(row.text.contains("direct_change"), "{}", row.text);
    let r = record_of(&p).expect("record");
    assert!(
        r.contract("a").is_some_and(|c| !c.workers.is_empty()),
        "the worker was not stopped"
    );
    assert!(
        !r.contract("a")
            .expect("a")
            .instruction
            .contains("From the user, directly"),
        "a big change is not applied as a small amendment"
    );
    hold.add_permits(16);
    let report = bounded(rig.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(replan_calls(&p), 1, "exactly one reconciliation");
}

/// Rule 2: a path another live contract writes is a conflict. It is refused
/// with the reason shown, nothing is applied, and no planner call is made.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_naming_another_live_contracts_file_is_refused_with_the_reason() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("b", "make b", "src/b.rs", &[]),
    ]);
    let p = Parts::open(
        dir.path(),
        planner(plan),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make ");
    let mut rig = start(&p, &["a"]);
    until("a and b run", || running(&p, "a") && running(&p, "b")).await;
    let worker = worker_of(&p, "a");
    let id = rig.nodes[0]
        .send(InboundKind::Direct, "rewrite src/b.rs too", 1)
        .expect("send");
    reply_to(&rig.nodes[0], &id).await;
    until("the message is refused", || {
        record_of(&p).is_some_and(|r| {
            direct_changes(&r)
                .iter()
                .any(|c| matches!(c.state, ChangeState::Refused { .. }))
        })
    })
    .await;
    let r = record_of(&p).expect("record");
    let ChangeState::Refused { reason } = &direct_changes(&r)[0].state else {
        panic!("refused");
    };
    assert!(
        reason.contains("`b`") && reason.contains("src/b.rs"),
        "{reason}"
    );
    assert!(
        !r.contract("a")
            .expect("a")
            .instruction
            .contains("From the user, directly"),
        "nothing was applied"
    );
    let told = inbox(&p, &worker)
        .into_iter()
        .find(|r| r.id.starts_with("direct-"))
        .expect("the worker was told it was refused");
    assert!(told.text.contains("refused"), "{}", told.text);
    assert_eq!(replan_calls(&p), 0);
    hold.add_permits(16);
    let _ = bounded(rig.run).await;
}

/// Rule 2 on the worker's own work: after a small message, a write into
/// another live contract's file refuses it, undoes it, and starts the
/// contract again from the tip with the stopped attempt's note and without
/// the direct text; the stopped attempt's work is never merged.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_write_into_anothers_scope_stops_the_attempt_and_restarts_without_the_text() {
    let dir = tempfile::tempdir().expect("dir");
    // a's brief tells its worker to write b's file, which b's contract owns.
    let plan = plan_json(&[
        c("a", "make a WRITE src/b.rs", "src/a.rs", &[]),
        c("b", "make b", "src/b.rs", &[]),
    ]);
    let p = Parts::open(
        dir.path(),
        planner(plan),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    // Both workers wait at their first call, and again after their first
    // tool round, so the contracts stay open while the rule fires.
    let first = p.hold_workers("make ");
    let late = p.hold_workers_late("make ");
    let mut rig = start(&p, &["a"]);
    until("a and b run", || running(&p, "a") && running(&p, "b")).await;
    let first_worker = worker_of(&p, "a");
    let id = rig.nodes[0]
        .send(InboundKind::Direct, "keep the functions short", 1)
        .expect("send");
    reply_to(&rig.nodes[0], &id).await;
    until("the message amends a", || {
        record_of(&p).is_some_and(|r| {
            r.contract("a")
                .is_some_and(|c| c.instruction.contains("keep the functions short"))
        })
    })
    .await;
    first.add_permits(64);
    until("the rule fires and the change is refused", || {
        record_of(&p).is_some_and(|r| {
            direct_changes(&r)
                .iter()
                .any(|c| matches!(c.state, ChangeState::Refused { .. }))
        })
    })
    .await;
    // The contract starts again with a fresh worker.
    until("a has a new worker", || {
        record_of(&p).is_some_and(|r| {
            r.contract("a")
                .is_some_and(|c| !c.workers.is_empty() && c.workers[0] != first_worker)
        })
    })
    .await;
    let r = record_of(&p).expect("record");
    let a = r.contract("a").expect("a");
    assert!(
        !a.instruction.contains("keep the functions short"),
        "the direct text was taken back out: {}",
        a.instruction
    );
    assert!(
        a.last_stop
            .as_deref()
            .is_some_and(|s| s.contains("direct message")),
        "the new attempt's brief carries why: {:?}",
        a.last_stop
    );
    // The new attempt has asked for its brief: three first requests in all
    // (a's stopped attempt, b, a's new attempt), read only after the third.
    until("the new attempt has its brief", || {
        p.stats.openings.lock().expect("lock").len() >= 3
    })
    .await;
    let openings = p.stats.openings.lock().expect("lock").clone();
    assert!(
        !openings
            .iter()
            .any(|o| o.contains("keep the functions short")),
        "no attempt's brief carries the refused text: {openings:?}"
    );
    assert!(
        openings.iter().any(|o| o.contains("direct message")),
        "the new attempt's brief says why the last one was stopped: {openings:?}"
    );
    late.add_permits(64);
    rig.handle.stop().await;
    let _ = bounded(rig.run).await;
}

/// Rule 4 on the worker's own work: a dependency added to a manifest makes a
/// small message big after the fact; one reconciliation starts and the worker
/// is not stopped.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dependency_the_worker_adds_turns_a_small_message_big_once() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "Cargo.toml", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(plan),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    p.alpha.set_content("serde = \"1\"");
    p.beta.set_content("serde = \"1\"");
    let hold = p.hold_workers("make a");
    let mut rig = start(&p, &["a"]);
    until("a is running", || running(&p, "a")).await;
    let id = rig.nodes[0]
        .send(InboundKind::Direct, "use serde for the parsing", 1)
        .expect("send");
    reply_to(&rig.nodes[0], &id).await;
    until("the message amends a", || {
        record_of(&p).is_some_and(|r| !direct_changes(&r).is_empty())
    })
    .await;
    hold.add_permits(16);
    until("one reconciliation", || replan_calls(&p) == 1).await;
    let report = bounded(rig.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(replan_calls(&p), 1);
    let r = record_of(&p).expect("record");
    assert_eq!(
        direct_changes(&r).len(),
        2,
        "the message and its one reconciliation"
    );
}

/// A message to a verified contract is a follow-up through the delta path.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_to_a_verified_node_goes_through_the_delta_path() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("b", "make b", "src/b.rs", &["a"]),
    ]);
    let p = Parts::open(
        dir.path(),
        planner(plan),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make b");
    let mut rig = start(&p, &["a"]);
    until("a is verified and b runs", || {
        record_of(&p).is_some_and(|r| r.is_verified("a")) && running(&p, "b")
    })
    .await;
    let id = rig.nodes[0]
        .send(InboundKind::Direct, "also export a helper", 1)
        .expect("send");
    reply_to(&rig.nodes[0], &id).await;
    until("one delta call", || replan_calls(&p) == 1).await;
    hold.add_permits(16);
    let report = bounded(rig.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed);
}

/// `report_shortfall` as the run offers it, sent by `worker` with kind
/// `direct_change`, through the loop's real handler.
async fn report_direct_change(
    handle: &kgraf_orchestrator::OrchestratorHandle,
    worker: &AgentId,
) -> kgraf_orchestrator::ContractReply {
    handle
        .contract(kgraf_orchestrator::ContractControl::Shortfall {
            worker: worker.clone(),
            kind: kgraf_orchestrator::ShortfallKind::DirectChange,
            scope: kgraf_orchestrator::RequestScope::default(),
            need: "a second file".into(),
            why: "the user's message asks for one".into(),
            grounding: None,
            skill_refusal: None,
        })
        .await
        .expect("the loop answered")
}

/// The report tool's schema, rendered as the shared prefix of one vendor and
/// model (decision 0043).
fn prefix_of(tool: &kgraf_orchestrator::ShortfallTool) -> kgraf_runtime::PrefixSnapshot {
    use kgraf_tools::Tool;
    kgraf_runtime::PrefixSnapshot::new(
        kgraf_runtime::SharedPrefix {
            vendor: "vendor-a".into(),
            model: "m".into(),
            system: Vec::new(),
            tools: vec![tool.definition()],
            skill_catalog: Vec::new(),
            slice_pool: Vec::new(),
            mcp_instructions: Vec::new(),
        },
        &kgraf_runtime::NeutralPrefixEncoder,
    )
    .expect("snapshot")
}

/// The tool schema does not change while a run runs: an attempt assembled
/// before a direct message, one assembled while it is open and one after it
/// closes all hold one prefix, so none is refused at spawn as a second prefix.
/// The attempt that was running when the message came (assembled before it)
/// is offered `direct_change`, so it can report the big change it is told to.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_report_schema_is_one_prefix_before_during_and_after_a_direct_message() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(plan),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a");
    let mut rig = start(&p, &["a"]);
    let line = kgraf_orchestrator::ContractLine::new();
    line.bind(rig.handle.clone()).expect("bind");
    let tool = kgraf_orchestrator::ShortfallTool::new(line, kgraf_runtime::RefusalDirectory::new())
        .with_direct_change(true);
    let registry = kgraf_runtime::PrefixRegistry::new();
    until("a is running", || running(&p, "a")).await;
    let before = prefix_of(&tool);
    let kinds = |s: &kgraf_runtime::PrefixSnapshot| {
        s.prefix().tools[0].input_schema["properties"]["kind"]["enum"].clone()
    };
    assert_eq!(
        kinds(&before),
        serde_json::json!(["permission", "instructions", "direct_change"]),
        "an attempt assembled before the message can report it"
    );
    registry.admit(&before).expect("the first attempt");
    let id = rig.nodes[0]
        .send(InboundKind::Direct, "also change src/other.rs to match", 1)
        .expect("send");
    reply_to(&rig.nodes[0], &id).await;
    until("the message is taken", || {
        record_of(&p).is_some_and(|r| !direct_changes(&r).is_empty())
    })
    .await;
    let worker = worker_of(&p, "a");
    let during = prefix_of(&tool);
    registry
        .admit(&during)
        .expect("an attempt assembled while the message is open");
    // The worker that was running when the message came reports it.
    let reply = report_direct_change(&rig.handle, &worker).await;
    assert!(
        matches!(&reply, kgraf_orchestrator::ContractReply::ShortfallAnswered(t) if t.contains("reconciled")),
        "{reply:?}"
    );
    hold.add_permits(16);
    let report = bounded(rig.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed);
    registry
        .admit(&prefix_of(&tool))
        .expect("an attempt assembled after the message closed");
    assert!(
        registry.invalidations().is_empty(),
        "no prefix was replaced"
    );
}

/// A `direct_change` report with no direct message open for the worker's
/// contract is refused, saying so and naming the kinds to use instead.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_direct_change_report_with_no_open_message_is_refused() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        planner(plan),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let hold = p.hold_workers("make a");
    let rig = start(&p, &["a"]);
    until("a is running", || running(&p, "a")).await;
    let reply = report_direct_change(&rig.handle, &worker_of(&p, "a")).await;
    match &reply {
        kgraf_orchestrator::ContractReply::ShortfallInvalid(t) => {
            assert!(t.contains("no direct message"), "{t}");
            assert!(
                t.contains("permission") && t.contains("instructions"),
                "{t}"
            );
        }
        other => panic!("refused: {other:?}"),
    }
    hold.add_permits(16);
    let report = bounded(rig.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed);
    assert_eq!(
        replan_calls(&p),
        0,
        "a refused report starts no reconciliation"
    );
}
