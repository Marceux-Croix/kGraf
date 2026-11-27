//! A note a worker reads and ignores. The multi-agent failure taxonomy names
//! this "ignored other agent's input" and "step repetition". The mechanism
//! under test: a delivered note changes nothing about how repeats are counted,
//! so a worker that keeps repeating one call after a note still ends as a stall
//! on the third identical call, and the note is in the history exactly once.

use kgraf_core::session::{InboxKind, InboxSource, InjectMode};
use kgraf_core::{Protocol, TokenUsage};
use kgraf_provider::message::ToolDefinition;
use kgraf_provider::{
    CallToken, Content, Ledger, Provider, ProviderError, Request, Response, StopReason,
};
use kgraf_runtime::{
    CallMode, ContextConfig, Injection, NeutralPrefixEncoder, NoMasking, PrefixRegistry,
    PrefixSnapshot, SharedPrefix, SpawnOptions, WorkerBrief, WorkerEnv, WorkerEvent, WorkerOutcome,
    spawn_worker,
};
use kgraf_tools::{
    Access, CallPermit, Exposure, Tool, ToolContext, ToolError, ToolOutput, ToolRegistry,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;

const MODEL: &str = "scripted-model";
const NOTE: &str = "Stop reading and write the file instead.";

/// Answers every round with the same tool call, whatever the history says: a
/// model that ignores what it was told.
struct Stubborn {
    requests: Mutex<Vec<Request>>,
}

#[async_trait::async_trait]
impl Provider for Stubborn {
    fn adapter(&self) -> &'static str {
        "scripted"
    }

    fn protocol(&self) -> Protocol {
        Protocol::Additive
    }

    async fn complete(
        &self,
        request: &Request,
        token: &CallToken,
    ) -> Result<Response, ProviderError> {
        let n = {
            let mut seen = self.requests.lock().expect("lock");
            seen.push(request.clone());
            seen.len()
        };
        let usage = TokenUsage {
            uncached_input: 100,
            text_output: 10,
            ..TokenUsage::default()
        };
        token.settle(&usage, None)?;
        Ok(Response {
            finish_reason: None,
            model: request.model.clone(),
            content: vec![
                Content::text("reading again"),
                Content::ToolUse {
                    id: format!("t{n}"),
                    name: "gate".into(),
                    input: json!({"file": "same.txt"}),
                    signature: None,
                },
            ],
            stop_reason: StopReason::ToolUse,
            usage,
            request_id: None,
        })
    }
}

/// Holds its first call until the test has queued the note, then lets every
/// call through.
struct Gate(Arc<Semaphore>);

#[async_trait::async_trait]
impl Tool for Gate {
    fn name(&self) -> &str {
        "gate"
    }
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gate".into(),
            description: "Read a file".into(),
            input_schema: json!({"type": "object"}),
        }
    }
    fn access(&self, _input: &Value) -> Result<Access, ToolError> {
        Ok(Access::none().read_node("gate".to_owned()))
    }
    async fn call(
        &self,
        _input: Value,
        _ctx: &ToolContext,
        _permit: &CallPermit,
    ) -> Result<ToolOutput, ToolError> {
        let permit = self.0.acquire().await.map_err(|e| ToolError::Internal {
            tool: "gate".into(),
            reason: e.to_string(),
        })?;
        permit.forget();
        Ok(ToolOutput::text("the same contents"))
    }
}

fn env(provider: Arc<Stubborn>, gate: Arc<Semaphore>) -> WorkerEnv {
    let mut registry = ToolRegistry::new();
    registry
        .register_builtin(Arc::new(Gate(gate)), Exposure::Prefix)
        .expect("register");
    let prefix = PrefixSnapshot::new(
        SharedPrefix {
            vendor: "scripted-vendor".into(),
            model: MODEL.into(),
            system: vec![Content::text("You are a kGraf worker.")],
            tools: registry.prefix_definitions(),
            skill_catalog: vec![],
            slice_pool: vec![],
            mcp_instructions: vec![],
        },
        &NeutralPrefixEncoder,
    )
    .expect("snapshot");
    let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
    let mut env = WorkerEnv::new(ledger, provider, Arc::new(registry), prefix);
    env.prefixes = Arc::new(PrefixRegistry::new());
    env.masker = Arc::new(NoMasking);
    env.settings.call_mode = CallMode::Complete;
    env
}

fn text_count(request: &Request, needle: &str) -> usize {
    request
        .messages
        .iter()
        .flat_map(|m| m.content.iter())
        .filter(|c| c.as_text().is_some_and(|t| t == needle))
        .count()
}

#[tokio::test]
async fn a_note_the_worker_ignores_does_not_hide_its_repeats_and_is_in_the_history_once() {
    let dir = tempfile::tempdir().expect("dir");
    let gate = Arc::new(Semaphore::new(0));
    let provider = Arc::new(Stubborn {
        requests: Mutex::new(Vec::new()),
    });
    let env = Arc::new(env(provider.clone(), gate.clone()));
    let mut handle = spawn_worker(
        env,
        WorkerBrief {
            task: "task-w1".into(),
            worker: "w1".into(),
            instruction: "write the file".into(),
            workspace_root: dir.path().to_path_buf(),
            model: MODEL.into(),
            slices: vec![],
            skills: vec![],
            step_budget: 20,
            context: ContextConfig::for_model(200_000).expect("config"),
            write_scope: None,
        },
        SpawnOptions::default(),
    )
    .await
    .expect("spawn");

    let mut events = Vec::new();
    // The first call is open and held: the note is queued for the next boundary.
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), handle.next_event())
            .await
            .expect("in time")
            .expect("an event before the end");
        let started = matches!(event, WorkerEvent::ToolCallStarted { .. });
        events.push(event);
        if started {
            break;
        }
    }
    handle
        .injector()
        .inject(Injection {
            id: "m1".into(),
            source: InboxSource::User,
            kind: InboxKind::Note,
            mode: InjectMode::AtBoundary,
            text: NOTE.into(),
        })
        .expect("queued");
    gate.add_permits(100);
    while let Some(event) = tokio::time::timeout(Duration::from_secs(10), handle.next_event())
        .await
        .expect("in time")
    {
        events.push(event);
    }
    let result = handle.result().await.expect("result");

    match result.outcome {
        WorkerOutcome::Stalled { repeats, .. } => assert_eq!(repeats, 3),
        other => panic!("a worker that ignores a note must still stall, got {other:?}"),
    }
    let injected = events
        .iter()
        .filter(|e| matches!(e, WorkerEvent::Injected { id, .. } if id == "m1"))
        .count();
    assert_eq!(injected, 1, "delivered once");
    let requests = provider.requests.lock().expect("lock");
    assert_eq!(
        text_count(requests.last().expect("a request"), NOTE),
        1,
        "the note is in the history once, not repeated each round"
    );
    assert_eq!(
        text_count(&requests[0], NOTE),
        0,
        "the first request left before the note existed"
    );
    assert_eq!(
        text_count(&requests[1], NOTE),
        1,
        "the next boundary carried it"
    );
}
