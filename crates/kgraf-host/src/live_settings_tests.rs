//! The live-change settings through the host: each one reaches the run and
//! changes what the run does, not only what the configuration holds.
//! `live_changes` decides whether a worker is offered the `direct_change`
//! report; `stay_attached` decides whether a completed run waits for the
//! session to close; `interactive_reserve` decides whether a worker call is
//! refused the last request of a burst. A child of `tests.rs`, for its
//! fixtures. How to run: `cargo test -p kgraf-host live_settings`.

use super::shortfall::{Script, Worker};
use super::*;

/// Run one instruction on a scripted worker with `config`, and say which
/// kinds of shortfall report the worker was offered.
async fn offered_kinds(live_changes: Option<bool>) -> Vec<String> {
    let (_dir, mut config) = project();
    config.routes = vec!["mine:llama3".into()];
    config.live_changes = live_changes;
    let script = Script::new(Worker::Writes);
    let host = Host::open(config)
        .expect("open")
        .with_route_provider("mine", script.clone())
        .expect("a used route");
    host.prepare(RunId::new("live-kinds"), None, &mut |_| {})
        .await
        .expect("prepare")
        .run(RunStart::Instruction("copy README.md to a.txt".into()))
        .await
        .expect("run");
    script
        .offered_shortfall_kinds()
        .expect("a worker request carried the report tool")
}

/// With live changes on the worker may report `direct_change`; off, it is the
/// two-kind tool. The setting reaches the tool the run's workers get.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_changes_decides_whether_a_worker_may_report_a_direct_change() {
    let off = offered_kinds(None).await;
    assert_eq!(off, ["permission", "instructions"], "off by default");
    assert_eq!(offered_kinds(Some(false)).await, off);
    assert_eq!(
        offered_kinds(Some(true)).await,
        ["permission", "instructions", "direct_change"]
    );
}

/// A run with live changes and `stay_attached` does not end when its work is
/// complete: it waits until the session is closed, then ends. Without
/// `stay_attached` the same run ends by itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stay_attached_keeps_a_completed_run_open_until_it_is_closed() {
    for attached in [false, true] {
        let (dir, mut config) = project();
        config.routes = vec!["mine:llama3".into()];
        config.verify = "test -f a.txt".into();
        config.live_changes = Some(true);
        config.stay_attached = attached.then_some(true);
        let root = config.root.clone();
        let host = Host::open(config)
            .expect("open")
            .with_route_provider("mine", Script::new(Worker::Writes))
            .expect("a used route");
        let id = format!("attached-{attached}");
        let prepared = host
            .prepare(RunId::new(&id), None, &mut |_| {})
            .await
            .expect("prepare");
        let handle = prepared.handle();
        let task =
            tokio::spawn(prepared.run(RunStart::Instruction("copy README.md to a.txt".into())));
        let trace = root.join(format!(".kgraf/runs/{id}/trace.jsonl"));
        let waiting = |text: &str| text.contains("the session stays open for changes");
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        // Wait until the run has either ended or said it is waiting.
        loop {
            let said = std::fs::read_to_string(&trace).is_ok_and(|t| waiting(&t));
            if said || task.is_finished() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the run did not settle"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        if attached {
            // Give an unwanted end time to show itself.
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert!(
                !task.is_finished(),
                "a completed attached run ended alone: {}",
                std::fs::read_to_string(&trace).unwrap_or_default()
            );
            handle.close().await;
        } else {
            let text = std::fs::read_to_string(&trace).unwrap_or_default();
            assert!(!waiting(&text), "a run not attached waited");
        }
        let outcome = tokio::time::timeout(Duration::from_secs(60), task)
            .await
            .expect("the run ends once closed")
            .expect("join");
        outcome.expect("run");
        drop(dir);
    }
}

/// The two results of one call a worker would make through the limiter.
async fn call_through(
    host: &Host,
    run: &RunId,
) -> std::result::Result<(), kgraf_provider::ProviderError> {
    let caller = host.caller(run).expect("caller");
    let token = caller
        .ledger
        .begin(
            caller.provider.adapter(),
            caller.provider.protocol(),
            "m",
            "a",
            "t",
        )
        .expect("begin");
    caller
        .provider
        .complete(&kgraf_provider::Request::new("m", "hi", 8), &token)
        .await
        .map(|_| ())
}

/// With the reserve on, workers stop one request short of the burst and the
/// user's own call takes the last one; with it off, workers take all six.
/// The setting reaches the shared limiter row through the host.
#[tokio::test]
async fn interactive_reserve_holds_the_last_request_of_a_burst_for_the_user() {
    use kgraf_provider::{Priority, ProviderError, within_priority};
    for reserve in [None, Some(false), Some(true)] {
        let store_dir = tempfile::tempdir().expect("store dir");
        let store_path = store_dir.path().join("rate-limits.sqlite3");
        let (_dir, mut config) = project();
        config.routes = vec!["mine:llama3".into()];
        // Six a minute, a burst of six, and a short wait before a refusal.
        config.rate_limits = vec!["mine=6/6@50".into()];
        config.interactive_reserve = reserve;
        let host = Host::open_with_rate_limit_store(config, Some(&store_path))
            .expect("open")
            .with_route_provider("mine", Arc::new(Counts(Default::default())))
            .expect("a used route");
        let run = RunId::new("reserve");
        for n in 0..5 {
            call_through(&host, &run)
                .await
                .unwrap_or_else(|e| panic!("{reserve:?}: worker call {n}: {e}"));
        }
        let sixth = call_through(&host, &run).await;
        if reserve == Some(true) {
            assert!(
                matches!(sixth, Err(ProviderError::RateLimited { .. })),
                "a worker took the user's request: {sixth:?}"
            );
            within_priority(Priority::Interactive, call_through(&host, &run))
                .await
                .expect("the reserve is the user's");
        } else {
            sixth.unwrap_or_else(|e| panic!("{reserve:?}: no reserve, so the sixth runs: {e}"));
        }
    }
}
