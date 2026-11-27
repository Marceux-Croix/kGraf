//! An approved corpus plan (`--corpus --approve`) gets interfaces like a
//! planned run: its contracts come from the corpus reading, with no
//! decomposition call, and the interface call still runs over them, so every
//! interface it writes is registered and checked before a party is dispatched.

mod contract_support;
mod support;

use contract_support::{commit_all, py, runner_with, state_dir};
use kgraf_core::RunId;
use kgraf_interpret::{InterpretRequest, RecordedTests};
use kgraf_orchestrator::{
    ContractChecks, ContractEvent, GitStubLander, ModelAsker, ModelCaller, ModelHandshaker,
    ModelReviewer, Orchestrator, RunStatus, TraceEvent, TraceLog,
};
use kgraf_sandbox::{Identity, MergeBack, WorkspaceManager};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use support::*;

const WINDOW: u64 = 200_000;

const STUB: &str = "class Config:\n    def __init__(self, port):\n        self.port = port\n\n\
def parse_config(text):\n    return Config(0)\n";
const REFERENCE: &str = "class Config:\n    def __init__(self, port):\n        self.port = port\n\n\
def parse_config(text):\n    return Config(int(text.split('=', 1)[1]))\n";
const TEST: &str = "import unittest\nfrom config import parse_config\n\n\
class T(unittest.TestCase):\n    def test_port(self):\n        self.assertEqual(parse_config('port=8080').port, 8080)\n";

fn corpus(root: &std::path::Path) {
    std::fs::write(
        root.join("ROADMAP.md"),
        "# Roadmap\n\n## Producer\nNot started.\n\n## Consumer\nAfter the producer.\n",
    )
    .expect("write");
}

/// What the corpus reading answers: two items, the second after the first.
fn interpretation() -> String {
    let item = |id: &str, deps: &[&str], file: &str| {
        json!({
            "id": id,
            "title": id,
            "instruction": format!("make {id} WRITE {file}"),
            "depends_on": deps,
            "acceptance": [{"text": format!("{id} exists"), "check": {"kind": "path", "path": file}}],
            "evidence": {"symbols": [id]},
            "writes": [file],
            "documents_claim": "not_started",
        })
    };
    json!({
        "reading": "A config parser and its consumer.",
        "components": [],
        "work_items": [
            item("prod", &[], "config.py"),
            item("cons", &["prod"], "consumer.py"),
        ],
    })
    .to_string()
}

/// The interface call's answer: one behavior interface binding both items.
fn interfaces() -> String {
    json!({
        "contracts": [],
        "interfaces": [{
            "id": "config",
            "parties": ["prod", "cons"],
            "symbols": ["parse_config", "Config"],
            "stub": [{"path": "config.py", "content": STUB}],
            "reference": [{"path": "config.py", "content": REFERENCE}],
            "consumer": [{"path": "consumer.py", "content": "from config import parse_config, Config\n"}],
            "tests": [{"path": "test_contract.py", "content": TEST}],
            "compile": [py(), "-c", "import consumer, test_contract"],
            "test": [py(), "-m", "unittest", "-q", "test_contract"],
        }]
    })
    .to_string()
}

fn handshake(prompt: &str) -> String {
    if prompt.contains("You are party `prod`") {
        json!({
            "provide": [
                "I will provide `parse_config` taking `str` and returning `Config`",
                "I will provide `Config` with a `port` field"
            ],
            "touch": ["config.py"]
        })
    } else {
        json!({
            "expect": ["I assume you provide `parse_config` taking `str` and returning `Config`"],
            "touch": ["consumer.py"]
        })
    }
    .to_string()
}

// Passes once `RunLoop::plan` calls `approved_plan_interfaces` on the progress
// it takes from the record; until then the run plans no interface. Remove the
// `ignore` with that call.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs the approved_plan_interfaces call in RunLoop::plan"]
async fn an_approved_corpus_plan_registers_and_checks_its_interface_like_a_planned_run() {
    let dir = tempfile::tempdir().expect("dir");
    corpus(dir.path());
    let repo = dir.path().join("pyrepo");
    std::fs::create_dir_all(&repo).expect("mkdir");
    std::fs::write(repo.join("README.md"), "python project\n").expect("write");
    commit_all(&repo);
    std::process::Command::new("git")
        .current_dir(&repo)
        .args(["branch", "kgraf/r1", "HEAD"])
        .output()
        .expect("git branch");
    let manager =
        Arc::new(WorkspaceManager::open(&repo, &dir.path().join("stub-ws")).expect("manager"));
    let merge_back = Arc::new(
        MergeBack::open(
            manager.clone(),
            "kgraf/r1",
            Identity {
                name: "Test Owner".into(),
                email: "owner@example.invalid".into(),
            },
        )
        .expect("merge-back"),
    );
    let parts = Parts::open(
        dir.path(),
        |prompt| {
            if prompt.contains("# Corpus") {
                interpretation()
            } else if prompt.contains("Accepted contracts (fixed;") {
                interfaces()
            } else {
                "{\"contracts\":[]}".into()
            }
        },
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let caller = |provider: Arc<dyn kgraf_provider::Provider>| ModelCaller {
        reasoning: Default::default(),
        provider,
        ledger: parts.ledger.clone(),
        model: PLAN_MODEL.into(),
        max_output_tokens: 2_000,
        agent: "orchestrator:r1".into(),
        task: "r1".into(),
    };
    let runs = parts.dir.join("runs");
    std::fs::create_dir_all(&runs).expect("runs dir");
    let checks = ContractChecks {
        interfaces: vec![],
        runner: Arc::new(runner_with(
            &parts.dir,
            &repo,
            vec![state_dir(&parts.dir), runs],
            Duration::from_secs(60),
        )),
        handshaker: Arc::new(ModelHandshaker(caller(ScriptFake::new(handshake)))),
        reviewer: Arc::new(ModelReviewer(caller(ScriptFake::new(|_| "{}".into())))),
        max_supersessions: 2,
        max_reviews: 3,
        recompute_runs: 2,
        consumer_test_writer: None,
        stub_lander: Arc::new(GitStubLander::new(manager, merge_back)),
    };
    let o = Orchestrator::new(config(), parts.services(WINDOW))
        .expect("orchestrator")
        .with_contract_checks(checks)
        .expect("contracts");
    let run = RunId::new("r1");
    let asker = ModelAsker {
        caller: caller(parts.planner.clone()),
        route: "plan".into(),
    };
    let reading = o
        .interpret(
            &run,
            InterpretRequest::new(format!("plan:{PLAN_MODEL}")),
            &asker,
            &RecordedTests(Default::default()),
        )
        .await
        .expect("interpret");
    let id = reading.plan_id().to_owned();
    let approved = reading.approve(&id, &[]).expect("approve");

    let report = o.start_from_plan(run, approved).await.expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");

    // One call read the corpus and one wrote the interface; none decomposed.
    let prompts = parts.planner.prompts();
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    assert!(prompts[1].contains("Accepted contracts (fixed;"));

    let trace = TraceLog::open(&parts.dir.join("runs").join("r1").join("trace.jsonl"))
        .await
        .expect("trace")
        .load()
        .await
        .expect("load");
    let events: Vec<&ContractEvent> = trace
        .iter()
        .filter_map(|e| match e {
            TraceEvent::Contract { record, .. } => Some(record.as_ref()),
            _ => None,
        })
        .collect();
    let registered = events.iter().find_map(|e| match e {
        ContractEvent::Registered { interface } => Some(interface),
        _ => None,
    });
    let registered = registered.expect("the interface was registered");
    assert_eq!(registered.label(), "config@v1");
    assert_eq!(registered.parties, ["prod".to_owned(), "cons".to_owned()]);
    assert!(
        events.iter().any(
            |e| matches!(e, ContractEvent::ChecksPassed { interface, .. } if interface == "config")
        ),
        "the interface was checked before its parties ran"
    );
    assert_eq!(report.contracts.interfaces_registered, 1);
    assert_eq!(report.contracts.checks_passed, 1);
}
