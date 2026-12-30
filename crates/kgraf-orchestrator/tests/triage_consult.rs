//! A configured decider consulted in shadow beside the triage call (decision
//! 0102), through the real loop and a `/v1/systemone` stub server started in
//! each test: a real HTTP exchange through the real client and the ledger.
//!
//! Each run asks the same request, which the rule cannot size, and the
//! planner's triage call answers "one". A run with no consult is compared
//! with a run that declares no model route at all.

mod support;

use kgraf_core::{Protocol, RunId};
use kgraf_decide::{Decider, SystemOneClient};
use kgraf_orchestrator::consult::{ConsultSpec, OPTION_ONE, OPTION_PLAN, TRIAGE_QUESTION};
use kgraf_orchestrator::triage::{PlanMode, SmallRequestConfig};
use kgraf_orchestrator::{
    ModelKindCalls, Orchestrator, OrchestratorConfig, RunReport, RunStatus, TraceEvent, TraceLog,
};
use kgraf_provider::{ModelRoute, ModelRoutes, Settlement};
use kgraf_tools::ModelCalls;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use support::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const WINDOW: u64 = 200_000;
const TRIAGE: &str = "Triage request:";
const ROUTE: &str = "systemone:jev-latest";
const REQUEST: &str = "WRITE src/a.rs, then tidy src/b.rs and docs/x.md";

/// How the run holds the decider.
enum Setup {
    /// No model route at all: the run as before decision 0089.
    Plain,
    /// The decider is declared as a model route, and no point consults it.
    Declared,
    /// Declared, and triage consults it.
    Consulted,
}

struct Ran {
    report: RunReport,
    prompts: Vec<String>,
    /// `(step, detail)` of every triage trace event.
    triage: Vec<(String, String)>,
    /// `(agent, kind, settlement)` of every orchestrator ledger row.
    rows: Vec<(String, String, Settlement)>,
}

fn auto() -> OrchestratorConfig {
    let mut c = config();
    c.small = SmallRequestConfig {
        plan: PlanMode::Auto,
        early_start: false,
    };
    c
}

fn kinds(p: &Parts, uri: &str, consult: bool) -> Arc<ModelKindCalls> {
    let decider: Arc<dyn Decider> = Arc::new(SystemOneClient::new(uri, 8192).expect("client"));
    let route = ModelRoute::new(
        ROUTE,
        kgraf_decide::KIND,
        kgraf_decide::systemone::BACKEND,
        Protocol::Inclusive,
        "jev-latest",
        decider,
    );
    let calls = ModelKindCalls::new(
        ModelCalls::new(p.ledger.clone(), Arc::new(ModelRoutes::new(vec![route]))),
        "r1",
    );
    Arc::new(if consult {
        calls.with_consults(vec![
            ConsultSpec::parse(&format!("triage={ROUTE}")).expect("spec"),
        ])
    } else {
        calls
    })
}

async fn run(setup: Setup, server: &MockServer) -> Ran {
    let dir = tempfile::tempdir().expect("dir");
    std::fs::create_dir_all(dir.path().join("src")).expect("src");
    std::fs::create_dir_all(dir.path().join("docs")).expect("docs");
    let p = Parts::open(
        dir.path(),
        |prompt| {
            if prompt.starts_with(TRIAGE) {
                r#"{"size":"one","writes":["src/a.rs"]}"#.into()
            } else {
                "not a plan".into()
            }
        },
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let orchestrator = Orchestrator::new(auto(), p.services(WINDOW)).expect("orchestrator");
    let orchestrator = match setup {
        Setup::Plain => orchestrator,
        Setup::Declared => orchestrator.with_model_kinds(kinds(&p, &server.uri(), false)),
        Setup::Consulted => orchestrator.with_model_kinds(kinds(&p, &server.uri(), true)),
    };
    let report = tokio::time::timeout(
        Duration::from_secs(60),
        orchestrator.start(RunId::new("r1"), REQUEST.into()),
    )
    .await
    .expect("finished within 60 s")
    .expect("run");
    let trace = TraceLog::open(&p.dir.join("runs").join("r1").join("trace.jsonl"))
        .await
        .expect("trace")
        .load()
        .await
        .expect("load");
    let triage = trace
        .iter()
        .filter_map(|e| match e {
            TraceEvent::Triage { step, detail, .. } => Some((step.clone(), detail.clone())),
            _ => None,
        })
        .collect();
    let rows = p
        .ledger
        .calls()
        .expect("calls")
        .into_iter()
        .filter(|c| c.agent_id.starts_with("orchestrator:"))
        .map(|c| (c.agent_id, c.trace.kind.unwrap_or_default(), c.settlement))
        .collect();
    Ran {
        report,
        prompts: p.planner.prompts(),
        triage,
        rows,
    }
}

fn reply(choice: &str) -> serde_json::Value {
    let p_one = if choice == OPTION_ONE { 0.8 } else { 0.2 };
    json!({
        "model": "jev-latest",
        "answers": {TRIAGE_QUESTION: {
            "type": "choice",
            "choice": choice,
            "confidence": 0.6,
            "probabilities": {OPTION_ONE: p_one, OPTION_PLAN: 1.0 - p_one}
        }},
        "usage": {"input_tokens": 30, "output_tokens": 1}
    })
}

async fn stub(answer: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/systemone"))
        .respond_with(answer)
        .mount(&server)
        .await;
    server
}

async fn requests(server: &MockServer) -> usize {
    server.received_requests().await.expect("requests").len()
}

/// With no consult configured, a run holding a decider route does on the
/// triage path exactly what a run with no model route does: the same planner
/// prompts, the same triage trace byte for byte, the same orchestrator ledger
/// rows, the same notices and contracts, and no request to the decider.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_no_consult_the_triage_path_is_unchanged() {
    let server = stub(ResponseTemplate::new(200).set_body_json(reply(OPTION_ONE))).await;
    let plain = run(Setup::Plain, &server).await;
    let declared = run(Setup::Declared, &server).await;
    assert_eq!(requests(&server).await, 0, "nothing consulted the decider");
    assert_eq!(
        plain.report.status,
        RunStatus::Completed,
        "{:?}",
        plain.report
    );
    assert_eq!(declared.report.status, RunStatus::Completed);
    assert_eq!(declared.prompts, plain.prompts);
    assert_eq!(declared.triage, plain.triage);
    assert_eq!(declared.rows, plain.rows);
    assert_eq!(declared.report.notices, plain.report.notices);
    assert_eq!(declared.report.verified, plain.report.verified);
    assert!(!declared.triage.iter().any(|(s, _)| s == "consult"));
}

/// A configured decider that disagrees with the triage call changes
/// nothing the run does: the same one contract, the same planner prompts. It
/// is one `decide` row, counted, and one `consult` step that names both
/// answers and the disagreement.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_consulted_decider_is_recorded_beside_the_triage_answer_and_not_acted_on() {
    let server = stub(ResponseTemplate::new(200).set_body_json(reply(OPTION_PLAN))).await;
    let plain = run(Setup::Plain, &server).await;
    let consulted = run(Setup::Consulted, &server).await;
    assert_eq!(requests(&server).await, 1, "one consult");
    assert_eq!(consulted.report.status, RunStatus::Completed);
    assert_eq!(consulted.report.verified, vec!["c1".to_owned()]);
    assert_eq!(consulted.report.verified, plain.report.verified);
    assert_eq!(
        consulted.prompts, plain.prompts,
        "the planner saw nothing new"
    );
    let without_consult: Vec<_> = consulted
        .triage
        .iter()
        .filter(|(s, _)| s != "consult")
        .cloned()
        .collect();
    assert_eq!(without_consult, plain.triage, "the triage path is the same");
    let consult: Vec<&String> = consulted
        .triage
        .iter()
        .filter(|(s, _)| s == "consult")
        .map(|(_, d)| d)
        .collect();
    assert_eq!(consult.len(), 1, "{:?}", consulted.triage);
    for part in [
        "decider systemone:jev-latest chose a full plan",
        "the triage call answered one",
        "disagree",
        "shadow, not acted on",
        "0 agreed, 1 disagreed, 0 failed",
    ] {
        assert!(consult[0].contains(part), "{part}: {}", consult[0]);
    }
    let decides: Vec<_> = consulted
        .rows
        .iter()
        .filter(|(_, kind, _)| kind == "decide")
        .collect();
    assert_eq!(decides.len(), 1, "{:?}", consulted.rows);
    assert_eq!(decides[0].0, "orchestrator:r1");
    assert_eq!(decides[0].2, Settlement::Counted);
}

/// A decider that fails is said: a run notice and a `consult` step with the
/// reason. The triage call decides, as with no decider.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failing_decider_is_a_notice_and_the_triage_call_decides() {
    let server = stub(ResponseTemplate::new(500).set_body_string("no model loaded")).await;
    let consulted = run(Setup::Consulted, &server).await;
    assert_eq!(requests(&server).await, 1);
    assert_eq!(consulted.report.status, RunStatus::Completed);
    assert_eq!(consulted.report.verified, vec!["c1".to_owned()]);
    assert!(
        consulted
            .report
            .notices
            .iter()
            .any(|n| n.contains("the triage decider systemone:jev-latest failed")),
        "{:?}",
        consulted.report.notices
    );
    let step = consulted
        .triage
        .iter()
        .find(|(s, _)| s == "consult")
        .expect("consult step");
    assert!(step.1.contains("failed"), "{}", step.1);
    assert!(
        step.1.contains("0 agreed, 0 disagreed, 1 failed"),
        "{}",
        step.1
    );
}
