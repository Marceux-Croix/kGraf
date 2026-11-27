//! Streamed delta dispatch (decision 0100, section 3, rule 7), through the
//! real loop: a completed run is reopened with a change, and while the
//! change's `replan_delta` answer streams, its first added contract starts.
//!
//! The planner is a fake provider. A plan call gets the run's first plan,
//! whole. A delta call answers with the next scripted delta; streamed, it
//! sends the opening and the first added contract, then holds the rest until
//! a worker request for that contract has been seen ([`HOLD`] is only a cap
//! against a hang). With streaming on, that request comes before the delta's
//! last byte; off, after it. A test that depends on it asserts it first, so
//! a miss reads as "the precondition did not hold". No test waits on a fixed
//! sleep: each waits on an event, with a deadline. Every test asserts an
//! effect: what ran, in which order, what the ledger, the record and the
//! trace say.

mod support;

use kgraf_core::{Protocol, RunId, TokenUsage};
use kgraf_orchestrator::delta::ChangeState;
use kgraf_orchestrator::{
    ChangeInput, Closure, ModelCaller, ModelDecomposer, Orchestrator, OrchestratorConfig, Received,
    RunReport, RunStateRecord, RunStatus, RunStore, Services, TraceEvent, TraceFault, TraceLog,
};
use kgraf_provider::{
    CallToken, Capabilities, Content, Provider, ProviderError, Request, Response, StopReason,
    StreamEvent, Streaming,
};
use kgraf_tools::{ModeSource, PermissionControl, PermissionMode};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use support::*;

const WINDOW: u64 = 200_000;
/// The longest a streamed delta holds the rest of its answer for a worker:
/// a cap against a hang, never a timing a test depends on.
const HOLD: Duration = Duration::from_secs(30);
/// The file of the contract that starts early, as its worker's opening names
/// it.
const EARLY: &str = "WRITE src/b.rs";

/// The planner: the first plan whole, then the scripted deltas.
struct DeltaStreamer {
    plan: String,
    /// The adds of each delta call, by call (the last repeats).
    deltas: Vec<Vec<Value>>,
    /// Keys written after `add` in every delta answer (`,"change":[...]`).
    tail: String,
    stats: Arc<Stats>,
    /// After the first add and the worker request, never send the rest: the
    /// process is killed with the delta unfinished.
    forever: bool,
    delta_calls: AtomicUsize,
    streamed: AtomicUsize,
    buffered: AtomicUsize,
    /// Per delta call: whether the early worker's request had arrived when
    /// the answer's last byte was delivered.
    worker_before_end: Mutex<Vec<bool>>,
    /// The prompt text of each delta call, in order.
    prompts: Mutex<Vec<String>>,
    /// A streamed delta waits for the early worker. Off for a test in which
    /// no worker starts early: the rest then follows at once.
    expect_worker: AtomicBool,
    /// Run once, when the first streamed delta has seen its early worker,
    /// before the rest is sent.
    on_seen: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// The first streamed delta waits this long more once its worker is
    /// seen: a delta call that takes time.
    linger: Mutex<Duration>,
    /// The streamed delta call fails once its worker is seen.
    fail: AtomicBool,
    /// How many adds the first piece of a delta carries.
    head_adds: AtomicUsize,
}

impl DeltaStreamer {
    fn new(deltas: Vec<Vec<Value>>, stats: Arc<Stats>, forever: bool) -> Arc<Self> {
        Self::with_tail(deltas, String::new(), stats, forever)
    }

    fn with_tail(
        deltas: Vec<Vec<Value>>,
        tail: String,
        stats: Arc<Stats>,
        forever: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            plan: plan_json(&[c("a", "make a", "src/a.rs", &[])]),
            deltas,
            tail,
            stats,
            forever,
            delta_calls: AtomicUsize::new(0),
            streamed: AtomicUsize::new(0),
            buffered: AtomicUsize::new(0),
            worker_before_end: Mutex::new(Vec::new()),
            prompts: Mutex::new(Vec::new()),
            expect_worker: AtomicBool::new(true),
            on_seen: Mutex::new(None),
            linger: Mutex::new(Duration::ZERO),
            fail: AtomicBool::new(false),
            head_adds: AtomicUsize::new(1),
        })
    }

    fn note_prompt(&self, request: &Request) {
        let text: String = request
            .messages
            .iter()
            .flat_map(|m| m.content.iter().filter_map(Content::as_text))
            .collect::<Vec<_>>()
            .join("\n");
        self.prompts.lock().expect("lock").push(text);
    }

    /// The delta answer in two pieces: the opening and the first adds
    /// ([`Self::head_adds`]), then the rest.
    fn pieces(&self, n: usize) -> (String, String) {
        let adds = &self.deltas[n.min(self.deltas.len() - 1)];
        let items: Vec<String> = adds.iter().map(Value::to_string).collect();
        let k = self.head_adds.load(Ordering::SeqCst).clamp(1, items.len());
        let head = format!(r#"{{"kind":"delta","add":[{}"#, items[..k].join(","));
        let rest: String = items[k..].iter().map(|i| format!(",{i}")).collect();
        (head, format!("{rest}]{}}}", self.tail))
    }

    fn worker_seen(&self) -> bool {
        self.stats
            .openings
            .lock()
            .expect("lock")
            .iter()
            .any(|o| o.contains(EARLY))
    }

    fn end_of_delta(&self) {
        self.worker_before_end
            .lock()
            .expect("lock")
            .push(self.worker_seen());
    }

    fn response(
        request: &Request,
        token: &CallToken,
        text: String,
    ) -> Result<Response, ProviderError> {
        let usage = TokenUsage {
            uncached_input: 300,
            text_output: 120,
            ..TokenUsage::default()
        };
        token.settle(&usage, None)?;
        Ok(Response {
            finish_reason: None,
            model: request.model.clone(),
            content: vec![Content::text(text)],
            stop_reason: StopReason::EndTurn,
            usage,
            request_id: None,
        })
    }
}

/// Whether `request` is a delta call: its prompt carries the change block.
fn is_delta(request: &Request) -> bool {
    request.messages.iter().any(|m| {
        m.content
            .iter()
            .filter_map(Content::as_text)
            .any(|t| t.contains("<change>"))
    })
}

#[async_trait::async_trait]
impl Provider for DeltaStreamer {
    fn adapter(&self) -> &'static str {
        "fake-stream-delta"
    }

    fn protocol(&self) -> Protocol {
        Protocol::Additive
    }

    async fn complete(
        &self,
        request: &Request,
        token: &CallToken,
    ) -> Result<Response, ProviderError> {
        if !is_delta(request) {
            return Self::response(request, token, self.plan.clone());
        }
        let n = self.delta_calls.fetch_add(1, Ordering::SeqCst);
        self.note_prompt(request);
        self.buffered.fetch_add(1, Ordering::SeqCst);
        let (head, rest) = self.pieces(n);
        self.end_of_delta();
        Self::response(request, token, format!("{head}{rest}"))
    }

    fn capabilities(&self) -> Capabilities<'_> {
        Capabilities::none().with_streaming(self)
    }
}

#[async_trait::async_trait]
impl Streaming for DeltaStreamer {
    async fn stream(
        &self,
        request: &Request,
        token: &CallToken,
        sink: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<Response, ProviderError> {
        if !is_delta(request) {
            sink(StreamEvent::Delta {
                content: Content::text(self.plan.clone()),
            });
            return Self::response(request, token, self.plan.clone());
        }
        let n = self.delta_calls.fetch_add(1, Ordering::SeqCst);
        self.note_prompt(request);
        self.streamed.fetch_add(1, Ordering::SeqCst);
        let (head, rest) = self.pieces(n);
        let mut text = String::new();
        for part in head.as_bytes().chunks(9) {
            let part = String::from_utf8_lossy(part).into_owned();
            text.push_str(&part);
            sink(StreamEvent::Delta {
                content: Content::text(part),
            });
            tokio::task::yield_now().await;
        }
        let until = Instant::now() + HOLD;
        while self.expect_worker.load(Ordering::SeqCst)
            && !self.worker_seen()
            && Instant::now() < until
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        if let Some(f) = self.on_seen.lock().expect("lock").take() {
            f();
        }
        let linger = std::mem::take(&mut *self.linger.lock().expect("lock"));
        tokio::time::sleep(linger).await;
        if self.forever {
            std::future::pending::<()>().await;
        }
        if self.fail.load(Ordering::SeqCst) {
            self.end_of_delta();
            return Err(ProviderError::Http {
                adapter: "fake-stream-delta",
                status: 400,
                body: "the request was refused".into(),
                retry_after_ms: None,
            });
        }
        for part in rest.as_bytes().chunks(9) {
            let part = String::from_utf8_lossy(part).into_owned();
            text.push_str(&part);
            sink(StreamEvent::Delta {
                content: Content::text(part),
            });
            tokio::task::yield_now().await;
        }
        self.end_of_delta();
        Self::response(request, token, text)
    }
}

/// One added contract as the planner writes it.
fn add(id: &str, path: &str, deps: &[&str]) -> Value {
    json!({
        "id": id,
        "instruction": format!("make {id} WRITE {path}"),
        "acceptance": format!("{path} exists"),
        "writes": [{"path": path}],
        "depends_on": deps,
        "tools": ["write_file"],
    })
}

/// A config with plan streaming `on`, on a planner route whose streamed
/// exchange is recorded.
fn cfg(on: bool) -> OrchestratorConfig {
    let mut c = config();
    // Long: a renewal task starved on a loaded machine must not lapse a
    // held worker's lease, which would let an overlapping contract in. The
    // test that kills a process shortens it for that process only.
    c.lease_ttl_ms = 30_000;
    c.plan_streaming = on;
    c.plan_stream_route = "anthropic".into();
    c.plan_stream_route_recorded = true;
    c
}

fn services(p: &Parts, planner: Arc<DeltaStreamer>) -> Services {
    let mut services = p.services(WINDOW);
    services.decomposer = Arc::new(ModelDecomposer(ModelCaller {
        reasoning: Default::default(),
        provider: planner,
        ledger: p.ledger.clone(),
        model: PLAN_MODEL.into(),
        max_output_tokens: 2_000,
        agent: "orchestrator:r1".into(),
        task: "r1".into(),
    }));
    services
}

fn parts(dir: &std::path::Path) -> Parts {
    std::fs::create_dir_all(dir.join("src")).expect("src");
    Parts::open_with(
        dir,
        |_| String::new(),
        |_| SERVES.into(),
        Duration::from_millis(5),
        true,
    )
}

async fn bounded<T>(f: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(90), f)
        .await
        .expect("finished within 90 s")
}

/// A first run of contract `a` to completion, plan streaming off.
async fn completed_run(p: &Parts, planner: Arc<DeltaStreamer>) {
    let o = Orchestrator::new(cfg(false), services(p, planner)).expect("orchestrator");
    let report = bounded(o.start(RunId::new("r1"), "make a".into()))
        .await
        .expect("first run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
}

/// Permissions in `mode`.
fn mode(mode: PermissionMode) -> Arc<PermissionControl> {
    let control = Arc::new(PermissionControl::manual());
    control
        .set_mode(mode, ModeSource::UserInterface)
        .expect("mode");
    control
}

/// A mode that asks before no change: the early start's mode gate is open.
fn decides() -> Arc<PermissionControl> {
    mode(PermissionMode::OrchestratorDecides)
}

struct Out {
    report: RunReport,
    events: Vec<TraceEvent>,
    planner: Arc<DeltaStreamer>,
    p: Parts,
    _dir: tempfile::TempDir,
}

/// What a reopen ended with, before its report is read.
struct Reopened {
    result: Result<RunReport, kgraf_orchestrator::OrchestratorError>,
    planner: Arc<DeltaStreamer>,
    p: Parts,
    dir: tempfile::TempDir,
}

/// Complete a run of `a`, then reopen it with a change answered by `deltas`,
/// under a mode that does not ask.
async fn reopened(deltas: Vec<Vec<Value>>, on: bool) -> Out {
    reopened_with(deltas, cfg(on), decides(), |_, _| {}).await
}

/// [`reopened`] with its config and permissions; `setup` readies the planner
/// and the parts before the reopen.
async fn reopened_with(
    deltas: Vec<Vec<Value>>,
    c: OrchestratorConfig,
    control: Arc<PermissionControl>,
    setup: impl FnOnce(&Parts, &DeltaStreamer),
) -> Out {
    let r = reopen_faulted(deltas, c, control, None, setup).await;
    let report = r.result.expect("reopen");
    let events = trace(&r.p).await;
    Out {
        report,
        events,
        planner: r.planner,
        p: r.p,
        _dir: r.dir,
    }
}

/// [`reopened_with`], with a trace write that fails on demand, and the
/// reopen's result as it came.
async fn reopen_faulted(
    deltas: Vec<Vec<Value>>,
    c: OrchestratorConfig,
    control: Arc<PermissionControl>,
    fault: Option<TraceFault>,
    setup: impl FnOnce(&Parts, &DeltaStreamer),
) -> Reopened {
    let dir = tempfile::tempdir().expect("dir");
    let p = parts(dir.path());
    let planner = DeltaStreamer::new(deltas, p.stats.clone(), false);
    completed_run(&p, planner.clone()).await;
    setup(&p, &planner);
    let mut o = Orchestrator::new(c, services(&p, planner.clone()))
        .expect("orchestrator")
        .with_permissions(control);
    if let Some(fault) = fault {
        o = o.with_trace_fault(fault);
    }
    let result = bounded(o.reopen(
        RunId::new("r1"),
        ChangeInput::change("also make b and c", Received::now()),
    ))
    .await;
    Reopened {
        result,
        planner,
        p,
        dir,
    }
}

/// The early worker's request was out before the delta ended: the
/// precondition of a test of what happens to a started contract.
fn assert_started_early(planner: &DeltaStreamer) {
    assert_eq!(
        planner.worker_before_end.lock().expect("lock").first(),
        Some(&true),
        "precondition: the early worker's request was out before the delta ended"
    );
}

/// Contract `id` was cut: closed as superseded, not open, never merged, its
/// id kept as change 1's own cut, its rows settled.
fn assert_cut(p: &Parts, id: &str) {
    assert_cut_record(p, id);
    assert_rows_settled(p, id);
}

/// [`assert_cut`] without the rows: a killed process leaves the row of a
/// request in flight unreconciled (listed by `kgraf unreconciled`).
fn assert_cut_record(p: &Parts, id: &str) {
    let r = record(p);
    assert!(r.contract(id).is_none(), "{id} is not open");
    assert!(!r.is_verified(id), "a cut contract never merges");
    assert!(
        r.coordination
            .closed
            .iter()
            .any(|c| c.contract == id && c.closure == Closure::Superseded),
        "{id} is closed as superseded"
    );
    assert_eq!(r.changes[0].streamed, None);
    assert_eq!(r.changes[0].stream_cut, [id]);
}

async fn trace(p: &Parts) -> Vec<TraceEvent> {
    TraceLog::open(&p.dir.join("runs").join("r1").join("trace.jsonl"))
        .await
        .expect("trace")
        .load()
        .await
        .expect("load")
}

fn record(p: &Parts) -> RunStateRecord {
    RunStore::new(p.graph.clone())
        .load(&RunId::new("r1"))
        .expect("load")
        .expect("record")
}

fn stream_notes(events: &[TraceEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            TraceEvent::Notice { detail, .. } if detail.starts_with("plan streaming:") => {
                Some(detail.clone())
            }
            _ => None,
        })
        .collect()
}

fn rate(p: &Parts) -> Value {
    let g = p.graph.lock().expect("lock");
    let text = g
        .meta(&format!("plan_stream/{PLAN_MODEL}"))
        .expect("meta")
        .unwrap_or_else(|| "null".into());
    serde_json::from_str(&text).expect("json")
}

/// How many workers started on the contract whose instruction names `path`.
fn workers_on(p: &Parts, path: &str) -> usize {
    p.stats
        .openings
        .lock()
        .expect("lock")
        .iter()
        .filter(|t| t.contains(&format!("WRITE {path}")))
        .count()
}

/// Orchestrator `replan_delta` ledger rows.
fn delta_rows(p: &Parts) -> usize {
    p.ledger
        .calls()
        .expect("calls")
        .iter()
        .filter(|c| {
            c.agent_id.starts_with("orchestrator:")
                && c.trace.kind.as_deref() == Some("replan_delta")
        })
        .count()
}

/// Every ledger row of contract `id`'s workers is settled, none left open
/// (as `tests/plan_streaming.rs` accepts: counted, cancelled, or a known
/// zero for a row the cut reached before its request left). A cut worker
/// may have made no call at all.
fn assert_rows_settled(p: &Parts, id: &str) {
    let rows = p
        .ledger
        .calls_under_task(&format!("r1/{id}"), None)
        .expect("rows");
    for r in &rows {
        let settled = match r.settlement {
            kgraf_provider::Settlement::Counted | kgraf_provider::Settlement::Cancelled => true,
            kgraf_provider::Settlement::Failed => r.usage == TokenUsage::default(),
            _ => false,
        };
        assert!(
            settled && r.finished_ms.is_some(),
            "a row of {id} is settled: {r:?}"
        );
    }
}

/// The transcripts kept for contract `id`'s workers, by file name.
fn transcripts(p: &Parts, id: &str) -> Vec<String> {
    let dir = p.dir.join("runs").join("r1").join("workers");
    let mut out: Vec<String> = std::fs::read_dir(&dir)
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.contains(id))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn two_adds() -> Vec<Value> {
    vec![add("b", "src/b.rs", &[]), add("c", "src/c.rs", &[])]
}

/// An added contract dispatches before the delta ends: its worker's first
/// request leaves before the delta's last byte, it runs once, and the change
/// applies with it as its add.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_added_contracts_worker_request_precedes_the_deltas_last_byte() {
    let o = reopened(vec![two_adds()], true).await;
    assert_eq!(
        *o.planner.worker_before_end.lock().expect("lock"),
        [true],
        "the early worker's request was out before the delta ended"
    );
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.planner.streamed.load(Ordering::SeqCst), 1);
    let r = record(&o.p);
    assert_eq!(r.changes[0].state, ChangeState::Applied);
    assert!(
        r.is_verified("d1.b") && r.is_verified("d1.c"),
        "{:?}",
        r.verified_contracts
    );
    assert_eq!(r.changes[0].streamed, None, "the plan's own now");
    assert!(r.changes[0].stream_started);
    assert!(r.changes[0].stream_cut.is_empty());
    assert_eq!(workers_on(&o.p, "src/b.rs"), 1, "started once, never again");
    assert_eq!(delta_rows(&o.p), 1);
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract d1.b started while change 1's delta streams")),
        "{notes:?}"
    );
    assert_eq!(rate(&o.p), json!({"started": 1, "cut": 0}));
}

/// Off: the same change is one complete delta call, no worker starts before
/// it ends, and the run ends as the streamed one does: the same contracts
/// verified with the same plan specs, the same change state, one delta row.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_plan_streaming_off_the_delta_is_the_complete_call() {
    let off = reopened(vec![two_adds()], false).await;
    assert_eq!(off.report.status, RunStatus::Completed, "{:?}", off.report);
    assert_eq!(off.planner.streamed.load(Ordering::SeqCst), 0);
    assert_eq!(off.planner.buffered.load(Ordering::SeqCst), 1);
    assert_eq!(
        *off.planner.worker_before_end.lock().expect("lock"),
        [false]
    );
    assert!(stream_notes(&off.events).is_empty());
    let on = reopened(vec![two_adds()], true).await;
    let (r_off, r_on) = (record(&off.p), record(&on.p));
    // The same contracts verified; the order they merged in is the order
    // their workers finished, which is timing, not the plan.
    let sorted = |r: &RunStateRecord| {
        let mut v = r.verified_contracts.clone();
        v.sort();
        v
    };
    assert_eq!(sorted(&r_off), sorted(&r_on));
    assert_eq!(r_off.plan_specs, r_on.plan_specs);
    assert_eq!(r_off.changes[0].state, r_on.changes[0].state);
    assert_eq!(r_off.changes[0].applied, r_on.changes[0].applied);
    assert!(!r_off.changes[0].stream_started);
    assert_eq!(delta_rows(&off.p), 1);
    assert_eq!(rate(&off.p), Value::Null, "nothing counted off");
}

/// A route without a recorded streamed exchange gets the complete call, and
/// the trace says why.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_route_without_a_recorded_streamed_exchange_gets_the_complete_delta_call() {
    let dir = tempfile::tempdir().expect("dir");
    let p = parts(dir.path());
    let planner = DeltaStreamer::new(vec![two_adds()], p.stats.clone(), false);
    completed_run(&p, planner.clone()).await;
    let mut c = cfg(true);
    c.plan_stream_route_recorded = false;
    let o = Orchestrator::new(c, services(&p, planner.clone()))
        .expect("orchestrator")
        .with_permissions(decides());
    let report = bounded(o.reopen(
        RunId::new("r1"),
        ChangeInput::change("also make b and c", Received::now()),
    ))
    .await
    .expect("reopen");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(planner.streamed.load(Ordering::SeqCst), 0);
    assert_eq!(*planner.worker_before_end.lock().expect("lock"), [false]);
    let notes = stream_notes(&trace(&p).await);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("not used for change 1") && n.contains("no recorded live")),
        "{notes:?}"
    );
}

/// A contract the final delta drops is cut and settled: the first answer is
/// refused (an add depends on an unknown id) and re-asked; the second answer
/// no longer adds the started contract. Its worker is stopped, its rows
/// settled, it is closed as superseded and counted, and it never merges.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_started_contract_the_final_delta_drops_is_cut_and_settled() {
    let refused = vec![add("b", "src/b.rs", &[]), add("c", "src/c.rs", &["nope"])];
    let dropped = vec![add("c", "src/c.rs", &[])];
    let o = reopened(vec![refused, dropped], true).await;
    assert_started_early(&o.planner);
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.planner.streamed.load(Ordering::SeqCst), 1);
    assert_eq!(
        o.planner.buffered.load(Ordering::SeqCst),
        1,
        "the re-ask is one complete call: one start per change"
    );
    let r = record(&o.p);
    assert_eq!(r.changes[0].state, ChangeState::Applied);
    assert!(r.is_verified("d1.c"), "{:?}", r.verified_contracts);
    assert!(!r.is_verified("d1.b"), "a cut contract never merges");
    assert!(r.contract("d1.b").is_none(), "not open");
    assert!(
        r.coordination
            .closed
            .iter()
            .any(|c| c.contract == "d1.b" && c.closure == Closure::Superseded)
    );
    assert_eq!(r.changes[0].streamed, None);
    assert_eq!(r.changes[0].stream_cut, ["d1.b"]);
    assert_rows_settled(&o.p, "d1.b");
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract d1.b was cut (the change's answer no longer has it)")),
        "{notes:?}"
    );
    assert_eq!(rate(&o.p), json!({"started": 1, "cut": 1}));
}

/// A contract the final delta changes is cut and counted, and the changed
/// contract runs as the change adds it, under the same id with a new worker
/// id: the cut worker's transcript is kept, never continued.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_started_contract_the_final_delta_changes_is_cut_and_its_id_renewed() {
    let refused = vec![add("b", "src/b.rs", &[]), add("c", "src/c.rs", &["nope"])];
    let mut changed_b = add("b", "src/b.rs", &[]);
    changed_b["instruction"] = json!("make b differently WRITE src/b.rs");
    let changed = vec![changed_b, add("c", "src/c.rs", &[])];
    let o = reopened(vec![refused, changed], true).await;
    assert_started_early(&o.planner);
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    let r = record(&o.p);
    assert!(
        r.is_verified("d1.b") && r.is_verified("d1.c"),
        "{:?}",
        r.verified_contracts
    );
    assert_eq!(r.changes[0].stream_cut, ["d1.b"]);
    assert_eq!(
        workers_on(&o.p, "src/b.rs"),
        2,
        "the cut worker, then the new one"
    );
    let kept = transcripts(&o.p, "d1");
    let b: Vec<&String> = kept.iter().filter(|n| n.contains("b-r0")).collect();
    assert!(
        b.iter().any(|n| !n.contains("n1")) && b.iter().any(|n| n.contains("n1")),
        "the cut worker's transcript and the renewed worker's: {kept:?}"
    );
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract d1.b was cut (the change's answer changed it)")),
        "{notes:?}"
    );
    assert_eq!(rate(&o.p), json!({"started": 1, "cut": 1}));
}

/// A live run of `a` with a change typed while `a` runs: it adds `b` and
/// replaces the running `a`, a cutting change. The mode asks before no change
/// when the delta call starts, so `b` starts early. Once `b`'s worker is out
/// the user moves the mode to Auto, which asks before a cutting change, so
/// the card waits while `b` runs and finishes. `a`'s worker is held until the
/// test adds permits to `hold`.
struct Live {
    p: Parts,
    planner: Arc<DeltaStreamer>,
    desk: Arc<kgraf_orchestrator::ReviewDesk>,
    handle: kgraf_orchestrator::OrchestratorHandle,
    run: tokio::task::JoinHandle<Result<RunReport, kgraf_orchestrator::OrchestratorError>>,
    hold: Arc<tokio::sync::Semaphore>,
    _client: kgraf_orchestrator::PortClient,
    _dir: tempfile::TempDir,
}

/// The trace notice of the early contract's held merge.
const HELD: &str = "contract d1.b finished; its merge waits until change 1 is applied";

/// The live run of [`Live`], at the card, with `b` finished and its merge
/// held.
async fn live_at_card() -> Live {
    let dir = tempfile::tempdir().expect("dir");
    let p = parts(dir.path());
    let replace_a = json!({
        "id": "a",
        "spec": {
            "id": "a",
            "instruction": "make a WRITE src/d.rs",
            "acceptance": "src/d.rs exists",
            "writes": [{"path": "src/d.rs"}],
            "tools": ["write_file"],
        },
        "why": "the user asked",
    });
    let planner = DeltaStreamer::with_tail(
        vec![vec![add("b", "src/b.rs", &[])]],
        format!(r#","change":[{replace_a}]"#),
        p.stats.clone(),
        false,
    );
    let control = decides();
    let switch = control.clone();
    *planner.on_seen.lock().expect("lock") = Some(Box::new(move || {
        switch
            .set_mode(PermissionMode::Auto, ModeSource::UserInterface)
            .expect("mode");
    }));
    // Only a's worker is held: it runs while the change is planned.
    let hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = kgraf_orchestrator::channel_port("box", Arc::new(|| {}));
    let mut c = cfg(true);
    c.live_changes = true;
    let o = Orchestrator::new(c, services(&p, planner.clone()))
        .expect("orchestrator")
        .with_permissions(control)
        .with_question_attendance(kgraf_orchestrator::QuestionAttendance::Box);
    let desk = o.review_desk();
    let handle = o.handle();
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    let open = || {
        RunStore::new(p.graph.clone())
            .load(&RunId::new("r1"))
            .ok()
            .flatten()
    };
    until("a is running", || {
        open().is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(
            kgraf_orchestrator::InboundKind::Change,
            "also make b, and write d instead of a",
            1,
        )
        .expect("send");
    until_long("the card", || desk.pending_change().is_some()).await;
    assert_started_early(&planner);
    // The trace log is held by the live run: its file is read as text.
    let trace_file = p.dir.join("runs").join("r1").join("trace.jsonl");
    until_long("the early worker's merge is held", || {
        std::fs::read_to_string(&trace_file).is_ok_and(|t| t.contains(HELD))
    })
    .await;
    let r = open().expect("record");
    assert!(!r.is_verified("d1.b"), "no merge while the card waits");
    assert_eq!(r.changes[0].state, ChangeState::Answered);
    Live {
        p,
        planner,
        desk,
        handle,
        run,
        hold,
        _client: client,
        _dir: dir,
    }
}

/// [`until`] with a deadline for a loaded machine.
async fn until_long(what: &str, f: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !f() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// With live changes, a started contract may finish while its change waits on
/// a card, but it merges only once the change is applied: the yes applies the
/// change, and the held merge is released after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_started_contract_merges_only_after_its_change_is_applied() {
    let l = live_at_card().await;
    let card = l.desk.pending_change().expect("card");
    assert_eq!(card.class, "cutting");
    l.desk.answer_change(card.number, true).expect("answer");
    l.hold.add_permits(16);
    let report = bounded(l.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let r = record(&l.p);
    assert!(
        r.is_verified("d1.b") && r.is_verified("d1.a"),
        "{:?}",
        r.verified_contracts
    );
    let notes = stream_notes(&trace(&l.p).await);
    let at = |s: &str| notes.iter().position(|n| n.contains(s));
    assert!(
        at(HELD) < at("contract d1.b merges") && at("contract d1.b merges").is_some(),
        "{notes:?}"
    );
    assert_eq!(workers_on(&l.p, "src/b.rs"), 1);
    assert_eq!(l.planner.streamed.load(Ordering::SeqCst), 1);
    // Two starts: `a` while the first plan streamed, `d1.b` while the delta
    // did. The route's count is shared.
    assert_eq!(rate(&l.p), json!({"started": 2, "cut": 0}));
}

/// The user's no at the card cuts the started contract, not counted (the no
/// says nothing of the planner route); its held merge goes with it, and the
/// run ends with `a` as it was.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_users_no_cuts_the_started_contract_uncounted() {
    let l = live_at_card().await;
    let card = l.desk.pending_change().expect("card");
    l.desk.answer_change(card.number, false).expect("answer");
    l.hold.add_permits(16);
    let report = bounded(l.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_cut(&l.p, "d1.b");
    let r = record(&l.p);
    assert!(r.is_verified("a"), "{:?}", r.verified_contracts);
    assert!(matches!(r.changes[0].state, ChangeState::Refused { .. }));
    // `a`'s start while the first plan streamed, then `d1.b`'s, uncut.
    assert_eq!(rate(&l.p), json!({"started": 2, "cut": 0}));
    let notes = stream_notes(&trace(&l.p).await);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract d1.b was cut (you answered no to the change)")),
        "{notes:?}"
    );
}

/// A started contract that has finished and waits for its change's card runs
/// no worker, so it holds no worker slot: only `a`, whose worker still runs,
/// does. After the yes the held contract merges all the same and nothing is
/// left in flight.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_held_finished_contract_frees_its_slot_and_still_merges_after_the_yes() {
    let l = live_at_card().await;
    assert_eq!(
        l.p.admission.gate().in_flight(),
        (1, 1),
        "only a's running worker holds a slot while d1.b waits"
    );
    let card = l.desk.pending_change().expect("card");
    l.desk.answer_change(card.number, true).expect("answer");
    l.hold.add_permits(16);
    let report = bounded(l.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert!(record(&l.p).is_verified("d1.b"));
    assert_eq!(l.p.admission.gate().in_flight(), (0, 0));
}

/// The same held contract, after the no: its slot was already back, it is cut
/// cleanly, and no slot is released twice or left held.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_held_finished_contract_is_cut_cleanly_after_the_no() {
    let l = live_at_card().await;
    assert_eq!(l.p.admission.gate().in_flight(), (1, 1));
    let card = l.desk.pending_change().expect("card");
    l.desk.answer_change(card.number, false).expect("answer");
    l.hold.add_permits(16);
    let report = bounded(l.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_cut(&l.p, "d1.b");
    assert_eq!(l.p.admission.gate().in_flight(), (0, 0));
}

/// A session closed while the card waits applies no further change: once
/// nothing runs, the started contract and its held merge are cut, not
/// counted, before the run's end is read. The run ends as it would with no
/// started contract: `a` merged, the run complete, not blocked on a contract
/// that no change will apply.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_closed_at_the_card_cuts_the_started_contract() {
    let l = live_at_card().await;
    l.handle.close().await;
    l.hold.add_permits(16);
    let report = bounded(l.run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_cut(&l.p, "d1.b");
    let r = record(&l.p);
    assert!(r.is_verified("a"), "{:?}", r.verified_contracts);
    // `a`'s start while the first plan streamed, then `d1.b`'s, uncut.
    assert_eq!(rate(&l.p), json!({"started": 2, "cut": 0}));
    let notes = stream_notes(&trace(&l.p).await);
    assert!(
        notes.iter().any(|n| n
            .contains("contract d1.b was cut (the session was closed before the change applied)")),
        "{notes:?}"
    );
    assert_eq!(workers_on(&l.p, "src/b.rs"), 1);
}

/// Wait until every lease in the graph has expired: the killed process's
/// leases, the run's own among them, are free for the next process.
fn wait_leases_expired(p: &Parts) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let live = {
            let g = p.graph.lock().expect("lock");
            let reg = kgraf_graph::LeaseRegistry::new(&g);
            let now = now_ms();
            reg.all()
                .expect("leases")
                .iter()
                .any(|l| l.expires_ms > now)
                || reg
                    .all_nodes()
                    .expect("node leases")
                    .iter()
                    .any(|l| l.expires_ms > now)
        };
        if !live {
            return;
        }
        assert!(Instant::now() < deadline, "the leases never expired");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A first process killed while its delta streams, with `d1.b` started and
/// saved; `edit` changes the saved record before the second process resumes.
fn killed_while_streaming(dir: &std::path::Path, edit: impl FnOnce(&mut RunStateRecord)) {
    let first = runtime();
    let p1 = parts(dir);
    let planner1 = DeltaStreamer::new(vec![two_adds()], p1.stats.clone(), true);
    first.block_on(completed_run(&p1, planner1.clone()));
    let mut c = cfg(true);
    // The killed process's leases lapse soon after the kill.
    c.lease_ttl_ms = 3_000;
    let o = Orchestrator::new(c, services(&p1, planner1.clone()))
        .expect("orchestrator")
        .with_permissions(decides());
    first.spawn(o.reopen(
        RunId::new("r1"),
        ChangeInput::change("also make b and c", Received::now()),
    ));
    let deadline = Instant::now() + Duration::from_secs(30);
    while !(planner1.worker_seen() && planner1.streamed.load(Ordering::SeqCst) == 1) {
        assert!(Instant::now() < deadline, "no early worker before the kill");
        std::thread::sleep(Duration::from_millis(5));
    }
    // The dispatch has ended once its start is traced: a kill before that
    // would leave the undo of a dispatch the dying runtime broke.
    let trace_file = p1.dir.join("runs").join("r1").join("trace.jsonl");
    while !std::fs::read_to_string(&trace_file)
        .is_ok_and(|t| t.contains("contract d1.b started while change 1's delta streams"))
    {
        assert!(Instant::now() < deadline, "the early dispatch never ended");
        std::thread::sleep(Duration::from_millis(5));
    }
    let r = record(&p1);
    assert!(r.contract("d1.b").is_some(), "the started contract is open");
    assert!(r.changes[0].streamed.is_some() && r.changes[0].stream_started);
    first.shutdown_background();
    let mut r = record(&p1);
    edit(&mut r);
    RunStore::new(p1.graph.clone()).save(&r).expect("save");
    wait_leases_expired(&p1);
    drop(p1);
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
}

/// A process killed while the delta streams leaves the started contract
/// behind. The resumed run cuts it, asks the delta again as one complete
/// call (one start per change across the restart), and adds the contract
/// fresh under a renewed worker id: it is neither started twice early nor
/// run under the cut worker's id.
#[test]
fn a_run_killed_while_its_delta_streams_cuts_the_leftover_and_renews_its_id() {
    let dir = tempfile::tempdir().expect("dir");
    killed_while_streaming(dir.path(), |_| {});

    // Second process: fresh providers over the same files.
    let second = runtime();
    let p2 = parts(dir.path());
    let planner2 = DeltaStreamer::new(vec![two_adds()], p2.stats.clone(), false);
    let report = second
        .block_on(async {
            bounded(
                Orchestrator::new(cfg(true), services(&p2, planner2.clone()))
                    .expect("orchestrator")
                    .with_permissions(decides())
                    .resume(RunId::new("r1")),
            )
            .await
        })
        .expect("resume");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(
        planner2.delta_calls.load(Ordering::SeqCst),
        1,
        "asked again once"
    );
    assert_eq!(
        planner2.streamed.load(Ordering::SeqCst),
        0,
        "one start per change: the re-ask is the complete call"
    );
    assert_eq!(*planner2.worker_before_end.lock().expect("lock"), [false]);
    assert_eq!(
        workers_on(&p2, "src/b.rs"),
        1,
        "one new worker on the contract"
    );
    let r = record(&p2);
    assert_eq!(r.changes[0].state, ChangeState::Applied);
    assert!(
        r.is_verified("d1.b") && r.is_verified("d1.c"),
        "{:?}",
        r.verified_contracts
    );
    assert_eq!(r.changes[0].stream_cut, ["d1.b"]);
    assert_eq!(r.changes[0].streamed, None);
    let kept = transcripts(&p2, "d1");
    let b: Vec<&String> = kept.iter().filter(|n| n.contains("b-r0")).collect();
    assert!(
        b.iter().any(|n| !n.contains("n1")) && b.iter().any(|n| n.contains("n1")),
        "the cut worker's transcript is kept and the new worker has its own: {kept:?}"
    );
    assert_eq!(rate(&p2), json!({"started": 1, "cut": 1}));
    let notes = stream_notes(&second.block_on(trace(&p2)));
    assert!(
        notes
            .iter()
            .any(|n| n.contains("was started before the restart, while change 1's delta streamed")),
        "{notes:?}"
    );
}

/// A change saved as ended unapplied (refused here) whose started contract is
/// still open: the state a move to refused or pending that skipped the cut
/// would leave. The resumed run makes no change step for it, and the loop's
/// own check cuts the contract, not counted, so it neither runs on nor waits
/// for an apply that never comes: the run ends.
#[test]
fn a_resumed_run_cuts_the_started_contract_of_a_change_that_ended_unapplied() {
    let dir = tempfile::tempdir().expect("dir");
    killed_while_streaming(dir.path(), |r| {
        r.changes[0].state = ChangeState::Refused {
            reason: "refused for the test".into(),
        };
    });
    let second = runtime();
    let p2 = parts(dir.path());
    let planner2 = DeltaStreamer::new(vec![two_adds()], p2.stats.clone(), false);
    let report = second
        .block_on(async {
            bounded(
                Orchestrator::new(cfg(true), services(&p2, planner2.clone()))
                    .expect("orchestrator")
                    .with_permissions(decides())
                    .resume(RunId::new("r1")),
            )
            .await
        })
        .expect("resume");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(planner2.delta_calls.load(Ordering::SeqCst), 0);
    assert_cut_record(&p2, "d1.b");
    assert_eq!(
        workers_on(&p2, "src/b.rs"),
        0,
        "the cut contract never ran again"
    );
    assert_eq!(rate(&p2), json!({"started": 1, "cut": 0}));
    let notes = stream_notes(&second.block_on(trace(&p2)));
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract d1.b was cut (its change ended without being applied)")),
        "{notes:?}"
    );
}

/// A re-ask that the started contract caused was saved with the words that it
/// runs. A restart cuts the contract, not counted (as the same cut in one
/// process is), and the saved words go: the planner is not told a cut
/// contract runs.
#[test]
fn a_restart_cut_after_a_reask_the_contract_caused_is_uncounted_and_drops_the_keep_words() {
    let dir = tempfile::tempdir().expect("dir");
    killed_while_streaming(dir.path(), |r| {
        let c = &mut r.changes[0];
        c.state = ChangeState::Received;
        c.stream_reasked = true;
        c.refusal = Some(
            "refused for the test\nThe added contract `b` is already running: keep it".to_owned(),
        );
    });
    let second = runtime();
    let p2 = parts(dir.path());
    let planner2 = DeltaStreamer::new(vec![two_adds()], p2.stats.clone(), false);
    let report = second
        .block_on(async {
            bounded(
                Orchestrator::new(cfg(true), services(&p2, planner2.clone()))
                    .expect("orchestrator")
                    .with_permissions(decides())
                    .resume(RunId::new("r1")),
            )
            .await
        })
        .expect("resume");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    // The re-ask adds `b` again, so it merges under a renewed id; the
    // started one is the cut.
    let r = record(&p2);
    assert!(
        r.coordination
            .closed
            .iter()
            .any(|c| c.contract == "d1.b" && c.closure == Closure::Superseded),
        "d1.b's first attempt is closed as superseded"
    );
    assert_eq!(r.changes[0].streamed, None);
    assert_eq!(r.changes[0].stream_cut, ["d1.b"]);
    assert_eq!(rate(&p2), json!({"started": 1, "cut": 0}));
    let prompts = planner2.prompts.lock().expect("lock");
    assert!(
        prompts.iter().any(|t| t.contains("refused for the test")),
        "the re-ask carries the refusal: {prompts:?}"
    );
    assert!(
        prompts.iter().all(|t| !t.contains("is already running")),
        "the keep words are gone: {prompts:?}"
    );
}

/// A delta refused twice cuts its started contract, counted: the planner's
/// answer did not stand, for a reason that is not the started contract's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_delta_refused_twice_cuts_its_started_contract_counted() {
    let refused = vec![add("b", "src/b.rs", &[]), add("c", "src/c.rs", &["nope"])];
    let o = reopened(vec![refused.clone(), refused], true).await;
    assert_started_early(&o.planner);
    assert_eq!(o.report.status, RunStatus::Stopped, "{:?}", o.report);
    assert_cut(&o.p, "d1.b");
    let r = record(&o.p);
    assert!(matches!(r.changes[0].state, ChangeState::Refused { .. }));
    assert_eq!(rate(&o.p), json!({"started": 1, "cut": 1}));
    assert_eq!(delta_rows(&o.p), 2);
}

/// With live changes, the planner time runs out between a refused answer and
/// its re-ask: the change is left pending, and the contract it started is
/// cut with it, not counted. Live, a pending change does not stop the run,
/// so without the cut the contract would run on, its merge would wait for an
/// apply that never comes, and the run would end blocked on it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_left_pending_by_the_planner_time_cuts_its_started_contract() {
    let dir = tempfile::tempdir().expect("dir");
    let p = parts(dir.path());
    let refused = vec![add("b", "src/b.rs", &[]), add("c", "src/c.rs", &["nope"])];
    let planner = DeltaStreamer::new(vec![refused, two_adds()], p.stats.clone(), false);
    // The planner's share of the run's time is 30% of 30 s, 9 s; the first
    // delta call takes longer, so the re-ask is held back. The run limit is
    // far past what the run needs, so a loaded machine cannot reach it first.
    *planner.linger.lock().expect("lock") = Duration::from_millis(9_500);
    let hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = kgraf_orchestrator::channel_port("box", Arc::new(|| {}));
    let mut c = cfg(true);
    c.live_changes = true;
    c.time_limit = Some(Duration::from_secs(30));
    let o = Orchestrator::new(c, services(&p, planner.clone()))
        .expect("orchestrator")
        .with_permissions(decides());
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    let open = || {
        RunStore::new(p.graph.clone())
            .load(&RunId::new("r1"))
            .ok()
            .flatten()
    };
    until("a is running", || {
        open().is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(
            kgraf_orchestrator::InboundKind::Change,
            "also make b and c",
            1,
        )
        .expect("send");
    until_long("the change is pending", || {
        open().is_some_and(|r| {
            r.changes
                .first()
                .is_some_and(|c| matches!(c.state, ChangeState::Pending { .. }))
        })
    })
    .await;
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_started_early(&planner);
    assert_cut(&p, "d1.b");
    let r = record(&p);
    assert!(
        matches!(&r.changes[0].state, ChangeState::Pending { reason } if reason.starts_with("the run's planner time is spent")),
        "{:?}",
        r.changes[0].state
    );
    assert!(r.is_verified("a"), "{:?}", r.verified_contracts);
    assert_eq!(delta_rows(&p), 1, "no re-ask was made");
    // `a`'s start while the first plan streamed, then `d1.b`'s, uncut.
    assert_eq!(rate(&p), json!({"started": 2, "cut": 0}));
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
}

/// A stop while the delta streams cuts the started contract, not counted:
/// no answer reached the record, and a resume asks again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_while_the_delta_streams_cuts_the_started_contract() {
    let dir = tempfile::tempdir().expect("dir");
    let p = parts(dir.path());
    let planner = DeltaStreamer::new(vec![two_adds()], p.stats.clone(), true);
    completed_run(&p, planner.clone()).await;
    let o = Orchestrator::new(cfg(true), services(&p, planner.clone()))
        .expect("orchestrator")
        .with_permissions(decides());
    let handle = o.handle();
    let run = tokio::spawn(o.reopen(
        RunId::new("r1"),
        ChangeInput::change("also make b and c", Received::now()),
    ));
    until_long("the early worker", || planner.worker_seen()).await;
    handle.stop().await;
    let report = bounded(run).await.expect("join").expect("reopen");
    assert_eq!(report.status, RunStatus::Stopped, "{report:?}");
    assert_cut(&p, "d1.b");
    let r = record(&p);
    assert!(r.changes[0].state.is_open(), "a resume asks again");
    assert_eq!(rate(&p), json!({"started": 1, "cut": 0}));
    let notes = stream_notes(&trace(&p).await);
    assert!(
        notes.iter().any(|n| n.contains(
            "contract d1.b was cut (the run was stopped during the change's planner call)"
        )),
        "{notes:?}"
    );
}

/// A delta call that fails after its first add started cuts that contract,
/// not counted, after the call's own budget hold is settled.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_delta_call_cuts_the_started_contract_and_settles_its_hold() {
    let o = reopened_with(vec![two_adds()], cfg(true), decides(), |_, planner| {
        planner.fail.store(true, Ordering::SeqCst);
    })
    .await;
    assert_started_early(&o.planner);
    assert_cut(&o.p, "d1.b");
    let r = record(&o.p);
    assert!(matches!(r.changes[0].state, ChangeState::Refused { .. }));
    assert_eq!(rate(&o.p), json!({"started": 1, "cut": 0}));
    assert_eq!(
        o.p.admission.budget().held(),
        kgraf_core::Money::ZERO,
        "every hold is returned"
    );
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract d1.b was cut (the change's planner call failed)")),
        "{notes:?}"
    );
}

/// The cut after a failed delta call can itself fail (here its trace
/// write): the delta call's budget hold was settled before it, so the
/// failure leaves no hold behind.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cut_that_fails_after_a_failed_delta_call_leaves_no_hold() {
    let fault = TraceFault::when(
        |e| matches!(e, TraceEvent::Notice { detail, .. } if detail.contains("contract d1.b was cut")),
    );
    let r = reopen_faulted(
        vec![two_adds()],
        cfg(true),
        decides(),
        Some(fault),
        |_, planner| {
            planner.fail.store(true, Ordering::SeqCst);
        },
    )
    .await;
    assert_started_early(&r.planner);
    assert!(r.result.is_err(), "the failed trace write ends the run");
    assert_eq!(
        r.p.admission.budget().held(),
        kgraf_core::Money::ZERO,
        "the delta call's hold is settled before the cut"
    );
}

/// An early dispatch that fails before any worker exists (here its lease
/// wait's trace write fails: another holder has `src/b.rs`) is undone and
/// closed as superseded, so the change's own copy of `d1.b` takes a renewed
/// worker id. Without the closure that copy would take the id the undo
/// marked as cut, its finish would be dropped, and the run would wait for
/// good.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_early_dispatch_that_fails_before_a_worker_lets_the_changes_copy_finish() {
    let armed = Arc::new(AtomicBool::new(true));
    let fired = armed.clone();
    let fault = TraceFault::when(move |e| {
        matches!(e, TraceEvent::Deferred { contract, .. } if contract == "d1.b")
            && armed.swap(false, Ordering::SeqCst)
    });
    let r = reopen_faulted(
        vec![two_adds()],
        cfg(true),
        decides(),
        Some(fault),
        |p, planner| {
            // No early worker: the rest of the delta follows at once.
            planner.expect_worker.store(false, Ordering::SeqCst);
            {
                let g = p.graph.lock().expect("lock");
                kgraf_graph::LeaseRegistry::new(&g)
                    .with_ttl_ms(600_000)
                    .acquire_all(
                        "other/x@1",
                        "other/x",
                        &["src/b.rs".to_owned()],
                        &[None],
                        now_ms(),
                    )
                    .expect("lease");
            }
            // The foreign lease is held until the early dispatch has
            // failed on it, whatever the machine's load, then released so
            // the change's own copy can run.
            let graph = p.graph.clone();
            let fired = fired.clone();
            tokio::spawn(async move {
                while fired.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                let g = graph.lock().expect("lock");
                kgraf_graph::LeaseRegistry::new(&g)
                    .release_all("other/x@1")
                    .expect("release");
            });
        },
    )
    .await;
    assert!(
        !fired.load(Ordering::SeqCst),
        "precondition: the early dispatch failed on the foreign lease"
    );
    let report = r.result.expect("reopen");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let rec = record(&r.p);
    assert!(
        rec.is_verified("d1.b") && rec.is_verified("d1.c"),
        "{:?}",
        rec.verified_contracts
    );
    assert_eq!(rec.changes[0].stream_cut, ["d1.b"]);
    assert!(
        rec.coordination
            .closed
            .iter()
            .any(|c| c.contract == "d1.b" && c.closure == Closure::Superseded)
    );
    let kept = transcripts(&r.p, "d1");
    assert!(
        kept.iter().any(|n| n.contains("b-r0n1")),
        "the change's copy has a renewed worker id: {kept:?}"
    );
    assert_eq!(
        rate(&r.p),
        json!({"started": 0, "cut": 0}),
        "a start that did not happen is not counted"
    );
}

/// The mode asks before a cutting change (Manual, the default) and the class
/// is known only from the whole answer: no worker starts early, the trace
/// says why, and the change is the complete call.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_mode_that_may_ask_starts_no_worker_before_the_answer() {
    let o = reopened_with(
        vec![two_adds()],
        cfg(true),
        Arc::new(PermissionControl::manual()),
        |_, _| {},
    )
    .await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.planner.streamed.load(Ordering::SeqCst), 0);
    assert_eq!(*o.planner.worker_before_end.lock().expect("lock"), [false]);
    let notes = stream_notes(&o.events);
    assert!(
        notes.iter().any(|n| n.contains("not used for change 1")
            && n.contains("the permission mode may ask before this change applies")),
        "{notes:?}"
    );
    assert!(!record(&o.p).changes[0].stream_started);
}

/// An add whose writes overlap an open contract's does not start early: a
/// live run's change adds `b`, which writes `a`'s file while `a` runs. The
/// trace says why; `b` is added by the change and runs after `a`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_add_overlapping_an_open_contracts_writes_does_not_start_early() {
    let dir = tempfile::tempdir().expect("dir");
    let p = parts(dir.path());
    let planner = DeltaStreamer::new(
        vec![vec![add("b", "src/a.rs", &[])]],
        p.stats.clone(),
        false,
    );
    planner.expect_worker.store(false, Ordering::SeqCst);
    let hold = p.hold_workers("make a WRITE src/a.rs");
    let (port, mut client) = kgraf_orchestrator::channel_port("box", Arc::new(|| {}));
    let mut c = cfg(true);
    c.live_changes = true;
    let o = Orchestrator::new(c, services(&p, planner.clone()))
        .expect("orchestrator")
        .with_permissions(decides());
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    let open = || {
        RunStore::new(p.graph.clone())
            .load(&RunId::new("r1"))
            .ok()
            .flatten()
    };
    until("a is running", || {
        open().is_some_and(|r| r.contract("a").is_some_and(|c| !c.workers.is_empty()))
    })
    .await;
    client
        .send(kgraf_orchestrator::InboundKind::Change, "also make b", 1)
        .expect("send");
    until_long("the change applied", || {
        open().is_some_and(|r| {
            r.changes
                .first()
                .is_some_and(|c| c.state == ChangeState::Applied)
        })
    })
    .await;
    hold.add_permits(16);
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(planner.streamed.load(Ordering::SeqCst), 1);
    let r = record(&p);
    assert!(!r.changes[0].stream_started, "nothing started early");
    assert!(r.is_verified("d1.b"), "{:?}", r.verified_contracts);
    let notes = stream_notes(&trace(&p).await);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract d1.b does not start early")),
        "{notes:?}"
    );
    assert_eq!(
        rate(&p),
        json!({"started": 1, "cut": 0}),
        "only `a`'s start while the first plan streamed"
    );
}

/// Plan review's Change re-plans a plan the user has not said yes to: its
/// delta starts no worker early, and the trace says why.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn plan_reviews_change_starts_no_worker_early() {
    let dir = tempfile::tempdir().expect("dir");
    let p = parts(dir.path());
    let planner = DeltaStreamer::new(vec![two_adds()], p.stats.clone(), false);
    let control = decides();
    control.set_plan_review(true, ModeSource::UserInterface);
    let o = Orchestrator::new(cfg(true), services(&p, planner.clone()))
        .expect("orchestrator")
        .with_permissions(control)
        .with_question_attendance(kgraf_orchestrator::QuestionAttendance::Box);
    let desk = o.review_desk();
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until_long("the plan is shown", || desk.pending_plan().is_some()).await;
    desk.answer_plan(kgraf_orchestrator::PlanAnswer::Change {
        note: "also make b and c".into(),
    })
    .expect("change");
    until_long("the changed plan is shown", || {
        desk.pending_plan().is_some_and(|v| v.items.len() == 3)
    })
    .await;
    desk.answer_plan(kgraf_orchestrator::PlanAnswer::Approve)
        .expect("approve");
    let report = bounded(run).await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(planner.streamed.load(Ordering::SeqCst), 0);
    let r = record(&p);
    assert!(!r.changes[0].stream_started);
    assert!(r.is_verified("d1.b"), "{:?}", r.verified_contracts);
    let notes = stream_notes(&trace(&p).await);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("not used for change 1")
                && n.contains("the plan is not accepted yet")),
        "{notes:?}"
    );
}

/// A refusal caused by the started contract itself (the answer adds `b`
/// twice) re-asks once, and the re-ask names the running contract with its
/// add as written, so the planner can keep it field for field. Kept, it runs
/// once and nothing is counted as cut.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reask_the_started_contract_caused_names_it_and_a_keep_holds_it() {
    let twice = vec![
        add("b", "src/b.rs", &[]),
        add("c", "src/c.rs", &[]),
        add("b", "src/b.rs", &[]),
    ];
    let o = reopened(vec![twice, two_adds()], true).await;
    assert_started_early(&o.planner);
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    let prompts = o.planner.prompts.lock().expect("lock").clone();
    assert_eq!(prompts.len(), 2, "one re-ask");
    assert!(
        prompts[1].contains("The added contract `b` is already running")
            && prompts[1].contains(r#""instruction":"make b WRITE src/b.rs""#),
        "the re-ask names the running contract and its add: {}",
        prompts[1]
    );
    let r = record(&o.p);
    assert!(r.is_verified("d1.b") && r.is_verified("d1.c"));
    assert!(r.changes[0].stream_cut.is_empty());
    assert_eq!(workers_on(&o.p, "src/b.rs"), 1, "kept: it ran once");
    assert_eq!(rate(&o.p), json!({"started": 1, "cut": 0}));
}

/// The same re-ask, answered without the started contract: it is cut, not
/// counted against the planner route, since the early-start gate could not
/// see the later add that caused the refusal.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cut_after_a_reask_the_started_contract_caused_is_not_counted() {
    let twice = vec![
        add("b", "src/b.rs", &[]),
        add("c", "src/c.rs", &[]),
        add("b", "src/b.rs", &[]),
    ];
    let o = reopened(vec![twice, vec![add("c", "src/c.rs", &[])]], true).await;
    assert_started_early(&o.planner);
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_cut(&o.p, "d1.b");
    assert!(record(&o.p).changes[0].stream_reasked);
    assert_eq!(rate(&o.p), json!({"started": 1, "cut": 0}));
}

/// The started add keeps its place among the change's adds: an add before it
/// that could not start early (it depends on `a`) stays first, as on the off
/// path.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_started_add_keeps_its_place_in_the_answer() {
    let adds = vec![add("x", "src/x.rs", &["a"]), add("b", "src/b.rs", &[])];
    let both_first = |_: &Parts, planner: &DeltaStreamer| {
        planner.head_adds.store(2, Ordering::SeqCst);
    };
    let on = reopened_with(vec![adds.clone()], cfg(true), decides(), both_first).await;
    let off = reopened(vec![adds], false).await;
    assert_started_early(&on.planner);
    assert_eq!(on.report.status, RunStatus::Completed, "{:?}", on.report);
    assert!(record(&on.p).changes[0].stream_started, "b started early");
    let added = |o: &Out| {
        record(&o.p).changes[0]
            .applied
            .as_ref()
            .map(|a| a.added.clone())
            .unwrap_or_default()
    };
    assert_eq!(added(&on), ["d1.x", "d1.b"]);
    assert_eq!(added(&on), added(&off));
}

/// The gate's "not used" notice is written by every change whose gate fails
/// while streaming is on; its failed trace write does not fail the change,
/// which makes the complete call as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_write_of_the_gates_notice_does_not_fail_the_change() {
    let fault = TraceFault::when(
        |e| matches!(e, TraceEvent::Notice { detail, .. } if detail.contains("not used for change")),
    );
    let r = reopen_faulted(
        vec![two_adds()],
        cfg(true),
        Arc::new(PermissionControl::manual()),
        Some(fault),
        |_, _| {},
    )
    .await;
    let report = r.result.expect("the change goes on");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let rec = record(&r.p);
    assert_eq!(rec.changes[0].state, ChangeState::Applied);
    assert!(rec.is_verified("d1.b") && rec.is_verified("d1.c"));
}
