//! Interactive priority on a shared local server, through the host: the setting
//! builds the state, and the providers the host hands out take part in it.
//! A child of `tests.rs`, for its fixtures. How to run:
//! `cargo test -p kgraf-host local_priority`.

use super::*;
use kgraf_orchestrator::local_priority::PriorityConfig;
use kgraf_orchestrator::local_priority_provider::Role;
use std::sync::atomic::{AtomicBool, Ordering};

/// A model that says when it is running and waits to be told to answer.
struct Slow {
    running: AtomicBool,
    release: tokio::sync::Notify,
}

#[async_trait::async_trait]
impl Provider for Slow {
    fn adapter(&self) -> &'static str {
        "slow"
    }
    fn protocol(&self) -> kgraf_core::Protocol {
        kgraf_core::Protocol::Additive
    }
    async fn complete(
        &self,
        request: &kgraf_provider::Request,
        token: &kgraf_provider::CallToken,
    ) -> std::result::Result<kgraf_provider::Response, kgraf_provider::ProviderError> {
        self.running.store(true, Ordering::SeqCst);
        self.release.notified().await;
        let usage = kgraf_core::TokenUsage {
            uncached_input: 1,
            text_output: 1,
            ..Default::default()
        };
        token.settle(&usage, None)?;
        Ok(kgraf_provider::Response {
            finish_reason: None,
            model: request.model.clone(),
            content: vec![kgraf_provider::Content::text("ok")],
            stop_reason: kgraf_provider::StopReason::EndTurn,
            usage,
            request_id: None,
        })
    }
}

fn opened(on: bool) -> (tempfile::TempDir, Host) {
    let (dir, mut config) = project();
    config.local_priority = on.then_some(true);
    config.local_slots = Some(4);
    // The setting is no longer refused.
    config.check_bounds().expect("accepted");
    let host = Host::open(config).expect("open");
    (dir, host)
}

#[test]
fn the_setting_builds_the_state_and_off_builds_none() {
    let (_d, on) = opened(true);
    let shared = on.local_priority().expect("on builds the state");
    assert_eq!(
        on.config().local_priority_config(),
        PriorityConfig {
            enabled: true,
            slots: Some(4),
            shared_local_route: true
        }
    );
    // In force once overlapped calls are measured slow.
    shared.set_slowdown(Some(12.0));
    assert_eq!(shared.off_reason(), None);
    let (_d, off) = opened(false);
    assert!(off.local_priority().is_none(), "off by default");
}

/// The effect: a call made through the provider the host gives the planner
/// holds worker rounds for as long as it runs, and a host with the setting
/// off hands the provider out unchanged.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_planner_call_holds_worker_rounds_while_it_runs() {
    let (_d, host) = opened(true);
    let shared = host.local_priority().expect("state");
    shared.set_slowdown(Some(12.0));
    let slow = Arc::new(Slow {
        running: AtomicBool::new(false),
        release: tokio::sync::Notify::new(),
    });
    let planner = host.prioritized(slow.clone(), Role::Interactive);
    assert!(!shared.decide().hold_rounds, "nothing runs yet");
    let ledger = kgraf_provider::Ledger::open_in_memory().expect("ledger");
    let call = {
        let planner = planner.clone();
        tokio::spawn(async move {
            let token = ledger
                .begin(planner.adapter(), planner.protocol(), "m", "a", "t")
                .expect("begin");
            planner
                .complete(&kgraf_provider::Request::new("m", "hi", 10), &token)
                .await
                .expect("answer");
        })
    };
    while !slow.running.load(Ordering::SeqCst) {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(shared.decide().hold_rounds, "a worker round would wait");
    slow.release.notify_one();
    call.await.expect("no panic");
    assert!(
        !shared.decide().hold_rounds,
        "the hold lifted with the call"
    );

    let (_d, off) = opened(false);
    let same: Arc<dyn Provider> = slow.clone();
    let given = off.prioritized(same.clone(), Role::Interactive);
    assert!(Arc::ptr_eq(&same, &given), "off wraps nothing");
}

/// The setting on that cannot act says so when the run starts (here no local
/// server is shared; the slot-count wording is tested in `local_priority_notice`), as a notice
/// the app and the command line show and as a line in the run's trace, not
/// only in the report at the end.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_setting_on_that_cannot_act_says_so_at_run_start() {
    use super::shortfall::{Script, Worker};
    let (_dir, mut config) = project();
    config.routes = vec!["mine:llama3".into()];
    config.local_priority = Some(true);
    config.local_slots = None;
    let root = config.root.clone();
    let host = Host::open(config)
        .expect("open")
        .with_route_provider("mine", Script::new(Worker::Writes))
        .expect("a used route");
    let mut said = Vec::new();
    host.prepare(RunId::new("lp-start"), None, &mut |n| said.push(n))
        .await
        .expect("prepare")
        .run(RunStart::Instruction("copy README.md to a.txt".into()))
        .await
        .expect("run");
    let notice = said
        .iter()
        .find_map(|n| match n {
            crate::Notice::LocalPriorityOff(s) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no start notice in {said:?}"));
    assert!(notice.contains("interactive priority is off"), "{notice}");
    let trace =
        std::fs::read_to_string(root.join(".kgraf/runs/lp-start/trace.jsonl")).expect("trace");
    assert!(
        trace
            .lines()
            .any(|l| l.contains(r#""event":"notice""#) && l.contains("interactive priority is off")),
        "{trace}"
    );
}

/// Only the calls a person waits on take part as interactive: the plan, the
/// corpus reading, the box's answer. A review or a re-grounding does not hold
/// worker rounds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_calls_a_person_waits_on_hold_worker_rounds() {
    let (_dir, mut config) = project();
    config.routes = vec!["mine:llama3".into()];
    config.local_priority = Some(true);
    config.local_slots = Some(4);
    let host = Host::open(config).expect("open");
    let slow = Arc::new(Slow {
        running: AtomicBool::new(false),
        release: tokio::sync::Notify::new(),
    });
    let host = host
        .with_route_provider("mine", slow.clone())
        .expect("a used route");
    let shared = host.local_priority().expect("state");
    let run = RunId::new("r1");
    for (caller, interactive) in [
        (host.caller(&run).expect("background"), 0),
        (host.interactive_caller(&run).expect("interactive"), 1),
        (host.planner_caller("a", "t").expect("box"), 1),
    ] {
        slow.running.store(false, Ordering::SeqCst);
        let ledger = caller.ledger.clone();
        let provider = caller.provider.clone();
        let call = tokio::spawn(async move {
            let token = ledger
                .begin(provider.adapter(), provider.protocol(), "m", "a", "t")
                .expect("begin");
            provider
                .complete(&kgraf_provider::Request::new("m", "hi", 10), &token)
                .await
                .expect("answer");
        });
        while !slow.running.load(Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert_eq!(shared.interactive_calls(), interactive);
        slow.release.notify_one();
        call.await.expect("no panic");
        assert_eq!(shared.interactive_calls(), 0, "released with the call");
    }
}
