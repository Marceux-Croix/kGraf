//! First-plan streaming (decision 0100, section 6), through the real loop.
//!
//! The planner is a fake provider that streams its plan in pieces and holds
//! the rest of the plan until a worker's first request has been seen. With
//! plan streaming on, that request comes while the plan is still streaming;
//! with it off, the hold times out and the request comes after the plan.
//! Every test asserts an effect (what ran, in which order, what the record
//! and the trace say), never a stored setting.

mod support;

use kgraf_core::{Protocol, RunId, TokenUsage};
use kgraf_orchestrator::{
    DirWorkspaces, ModelCaller, ModelDecomposer, OpenContract, Orchestrator, OrchestratorConfig,
    PrepareFailure, RunReport, RunStatus, Services, TraceEvent, TraceFault, TraceLog, Workspaces,
};
use kgraf_provider::{
    CallToken, Capabilities, Content, Provider, ProviderError, Request, Response, StopReason,
    StreamEvent, Streaming,
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use support::*;

const WINDOW: u64 = 200_000;
/// How long the planner holds the rest of its plan for a worker request.
const HOLD: Duration = Duration::from_millis(1_500);

/// A planner that streams its answer. Call `n` answers with `plans[n]` (the
/// last repeats). The first call holds everything after its first contract
/// until a worker request has arrived, or [`HOLD`] has passed.
struct StreamingPlanner {
    plans: Vec<Vec<Value>>,
    stats: Arc<Stats>,
    /// After the first contract and the worker request, never send the rest:
    /// the process is killed with the plan unfinished.
    forever: bool,
    calls: AtomicUsize,
    streamed: AtomicUsize,
    buffered: AtomicUsize,
    /// Per call: whether a worker request had arrived when the answer's last
    /// byte was delivered.
    worker_before_end: Mutex<Vec<bool>>,
    /// The instant of each call's last byte.
    last_byte: Mutex<Vec<Instant>>,
    /// The call (by index) that never answers: the process is killed there.
    hang_at: AtomicUsize,
    /// Turns of the first call's wait for a worker request, which run only
    /// while the call is being read.
    hold_ticks: AtomicUsize,
    /// Run when the first call starts, before its first byte.
    before_stream: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// Run when the first call's wait for a worker request ends.
    on_held: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl StreamingPlanner {
    fn new(plans: Vec<Vec<Value>>, stats: Arc<Stats>) -> Arc<Self> {
        Self::build(plans, stats, false)
    }

    fn build(plans: Vec<Vec<Value>>, stats: Arc<Stats>, forever: bool) -> Arc<Self> {
        Arc::new(Self {
            plans,
            stats,
            forever,
            calls: AtomicUsize::new(0),
            streamed: AtomicUsize::new(0),
            buffered: AtomicUsize::new(0),
            worker_before_end: Mutex::new(Vec::new()),
            last_byte: Mutex::new(Vec::new()),
            hang_at: AtomicUsize::new(usize::MAX),
            hold_ticks: AtomicUsize::new(0),
            before_stream: Mutex::new(None),
            on_held: Mutex::new(None),
        })
    }

    fn contracts(&self, n: usize) -> &[Value] {
        &self.plans[n.min(self.plans.len() - 1)]
    }

    /// The answer in two pieces: the opening and the first contract, then the rest.
    fn pieces(&self, n: usize) -> (String, String) {
        let items: Vec<String> = self.contracts(n).iter().map(Value::to_string).collect();
        let head = format!(r#"{{"contracts":[{}"#, items[0]);
        let rest: String = items[1..].iter().map(|i| format!(",{i}")).collect();
        (head, format!("{rest}]}}"))
    }

    fn worker_seen(&self) -> bool {
        !self.stats.first_requests.lock().expect("lock").is_empty()
    }

    fn end_of_answer(&self) {
        self.worker_before_end
            .lock()
            .expect("lock")
            .push(self.worker_seen());
        self.last_byte.lock().expect("lock").push(Instant::now());
    }

    fn response(
        &self,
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

#[async_trait::async_trait]
impl Provider for StreamingPlanner {
    fn adapter(&self) -> &'static str {
        "fake-stream-plan"
    }

    fn protocol(&self) -> Protocol {
        Protocol::Additive
    }

    async fn complete(
        &self,
        request: &Request,
        token: &CallToken,
    ) -> Result<Response, ProviderError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        self.buffered.fetch_add(1, Ordering::SeqCst);
        if self.hang_at.load(Ordering::SeqCst) == n {
            std::future::pending::<()>().await;
        }
        let (head, rest) = self.pieces(n);
        self.end_of_answer();
        self.response(request, token, format!("{head}{rest}"))
    }

    fn capabilities(&self) -> Capabilities<'_> {
        Capabilities::none().with_streaming(self)
    }
}

#[async_trait::async_trait]
impl Streaming for StreamingPlanner {
    async fn stream(
        &self,
        request: &Request,
        token: &CallToken,
        sink: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<Response, ProviderError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        self.streamed.fetch_add(1, Ordering::SeqCst);
        if self.hang_at.load(Ordering::SeqCst) == n {
            std::future::pending::<()>().await;
        }
        if n == 0
            && let Some(f) = self.before_stream.lock().expect("lock").as_ref()
        {
            f();
        }
        let (head, rest) = self.pieces(n);
        let mut text = String::new();
        let head_parts = head
            .as_bytes()
            .chunks(9)
            .map(<[u8]>::to_vec)
            .collect::<Vec<_>>();
        let rest_parts = rest
            .as_bytes()
            .chunks(9)
            .map(<[u8]>::to_vec)
            .collect::<Vec<_>>();
        for part in head_parts {
            let part = String::from_utf8_lossy(&part).into_owned();
            text.push_str(&part);
            sink(StreamEvent::Delta {
                content: Content::text(part),
            });
            tokio::task::yield_now().await;
        }
        if n == 0 {
            let until = Instant::now() + HOLD;
            while !self.worker_seen() && Instant::now() < until {
                self.hold_ticks.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            if let Some(f) = self.on_held.lock().expect("lock").as_ref() {
                f();
            }
            if self.forever {
                std::future::pending::<()>().await;
            }
        }
        for part in rest_parts {
            let part = String::from_utf8_lossy(&part).into_owned();
            text.push_str(&part);
            sink(StreamEvent::Delta {
                content: Content::text(part),
            });
            tokio::task::yield_now().await;
        }
        self.end_of_answer();
        self.response(request, token, text)
    }
}

struct Out {
    report: RunReport,
    events: Vec<TraceEvent>,
    planner: Arc<StreamingPlanner>,
    p: Parts,
    ws: Arc<Ws>,
    _dir: tempfile::TempDir,
}

async fn trace(dir: &std::path::Path) -> Vec<TraceEvent> {
    TraceLog::open(&dir.join("runs").join("r1").join("trace.jsonl"))
        .await
        .expect("trace")
        .load()
        .await
        .expect("load")
}

/// A config with plan streaming `on`, on a planner route whose streamed
/// exchange is recorded (the host sets both from the route).
fn streaming(on: bool) -> OrchestratorConfig {
    let mut c = config();
    c.plan_streaming = on;
    c.plan_stream_route = "anthropic".into();
    c.plan_stream_route_recorded = true;
    c
}

/// Plain directories for worktrees that record every prepare and release, and
/// may name a repository root for the plan to be checked against.
struct Ws {
    dirs: DirWorkspaces,
    root: Option<PathBuf>,
    prepared: Mutex<Vec<PathBuf>>,
    released: Mutex<Vec<(PathBuf, bool)>>,
    /// How long the first prepare takes.
    first_prepare_delay: Duration,
}

impl Ws {
    fn new(base: PathBuf, root: Option<PathBuf>, first_prepare_delay: Duration) -> Arc<Self> {
        Arc::new(Self {
            dirs: DirWorkspaces { base },
            root,
            prepared: Mutex::new(Vec::new()),
            released: Mutex::new(Vec::new()),
            first_prepare_delay,
        })
    }

    /// Worktrees released with `keep` false (discarded), in order.
    fn discarded(&self) -> Vec<PathBuf> {
        self.released
            .lock()
            .expect("lock")
            .iter()
            .filter(|(_, keep)| !keep)
            .map(|(p, _)| p.clone())
            .collect()
    }
}

#[async_trait::async_trait]
impl Workspaces for Ws {
    async fn prepare(
        &self,
        contract: &OpenContract,
        worker: &kgraf_core::AgentId,
    ) -> Result<PathBuf, PrepareFailure> {
        let first = self.prepared.lock().expect("lock").is_empty();
        if first {
            tokio::time::sleep(self.first_prepare_delay).await;
        }
        let path = self.dirs.prepare(contract, worker).await?;
        self.prepared.lock().expect("lock").push(path.clone());
        Ok(path)
    }

    async fn release(&self, workspace: &Path, keep: bool) {
        self.released
            .lock()
            .expect("lock")
            .push((workspace.to_path_buf(), keep));
    }

    fn repo_root(&self) -> Option<PathBuf> {
        self.root.clone()
    }
}

/// One contract as the planner writes it.
fn contract(id: &str, text: &str, path: &str, deps: &[&str]) -> Value {
    let plan: Value =
        serde_json::from_str(&plan_json(&[c(id, text, path, deps)])).expect("plan json");
    plan["contracts"][0].clone()
}

async fn run(
    plans: Vec<Vec<Value>>,
    cfg: OrchestratorConfig,
    setup: impl FnOnce(&Parts, &mut Services),
) -> Out {
    run_with(plans, cfg, "make the files", &[], Duration::ZERO, setup).await
}

/// [`run`] over a repository holding `files` (the plan is checked against
/// it), for `instruction`; the first worktree takes `first_prepare` to make.
async fn run_with(
    plans: Vec<Vec<Value>>,
    cfg: OrchestratorConfig,
    instruction: &str,
    files: &[(&str, &str)],
    first_prepare: Duration,
    setup: impl FnOnce(&Parts, &mut Services),
) -> Out {
    run_faulted(plans, cfg, instruction, files, first_prepare, None, setup).await
}

/// [`run_with`], with a trace write that fails on demand when `fault` is set.
async fn run_faulted(
    plans: Vec<Vec<Value>>,
    cfg: OrchestratorConfig,
    instruction: &str,
    files: &[(&str, &str)],
    first_prepare: Duration,
    fault: Option<TraceFault>,
    setup: impl FnOnce(&Parts, &mut Services),
) -> Out {
    let dir = tempfile::tempdir().expect("dir");
    for (rel, text) in files {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    }
    let p = Parts::open(
        dir.path(),
        |_| String::new(),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    if !files.is_empty() {
        kgraf_graph::Indexer::new(&p.graph.lock().expect("graph"))
            .index()
            .expect("index");
    }
    let planner = StreamingPlanner::new(plans, p.stats.clone());
    let mut services = p.services(WINDOW);
    services.decomposer = Arc::new(ModelDecomposer(ModelCaller {
        reasoning: Default::default(),
        provider: planner.clone(),
        ledger: p.ledger.clone(),
        model: PLAN_MODEL.into(),
        max_output_tokens: 2_000,
        agent: "orchestrator:r1".into(),
        task: "r1".into(),
    }));
    let ws = Ws::new(
        p.dir.join("worktrees"),
        (!files.is_empty()).then(|| dir.path().to_path_buf()),
        first_prepare,
    );
    services.workspaces = ws.clone();
    setup(&p, &mut services);
    let mut orchestrator = Orchestrator::new(cfg, services).expect("orchestrator");
    if let Some(fault) = fault {
        orchestrator = orchestrator.with_trace_fault(fault);
    }
    let report = tokio::time::timeout(
        Duration::from_secs(90),
        orchestrator.start(RunId::new("r1"), instruction.into()),
    )
    .await
    .expect("finished within 90 s")
    .expect("run");
    let events = trace(dir.path()).await;
    Out {
        report,
        events,
        planner,
        p,
        ws,
        _dir: dir,
    }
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

fn index_of(events: &[TraceEvent], f: impl Fn(&TraceEvent) -> bool) -> Option<usize> {
    events.iter().position(f)
}

fn rate(o: &Out) -> Value {
    let g = o.p.graph.lock().expect("lock");
    let text = g
        .meta(&format!("plan_stream/{PLAN_MODEL}"))
        .expect("meta")
        .unwrap_or_else(|| "null".into());
    serde_json::from_str(&text).expect("json")
}

/// How many workers started on the contract whose instruction names `path`.
fn workers_on(o: &Out, path: &str) -> usize {
    o.p.stats
        .openings
        .lock()
        .expect("lock")
        .iter()
        .filter(|t| t.contains(&format!("WRITE {path}")))
        .count()
}

/// Every ledger row of contract `id`'s workers is settled, none left open.
///
/// A row is settled as counted (the call answered), cancelled (cut while out,
/// with what it used), or failed with no usage: the cut reached the worker
/// after it opened its next round's row and before the request left, and the
/// runtime settles that row as a known zero. Which of these the cut worker's
/// last row gets depends on where the cut lands, so each is accepted.
fn assert_rows_settled(o: &Out, id: &str) {
    let rows =
        o.p.ledger
            .calls_under_task(&format!("r1/{id}"), None)
            .expect("rows");
    assert!(!rows.is_empty(), "contract {id} made calls");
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

fn two() -> Vec<Value> {
    vec![
        contract("c1", "make a", "src/a.rs", &[]),
        contract("c2", "make b", "src/b.rs", &["c1"]),
    ]
}

/// Acceptance 1: with the conditions met, the first contract's worker request
/// leaves before the plan's last byte, and the plan then runs to its end.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_first_contracts_worker_request_precedes_the_plans_last_byte() {
    let o = run(vec![two()], streaming(true), |_, _| {}).await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.report.verified, ["c1", "c2"]);
    assert_eq!(o.planner.streamed.load(Ordering::SeqCst), 1);
    assert_eq!(
        *o.planner.worker_before_end.lock().expect("lock"),
        [true],
        "the worker's first request was out before the plan ended"
    );
    let first_request = o.p.stats.first_requests.lock().expect("lock")[0];
    assert!(first_request < o.planner.last_byte.lock().expect("lock")[0]);
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract c1 started while the plan streams")),
        "{notes:?}"
    );
    assert_eq!(rate(&o), serde_json::json!({"started": 1, "cut": 0}));
}

/// The control: the same plan with plan streaming off starts no worker before
/// the plan ends, and the planner is called whole.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_plan_streaming_off_no_worker_starts_before_the_plan_ends() {
    let o = run(vec![two()], streaming(false), |_, _| {}).await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.report.verified, ["c1", "c2"]);
    assert_eq!(o.planner.streamed.load(Ordering::SeqCst), 0);
    assert_eq!(o.planner.buffered.load(Ordering::SeqCst), 1);
    assert_eq!(*o.planner.worker_before_end.lock().expect("lock"), [false]);
    assert!(stream_notes(&o.events).is_empty());
}

/// Acceptance 1, the unmet side: each unmet condition keeps the worker back
/// and the trace says why.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unmet_condition_keeps_that_contract_back_and_is_logged() {
    // The first contract depends on a later one: not independent. The next
    // one is, and is the one that starts.
    let plan = vec![
        contract("c1", "make a", "src/a.rs", &["c2"]),
        contract("c2", "make b", "src/b.rs", &[]),
        contract("c3", "make c", "src/c.rs", &["c1"]),
    ];
    let o = run(vec![plan], streaming(true), |_, _| {}).await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract c1 does not start early") && n.contains("depends on c2")),
        "{notes:?}"
    );
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract c2 started while the plan streams")),
        "{notes:?}"
    );
    assert_eq!(o.report.verified.len(), 3);
}

/// An earlier contract that writes the same file keeps a later one back.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_contract_whose_files_an_earlier_one_writes_does_not_start_early() {
    let plan = vec![
        contract("c1", "make a", "src/a.rs", &["c3"]),
        contract("c2", "make b", "src/a.rs", &[]),
        contract("c3", "make c", "src/c.rs", &[]),
    ];
    let o = run(vec![plan], streaming(true), |_, _| {}).await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract c2 does not start early")
                && n.contains("earlier contract also writes src/a.rs")),
        "{notes:?}"
    );
}

/// Acceptance 3: with plan review on, no worker starts before the plan is
/// shown, and the reason is logged.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn plan_review_turns_streaming_off() {
    let dir = tempfile::tempdir().expect("dir");
    let p = Parts::open(
        dir.path(),
        |_| String::new(),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let planner = StreamingPlanner::new(vec![two()], p.stats.clone());
    let mut services = p.services(WINDOW);
    services.decomposer = Arc::new(ModelDecomposer(ModelCaller {
        reasoning: Default::default(),
        provider: planner.clone(),
        ledger: p.ledger.clone(),
        model: PLAN_MODEL.into(),
        max_output_tokens: 2_000,
        agent: "orchestrator:r1".into(),
        task: "r1".into(),
    }));
    let control = Arc::new(kgraf_tools::PermissionControl::manual());
    control.set_plan_review(true, kgraf_tools::ModeSource::UserInterface);
    let mut cfg = streaming(true);
    cfg.approve_plan = true;
    let report = Orchestrator::new(cfg, services)
        .expect("orchestrator")
        .with_permissions(control)
        .start(RunId::new("r1"), "make the files".into())
        .await
        .expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(*planner.worker_before_end.lock().expect("lock"), [false]);
    assert_eq!(planner.streamed.load(Ordering::SeqCst), 0);
    let notes = stream_notes(&trace(dir.path()).await);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("plan review shows the plan first")),
        "{notes:?}"
    );
}

/// Acceptance 2, re-asked plan: the plan is refused (an unknown dependency),
/// asked again, and the new plan holds the started contract unchanged: it
/// stays, and nothing is cut.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reasked_plan_that_holds_the_started_contract_unchanged_keeps_it() {
    let refused = vec![
        contract("c1", "make a", "src/a.rs", &[]),
        contract("c2", "make b", "src/b.rs", &["nope"]),
    ];
    let o = run(vec![refused, two()], streaming(true), |_, _| {}).await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.report.verified, ["c1", "c2"]);
    assert_eq!(o.planner.calls.load(Ordering::SeqCst), 2, "one re-ask");
    let notes = stream_notes(&o.events);
    assert!(
        !notes.iter().any(|n| n.contains("was cut")),
        "kept, not cut: {notes:?}"
    );
    assert_eq!(rate(&o), serde_json::json!({"started": 1, "cut": 0}));
    // Kept means run once: one worker and one worktree for c1, no second
    // dispatch and so no second charge, and nothing discarded.
    assert_eq!(workers_on(&o, "src/a.rs"), 1, "c1 ran once");
    assert_eq!(o.ws.prepared.lock().expect("lock").len(), 2, "c1 and c2");
    let rows = o.p.ledger.calls_under_task("r1/c1", None).expect("rows");
    assert_eq!(
        rows.iter()
            .map(|r| &r.agent_id)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        1,
        "one worker paid for c1"
    );
    assert_rows_settled(&o, "c1");
}

/// Acceptance 2, re-asked plan: the new plan changes the started contract, so
/// it is cut and counted, and the changed contract runs from the plan.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reasked_plan_that_changes_the_started_contract_cuts_and_counts_it() {
    let refused = vec![
        contract("c1", "make a", "src/a.rs", &[]),
        contract("c2", "make b", "src/b.rs", &["nope"]),
    ];
    let changed = vec![
        contract("c1", "make a differently", "src/a.rs", &[]),
        contract("c2", "make b", "src/b.rs", &["c1"]),
    ];
    let o = run(vec![refused, changed], streaming(true), |_, _| {}).await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.report.verified, ["c1", "c2"]);
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract c1 was cut (the plan changed it)")),
        "{notes:?}"
    );
    assert!(
        o.report.notices.iter().any(|n| n.contains("was cut")),
        "{:?}",
        o.report.notices
    );
    assert_eq!(rate(&o), serde_json::json!({"started": 1, "cut": 1}));
    // The cut worker's worktree was discarded and its ledger rows settled;
    // the changed contract ran in a worktree of its own.
    let cut_worktree = o.ws.prepared.lock().expect("lock")[0].clone();
    assert!(
        o.ws.discarded().contains(&cut_worktree),
        "the cut worker's worktree is released for discard"
    );
    assert_eq!(
        workers_on(&o, "src/a.rs"),
        2,
        "the cut worker, then the new one"
    );
    assert_rows_settled(&o, "c1");
    // The new worker took a new id, so the cut worker's transcript, the
    // record of what it was paid to do, is kept.
    let workers = o._dir.path().join("runs").join("r1").join("workers");
    assert!(
        workers.join("r1-c1-r0-a0.jsonl").exists(),
        "the cut worker's transcript is kept"
    );
    assert!(workers.join("r1-c1-r0n1-a0.jsonl").exists());
}

/// Acceptance 2, overlap: two contracts that write one file and are checked by
/// one test are merged, not re-asked; the started one is cut when they merge.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_overlap_the_plan_refuses_cuts_the_started_contract_without_a_reask() {
    let plan = vec![
        contract("c1", "make a", "src/a.rs", &[]),
        contract("c2", "make b", "src/a.rs", &[]),
    ];
    let o = run(vec![plan], streaming(true), |p, _| {
        *p.verifier.plan_scope.lock().expect("lock") = Some(vec!["tests/t.rs".into()]);
    })
    .await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.planner.calls.load(Ordering::SeqCst), 1, "no re-ask");
    assert_eq!(o.report.verified, ["c1"], "merged into one contract");
    let notes = stream_notes(&o.events);
    assert!(
        notes.iter().any(|n| n.contains("contract c1 was cut")),
        "{notes:?}"
    );
    assert_eq!(rate(&o), serde_json::json!({"started": 1, "cut": 1}));
    let cut_worktree = o.ws.prepared.lock().expect("lock")[0].clone();
    assert!(
        o.ws.discarded().contains(&cut_worktree),
        "the cut worker's worktree is released for discard"
    );
    assert_rows_settled(&o, "c1");
}

/// Acceptance 2, lease: a later contract that claims the started contract's
/// file waits for its lease: their worker requests never overlap.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_later_contract_claiming_the_started_files_waits_on_the_lease() {
    let plan = vec![
        contract("c1", "first", "src/a.rs", &[]),
        contract("c2", "second", "src/a.rs", &[]),
    ];
    let o = run(vec![plan], streaming(true), |p, _| {
        // Slow workers, so an overlap would show.
        p.alpha.set_content("done");
    })
    .await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.report.verified.len(), 2);
    assert!(
        !o.p.stats.overlapped("first WRITE", "second WRITE"),
        "the lease kept the two workers apart"
    );
}

/// Acceptance 2, merge: nothing of the started contract is verified or merged
/// before the whole plan is accepted.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_started_contract_merges_only_after_the_plan_is_accepted() {
    let o = run(vec![two()], streaming(true), |_, _| {}).await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    let accepted = index_of(&o.events, |e| matches!(e, TraceEvent::PlanAccepted { .. }))
        .expect("plan accepted");
    let landed = index_of(
        &o.events,
        |e| matches!(e, TraceEvent::Verdict { contract, passed: true, .. } if contract == "c1"),
    )
    .expect("c1 verified");
    assert!(accepted < landed, "{accepted} < {landed}");
    // The worker had finished its first request long before the plan ended
    // (the planner held the plan for it), so the order is the loop's, not luck.
    assert!(o.planner.worker_before_end.lock().expect("lock")[0]);
}

/// Acceptance 2, collapse: a chain whose head is the started contract is never
/// absorbed: the head runs as it started and its successors collapse among
/// themselves.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn chain_collapse_never_absorbs_the_started_contract() {
    let plan = vec![
        contract("a", "make a", "src/a.rs", &[]),
        contract("b", "make b", "src/b.rs", &["a"]),
        contract("d", "make d", "src/d.rs", &["b"]),
    ];
    let o = run(vec![plan], streaming(true), |_, services| {
        services.routes.truncate(1);
    })
    .await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    let collapsed: Vec<Vec<String>> = o
        .events
        .iter()
        .filter_map(|e| match e {
            TraceEvent::ChainCollapsed { merged, .. } => Some(merged.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(collapsed, [vec!["b".to_owned(), "d".to_owned()]]);
    assert_eq!(o.report.verified, ["a", "b"]);
    assert_eq!(rate(&o), serde_json::json!({"started": 1, "cut": 0}));
    // The control: with streaming off, the whole chain is one contract.
    let off = run(
        vec![vec![
            contract("a", "make a", "src/a.rs", &[]),
            contract("b", "make b", "src/b.rs", &["a"]),
            contract("d", "make d", "src/d.rs", &["b"]),
        ]],
        streaming(false),
        |_, services| services.routes.truncate(1),
    )
    .await;
    assert_eq!(off.report.verified, ["a"]);
}

/// The route's cut rate: past one in four, the route plans as before and says
/// why.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_route_whose_cut_rate_passes_one_in_four_does_not_stream() {
    let o = run(vec![two()], streaming(true), |p, _| {
        let g = p.graph.lock().expect("lock");
        g.set_meta(
            &format!("plan_stream/{PLAN_MODEL}"),
            r#"{"started":8,"cut":3}"#,
        )
        .expect("meta");
    })
    .await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.planner.streamed.load(Ordering::SeqCst), 0);
    assert_eq!(*o.planner.worker_before_end.lock().expect("lock"), [false]);
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("3 of 8 streamed contracts") && n.contains("more than one in 4")),
        "{notes:?}"
    );
}

/// Acceptance 2, sizing: the started contract is not pre-split, and the split
/// of another contract (whose children carry local ids that can repeat the
/// started contract's) does not cut it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_split_of_another_contract_does_not_cut_the_started_one() {
    // 150,000 characters is about 50,000 tokens, over a 40,000-token target.
    let huge = format!("huge {}", "x ".repeat(75_000));
    let plan = vec![
        contract("c1", "make a", "src/a.rs", &[]),
        contract("h", &huge, "src/h.rs", &[]),
    ];
    // The split's children: local ids, one of them the started contract's.
    let children = vec![
        contract("c1", "part one", "src/h1.rs", &[]),
        contract("c2", "part two", "src/h2.rs", &["c1"]),
    ];
    let o = run(vec![plan, children], streaming(true), |_, _| {}).await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(
        o.planner.calls.load(Ordering::SeqCst),
        2,
        "the plan, then one split"
    );
    assert_eq!(o.report.verified, ["c1", "h.c1", "h.c2"]);
    let notes = stream_notes(&o.events);
    assert!(!notes.iter().any(|n| n.contains("was cut")), "{notes:?}");
    assert_eq!(rate(&o), serde_json::json!({"started": 1, "cut": 0}));
}

/// A process killed while the plan streams leaves the started contract's
/// worker and record behind. The resumed run cuts it, plans again, and
/// finishes the plan with nothing run twice or left over. Its new plan, with
/// streaming still on, starts no second contract early: one start per plan
/// holds across the restart.
#[test]
fn a_run_killed_while_its_plan_streams_cuts_the_leftover_and_plans_again() {
    let dir = tempfile::tempdir().expect("dir");
    let runtime = || {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime")
    };
    let cfg = || {
        let mut c = streaming(true);
        c.lease_ttl_ms = 300;
        c
    };
    let decomposer = |p: &Parts, planner: Arc<StreamingPlanner>| {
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
    };

    // First process: the first contract's worker is out, the plan never ends.
    let first = runtime();
    let p1 = Parts::open_with(
        dir.path(),
        |_| String::new(),
        |_| SERVES.into(),
        Duration::from_millis(5),
        true,
    );
    let planner1 = StreamingPlanner::build(vec![two()], p1.stats.clone(), true);
    let o = Orchestrator::new(cfg(), decomposer(&p1, planner1.clone())).expect("orchestrator");
    first.spawn(o.start(RunId::new("r1"), "make the files".into()));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !(planner1.worker_seen() && planner1.streamed.load(Ordering::SeqCst) == 1) {
        assert!(Instant::now() < deadline, "no early worker before the kill");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Let the dispatch finish saving the started contract.
    std::thread::sleep(Duration::from_millis(300));
    let record = kgraf_orchestrator::RunStore::new(p1.graph.clone())
        .load(&RunId::new("r1"))
        .expect("load")
        .expect("record");
    assert!(!record.planned);
    assert_eq!(record.open_contracts.len(), 1, "the started contract");
    first.shutdown_background();
    drop(p1);
    std::thread::sleep(Duration::from_millis(450));

    // Second process: fresh providers over the same files.
    let second = runtime();
    let p2 = Parts::open_with(
        dir.path(),
        |_| String::new(),
        |_| SERVES.into(),
        Duration::from_millis(5),
        true,
    );
    let planner2 = StreamingPlanner::new(vec![two()], p2.stats.clone());
    let report = second
        .block_on(async {
            Orchestrator::new(cfg(), decomposer(&p2, planner2.clone()))
                .expect("orchestrator")
                .resume(RunId::new("r1"))
                .await
        })
        .expect("resume");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(report.verified, ["c1", "c2"]);
    assert_eq!(planner2.calls.load(Ordering::SeqCst), 1, "planned again");
    assert_eq!(planner2.streamed.load(Ordering::SeqCst), 1, "streamed");
    assert_eq!(
        *planner2.worker_before_end.lock().expect("lock"),
        [false],
        "no worker started before the new plan ended"
    );
    {
        let g = p2.graph.lock().expect("lock");
        let text = g
            .meta(&format!("plan_stream/{PLAN_MODEL}"))
            .expect("meta")
            .unwrap_or_else(|| "null".into());
        assert_eq!(
            serde_json::from_str::<Value>(&text).expect("json"),
            serde_json::json!({"started": 1, "cut": 1}),
            "one start for the plan, cut at the restart"
        );
    }
    let events = second.block_on(trace(dir.path()));
    let notes = stream_notes(&events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("was started before the restart")),
        "{notes:?}"
    );
}

/// A call that does not stream reads nothing of the route's stored cut rate,
/// so a damaged record cannot fail it: with the setting off, and on a route
/// with no recorded streamed exchange, the plan is made as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_damaged_rate_record_does_not_fail_a_call_that_does_not_stream() {
    let mut unrecorded = streaming(true);
    unrecorded.plan_stream_route_recorded = false;
    for cfg in [streaming(false), unrecorded] {
        let o = run(vec![two()], cfg, |p, _| {
            p.graph
                .lock()
                .expect("lock")
                .set_meta(&format!("plan_stream/{PLAN_MODEL}"), "not json")
                .expect("meta");
        })
        .await;
        assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
        assert_eq!(o.report.verified, ["c1", "c2"]);
        assert_eq!(o.planner.streamed.load(Ordering::SeqCst), 0);
    }
}

/// A route with no recorded live streamed exchange gets the complete call,
/// whatever the setting says, and the trace names the reason. The default in
/// the app is on, so this is what keeps it safe on a route nobody has run
/// streamed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_route_without_a_recorded_streamed_exchange_gets_the_complete_call() {
    let mut cfg = streaming(true);
    cfg.plan_stream_route = "deepseek".into();
    cfg.plan_stream_route_recorded = false;
    let o = run(vec![two()], cfg, |_, _| {}).await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.report.verified, ["c1", "c2"]);
    assert_eq!(o.planner.streamed.load(Ordering::SeqCst), 0, "not streamed");
    assert_eq!(
        o.planner.buffered.load(Ordering::SeqCst),
        1,
        "one complete call"
    );
    assert_eq!(*o.planner.worker_before_end.lock().expect("lock"), [false]);
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("route `deepseek` has no recorded live streamed exchange")),
        "{notes:?}"
    );
    assert_eq!(
        rate(&o),
        serde_json::Value::Null,
        "nothing started, nothing counted"
    );
}

/// A contract the plan's own rules refuse does not start early; the plan is
/// asked again, and the early start waits for a contract the plan would keep.
async fn a_refused_first_contract_does_not_start(
    cfg: OrchestratorConfig,
    bad: Value,
    reason_has: &str,
) {
    let refused = vec![bad, contract("c2", "make b", "src/b.rs", &[])];
    let fixed = vec![
        contract("c1", "make a", "src/a.rs", &[]),
        contract("c2", "make b", "src/b.rs", &[]),
    ];
    let o = run(vec![refused, fixed], cfg, |_, _| {}).await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    let mut verified = o.report.verified.clone();
    verified.sort();
    assert_eq!(verified, ["c1", "c2"]);
    assert!(
        !o.planner.worker_before_end.lock().expect("lock")[0],
        "no worker started on the refused contract while its plan streamed"
    );
    let notes = stream_notes(&o.events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract c1 does not start early")
                && n.contains("the plan's rules refuse it")
                && n.contains(reason_has)),
        "{notes:?}"
    );
    assert_eq!(
        rate(&o)["cut"],
        0,
        "a refused contract was never started, so never cut"
    );
}

/// The plan's validation (here the attempts range) applies to the contract
/// before it starts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_contract_the_plan_validation_refuses_does_not_start_early() {
    let mut bad = contract("c1", "make a", "src/a.rs", &[]);
    bad["attempts"] = serde_json::json!(9);
    a_refused_first_contract_does_not_start(streaming(true), bad, "attempts").await;
}

/// A write path the plan refuses (a directory) does not start early either.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_contract_writing_a_directory_does_not_start_early() {
    let bad = contract("c1", "make a", "src/", &[]);
    a_refused_first_contract_does_not_start(streaming(true), bad, "src/").await;
}

/// A contract's own check that checks nothing is refused at intake, so the
/// contract does not start early.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_contract_whose_own_check_checks_nothing_does_not_start_early() {
    let mut cfg = streaming(true);
    cfg.own_checks = true;
    let mut bad = contract("c1", "make a", "src/a.rs", &[]);
    bad["check"] = serde_json::json!("true");
    a_refused_first_contract_does_not_start(cfg, bad, "checks nothing").await;
}

/// The stream is read while an early dispatch waits (here, a slow worktree):
/// the planner's wait for the worker request turns while the worktree is made,
/// so the dispatch time does not land in the planner call's latency.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_plan_stream_is_read_while_the_early_dispatch_waits() {
    let o = run_with(
        vec![two()],
        streaming(true),
        "make the files",
        &[],
        Duration::from_millis(400),
        |_, _| {},
    )
    .await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    let ticks = o.planner.hold_ticks.load(Ordering::SeqCst);
    assert!(
        ticks >= 20,
        "the planner call ran for the 400 ms the worktree took: {ticks} turns of 5 ms"
    );
}

/// An error inside an early start costs the early start, never the plan: the
/// call is read to its end and settled, and the run completes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failure_while_starting_early_does_not_fail_the_plan() {
    let dir = tempfile::tempdir().expect("dir");
    let p = Parts::open(
        dir.path(),
        |_| String::new(),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let planner = StreamingPlanner::new(vec![two()], p.stats.clone());
    let graph = p.graph.clone();
    *planner.before_stream.lock().expect("lock") = Some(Box::new(move || {
        graph
            .lock()
            .expect("lock")
            .set_meta(&format!("plan_stream/{PLAN_MODEL}"), "not json")
            .expect("meta");
    }));
    let mut services = p.services(WINDOW);
    services.decomposer = Arc::new(ModelDecomposer(ModelCaller {
        reasoning: Default::default(),
        provider: planner.clone(),
        ledger: p.ledger.clone(),
        model: PLAN_MODEL.into(),
        max_output_tokens: 2_000,
        agent: "orchestrator:r1".into(),
        task: "r1".into(),
    }));
    let report = Orchestrator::new(streaming(true), services)
        .expect("orchestrator")
        .start(RunId::new("r1"), "make the files".into())
        .await
        .expect("the plan is not failed by the early start");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(report.verified, ["c1", "c2"]);
    assert_eq!(planner.calls.load(Ordering::SeqCst), 1, "no second ask");
    assert!(
        report
            .notices
            .iter()
            .any(|n| n.contains("plan streaming: no contract starts early")),
        "{:?}",
        report.notices
    );
    assert_eq!(
        p.admission.budget().held(),
        kgraf_core::Money::ZERO,
        "every hold is settled"
    );
}

/// An error before the planner call is read releases the call's hold: the
/// run fails, loudly, with nothing left reserved.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_error_before_the_plan_call_is_read_releases_its_hold() {
    let dir = tempfile::tempdir().expect("dir");
    let p = Parts::open(
        dir.path(),
        |_| String::new(),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    p.graph
        .lock()
        .expect("lock")
        .set_meta(&format!("plan_stream/{PLAN_MODEL}"), "not json")
        .expect("meta");
    let planner = StreamingPlanner::new(vec![two()], p.stats.clone());
    let mut services = p.services(WINDOW);
    services.decomposer = Arc::new(ModelDecomposer(ModelCaller {
        reasoning: Default::default(),
        provider: planner.clone(),
        ledger: p.ledger.clone(),
        model: PLAN_MODEL.into(),
        max_output_tokens: 2_000,
        agent: "orchestrator:r1".into(),
        task: "r1".into(),
    }));
    let result = Orchestrator::new(streaming(true), services)
        .expect("orchestrator")
        .start(RunId::new("r1"), "make the files".into())
        .await;
    assert!(result.is_err(), "a damaged rate record fails loud");
    assert_eq!(planner.calls.load(Ordering::SeqCst), 0, "no call was made");
    assert_eq!(
        p.admission.budget().held(),
        kgraf_core::Money::ZERO,
        "the planner call's hold is released"
    );
    assert_eq!(
        p.admission.budget().spent_run("r1"),
        kgraf_core::Money::ZERO,
        "a call never sent is settled at zero, not at its estimate"
    );
}

/// Only one contract starts per plan: after the plan's refusal cuts it and
/// the plan is asked again, the new answer starts none.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reasked_plan_after_a_cut_starts_no_second_contract() {
    // c1 and c2 write one file and one test checks it, so they are merged:
    // c1 is cut. The merge joins a dependency cycle (c3 waits on c1, c2 waits
    // on c3), so the plan is refused and asked again.
    let cyclic = vec![
        contract("c1", "make a", "src/a.rs", &[]),
        contract("c2", "make a more", "src/a.rs", &["c3"]),
        contract("c3", "make c", "src/c.rs", &["c1"]),
    ];
    let fixed = vec![
        contract("d1", "make d", "src/d.rs", &[]),
        contract("d2", "make e", "src/e.rs", &["d1"]),
    ];
    let o = run(vec![cyclic, fixed], streaming(true), |p, _| {
        *p.verifier.plan_scope.lock().expect("lock") = Some(vec!["tests/t.rs".into()]);
    })
    .await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.planner.calls.load(Ordering::SeqCst), 2, "one re-ask");
    assert_eq!(o.report.verified, ["d1", "d2"]);
    assert_eq!(
        rate(&o),
        serde_json::json!({"started": 1, "cut": 1}),
        "the second answer started nothing"
    );
}

const STUB: &str = "use iface2::Order;\n\npub struct DiscountClearance;\n\nimpl DiscountClearance {\n    pub fn discount_cents(&self, order: &Order) -> i64 {\n        todo!(\"discount_clearance contract: implement ({} items)\", order.items.len())\n    }\n}\n";

/// An answer the plan refuses is not judged against the started contract: the
/// second answer changes it and is refused (a scaffold file no contract
/// writes), the third holds it as first written and is accepted, so the
/// contract keeps its one worker and is never cut.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_answer_that_is_refused_does_not_cut_the_started_contract() {
    let first = contract("c1", "add CLR-1", "catalog/src/lib.rs", &[]);
    let changed = contract("c1", "add CLR-1 differently", "catalog/src/lib.rs", &[]);
    let stub = contract(
        "c2",
        "implement the stub",
        "discount_clearance/src/lib.rs",
        &["c1"],
    );
    let o = run_with(
        vec![
            vec![first.clone()],
            vec![changed],
            vec![first, stub],
        ],
        streaming(true),
        "Implement `DiscountClearance` in discount_clearance/src/lib.rs and edit catalog/src/lib.rs.",
        &[
            ("catalog/src/lib.rs", "pub const SKU_CLEARANCE_LIST: &[&str] = &[];\n"),
            ("discount_clearance/src/lib.rs", STUB),
        ],
        Duration::ZERO,
        |_, _| {},
    )
    .await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.planner.calls.load(Ordering::SeqCst), 3, "two re-asks");
    assert_eq!(o.report.verified, ["c1", "c2"]);
    let notes = stream_notes(&o.events);
    assert!(!notes.iter().any(|n| n.contains("was cut")), "{notes:?}");
    assert_eq!(rate(&o), serde_json::json!({"started": 1, "cut": 0}));
    assert_eq!(workers_on(&o, "catalog/src/lib.rs"), 1, "c1 ran once");
}

/// Plan review turned on while the plan streams: the started contract is
/// stopped when the plan arrives, not counted against the route, and the
/// whole plan is reviewed before any worker runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn turning_plan_review_on_mid_stream_cuts_the_started_contract_and_reviews() {
    let dir = tempfile::tempdir().expect("dir");
    let p = Parts::open(
        dir.path(),
        |_| String::new(),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let planner = StreamingPlanner::new(vec![two()], p.stats.clone());
    let control = Arc::new(kgraf_tools::PermissionControl::manual());
    let on = control.clone();
    *planner.on_held.lock().expect("lock") = Some(Box::new(move || {
        on.set_plan_review(true, kgraf_tools::ModeSource::UserInterface);
    }));
    let mut services = p.services(WINDOW);
    services.decomposer = Arc::new(ModelDecomposer(ModelCaller {
        reasoning: Default::default(),
        provider: planner.clone(),
        ledger: p.ledger.clone(),
        model: PLAN_MODEL.into(),
        max_output_tokens: 2_000,
        agent: "orchestrator:r1".into(),
        task: "r1".into(),
    }));
    let mut cfg = streaming(true);
    cfg.approve_plan = true;
    let report = Orchestrator::new(cfg, services)
        .expect("orchestrator")
        .with_permissions(control)
        .start(RunId::new("r1"), "make the files".into())
        .await
        .expect("run");
    let events = trace(dir.path()).await;
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(report.verified, ["c1", "c2"]);
    let notes = stream_notes(&events);
    assert!(
        notes.iter().any(|n| n
            .contains("contract c1 was cut (plan review was turned on while the plan streamed)")),
        "{notes:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, TraceEvent::PlanReview { .. })),
        "the plan was reviewed"
    );
    let g = p.graph.lock().expect("lock");
    let text = g
        .meta(&format!("plan_stream/{PLAN_MODEL}"))
        .expect("meta")
        .unwrap_or_else(|| "null".into());
    assert_eq!(
        serde_json::from_str::<Value>(&text).expect("json"),
        serde_json::json!({"started": 1, "cut": 0}),
        "a cut the user caused says nothing of the route"
    );
}

/// A process killed after the plan's contracts came back but before the plan
/// was accepted (here during a split's call) leaves the started contract
/// running. The resumed run cuts it first, and runs it once with the plan.
#[test]
fn a_run_killed_after_the_plan_arrived_but_before_it_was_accepted_cuts_the_leftover() {
    let dir = tempfile::tempdir().expect("dir");
    let runtime = || {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime")
    };
    let cfg = || {
        let mut c = streaming(true);
        c.lease_ttl_ms = 300;
        c
    };
    let decomposer = |p: &Parts, planner: Arc<StreamingPlanner>| {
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
    };
    // 150,000 characters is about 50,000 tokens, over a 40,000-token target.
    let huge = format!("huge {}", "x ".repeat(75_000));
    let plan = vec![
        contract("c1", "make a", "src/a.rs", &[]),
        contract("h", &huge, "src/h.rs", &[]),
    ];
    let children = vec![
        contract("k1", "part one", "src/h1.rs", &[]),
        contract("k2", "part two", "src/h2.rs", &["k1"]),
    ];

    // First process: the whole plan arrived and c1's worker is out; the split
    // of `h` is asked, and the process is killed there.
    let first = runtime();
    let p1 = Parts::open_with(
        dir.path(),
        |_| String::new(),
        |_| SERVES.into(),
        Duration::from_millis(5),
        true,
    );
    let planner1 = StreamingPlanner::new(vec![plan, children.clone()], p1.stats.clone());
    planner1.hang_at.store(1, Ordering::SeqCst);
    let o = Orchestrator::new(cfg(), decomposer(&p1, planner1.clone())).expect("orchestrator");
    first.spawn(o.start(RunId::new("r1"), "make the files".into()));
    let deadline = Instant::now() + Duration::from_secs(90);
    while !(planner1.worker_seen() && planner1.calls.load(Ordering::SeqCst) == 2) {
        assert!(Instant::now() < deadline, "the split was never asked");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(300));
    let record = kgraf_orchestrator::RunStore::new(p1.graph.clone())
        .load(&RunId::new("r1"))
        .expect("load")
        .expect("record");
    assert!(!record.planned);
    assert!(
        record.plan_progress.is_some(),
        "the plan's progress is saved"
    );
    assert_eq!(record.open_contracts.len(), 1, "the started contract");
    first.shutdown_background();
    drop(p1);
    std::thread::sleep(Duration::from_millis(450));

    // Second process: it takes up the saved progress, and cuts what the first
    // left running.
    let second = runtime();
    let p2 = Parts::open_with(
        dir.path(),
        |_| String::new(),
        |_| SERVES.into(),
        Duration::from_millis(5),
        true,
    );
    let planner2 = StreamingPlanner::new(vec![children], p2.stats.clone());
    let report = second
        .block_on(async {
            Orchestrator::new(streaming(false), decomposer(&p2, planner2.clone()))
                .expect("orchestrator")
                .resume(RunId::new("r1"))
                .await
        })
        .expect("resume");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let mut verified = report.verified.clone();
    verified.sort();
    assert_eq!(verified, ["c1", "h.k1", "h.k2"]);
    let events = second.block_on(trace(dir.path()));
    let notes = stream_notes(&events);
    assert!(
        notes
            .iter()
            .any(|n| n.contains("contract c1 was started before the restart")),
        "{notes:?}"
    );
    let g = p2.graph.lock().expect("lock");
    let text = g
        .meta(&format!("plan_stream/{PLAN_MODEL}"))
        .expect("meta")
        .unwrap_or_else(|| "null".into());
    assert_eq!(
        serde_json::from_str::<Value>(&text).expect("json"),
        serde_json::json!({"started": 1, "cut": 1}),
        "the cut at the restart counts"
    );
    // The plan's own c1 ran under a new worker id: the cut worker's session
    // row, ended as cancelled by the cut, is not the running worker's.
    let c1: Vec<_> = g
        .sessions_of_run(&RunId::new("r1"))
        .expect("sessions")
        .into_iter()
        .filter(|f| f.contract.as_deref() == Some("c1"))
        .map(|f| f.id.as_str().to_owned())
        .collect();
    assert!(
        c1.contains(&"r1-c1-r0-a0".to_owned()) && c1.contains(&"r1-c1-r0n1-a0".to_owned()),
        "{c1:?}"
    );
    let cut = g
        .session_lifecycle(&kgraf_core::AgentId::new("r1-c1-r0-a0"))
        .expect("read")
        .expect("stored");
    assert!(
        matches!(
            cut.0,
            Some((kgraf_core::session::SessionOutcome::Cancelled, _))
        ),
        "{cut:?}"
    );
    let agents: std::collections::BTreeSet<String> = p2
        .ledger
        .calls_under_task("r1/c1", None)
        .expect("rows")
        .into_iter()
        .map(|r| r.agent_id)
        .collect();
    assert_eq!(
        agents,
        ["r1-c1-r0-a0".to_owned(), "r1-c1-r0n1-a0".to_owned()].into(),
        "the two workers' rows are told apart"
    );
}

/// Which trace write of the early contract fails.
#[derive(Clone, Copy)]
enum Failing {
    /// Its `dispatch` event.
    Dispatch,
    /// The first `spend` event after its `dispatch` event was written.
    SpendAfterDispatch,
}

/// The first write of the chosen event of contract c1 fails; later writes
/// succeed. The early dispatch is taken back, and the plan dispatches the
/// contract again as any other.
async fn early_dispatch_whose_trace_write_fails(failing: Failing) -> Out {
    let armed = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let dispatched = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fault = TraceFault::when(move |e| {
        let hit = match (failing, e) {
            (Failing::Dispatch, TraceEvent::Dispatch { contract, .. }) => contract == "c1",
            (Failing::SpendAfterDispatch, TraceEvent::Dispatch { contract, .. }) => {
                if contract == "c1" {
                    dispatched.store(true, Ordering::SeqCst);
                }
                false
            }
            (Failing::SpendAfterDispatch, TraceEvent::Spend { .. }) => {
                dispatched.load(Ordering::SeqCst)
            }
            _ => false,
        };
        hit && armed.swap(false, Ordering::SeqCst)
    });
    let o = run_faulted(
        vec![two()],
        streaming(true),
        "make the files",
        &[],
        Duration::ZERO,
        Some(fault),
        |_, _| {},
    )
    .await;
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.report.verified, ["c1", "c2"]);
    assert_eq!(
        o.planner.calls.load(Ordering::SeqCst),
        1,
        "the failure costs the early start, not the plan"
    );
    o
}

/// The undo of an early dispatch whose trace write failed is a full cut: the
/// worker is stopped, its worktree discarded, its ledger rows settled, its
/// holds returned, and the contract is dispatched again with a worker id of
/// its own, so the first worker's transcript is kept. Without the cut the
/// first worker runs on, unseen, beside the second.
fn assert_full_cut(o: &Out) {
    let first = o.ws.prepared.lock().expect("lock")[0].clone();
    assert!(
        o.ws.discarded().contains(&first),
        "the cut worker's worktree is discarded"
    );
    // The plan's own worker calls; the cut worker calls at most once, and
    // not at all when the cut lands before its first request.
    let calls = workers_on(o, "src/a.rs");
    assert!(
        (1..=2).contains(&calls),
        "the plan's worker, after at most one call of the cut worker: {calls}"
    );
    assert_rows_settled(o, "c1");
    assert_eq!(
        o.p.admission.budget().held(),
        kgraf_core::Money::ZERO,
        "every hold is returned"
    );
    let workers = o._dir.path().join("runs").join("r1").join("workers");
    assert!(workers.join("r1-c1-r0-a0.jsonl").exists());
    assert!(
        workers.join("r1-c1-r0n1-a0.jsonl").exists(),
        "the new worker's id is renewed from the saved closure"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_early_dispatch_whose_dispatch_trace_fails_is_cut_in_full() {
    let o = early_dispatch_whose_trace_write_fails(Failing::Dispatch).await;
    assert_full_cut(&o);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_early_dispatch_whose_spend_trace_fails_is_cut_in_full() {
    let o = early_dispatch_whose_trace_write_fails(Failing::SpendAfterDispatch).await;
    assert_full_cut(&o);
}

/// An early dispatch that fails before any worker exists (here the trace
/// write of its lease wait fails: another holder has `src/a.rs`) is undone
/// and closed as superseded, so the plan's own copy of c1 takes a renewed
/// worker id. Without the closure that copy would take the id the undo
/// marked as cut, its finish would be dropped, and the run would wait for
/// good.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_early_dispatch_that_fails_before_a_worker_lets_the_plans_copy_finish() {
    let armed = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let fired = armed.clone();
    let fault = TraceFault::when(move |e| {
        matches!(e, TraceEvent::Deferred { contract, .. } if contract == "c1")
            && armed.swap(false, Ordering::SeqCst)
    });
    let o = run_faulted(
        vec![two()],
        streaming(true),
        "make the files",
        &[],
        Duration::ZERO,
        Some(fault),
        |p, _| {
            {
                let g = p.graph.lock().expect("lock");
                kgraf_graph::LeaseRegistry::new(&g)
                    .with_ttl_ms(600_000)
                    .acquire_all(
                        "other/x@1",
                        "other/x",
                        &["src/a.rs".to_owned()],
                        &[None],
                        now_ms(),
                    )
                    .expect("lease");
            }
            // Held until the early dispatch has failed on it, whatever the
            // machine's load, then released so the plan's copy can run.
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
    assert_eq!(o.report.status, RunStatus::Completed, "{:?}", o.report);
    assert_eq!(o.report.verified, ["c1", "c2"]);
    let r = kgraf_orchestrator::RunStore::new(o.p.graph.clone())
        .load(&RunId::new("r1"))
        .expect("load")
        .expect("record");
    assert!(
        r.coordination
            .closed
            .iter()
            .any(|c| c.contract == "c1" && c.closure == kgraf_orchestrator::Closure::Superseded),
        "the undone dispatch is closed as superseded"
    );
    let workers = o._dir.path().join("runs").join("r1").join("workers");
    assert!(
        workers.join("r1-c1-r0n1-a0.jsonl").exists(),
        "the plan's copy has a renewed worker id"
    );
}
