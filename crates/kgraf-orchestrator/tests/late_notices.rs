//! Notices the host starts beside a run (the TLS key exchange check): a
//! notice posted while the run runs is traced and reported, and one still
//! open when the run ends is said then with its unfinished sentence. The run
//! never waits for them.

mod support;

use kgraf_core::RunId;
use kgraf_orchestrator::{LateNotices, Orchestrator, RunStatus, TraceEvent, TraceLog};
use std::time::Duration;
use support::*;

const WINDOW: u64 = 200_000;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn late_notices_are_traced_and_reported_and_an_open_one_is_said_at_the_end() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        move |_| plan.clone(),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let late = LateNotices::new();
    let posted = late.expect("posted: unfinished".into());
    // Never posted: stands for a handshake that does not answer.
    let _stuck = late.expect("stuck.example.test was not checked: the run ended first".into());
    late.post_now("address unknown for route `bedrock`".into());
    // Posted before the loop's first turn, so the order is fixed; a post from
    // another thread is covered in the unit tests.
    posted.post("TLS to host one: hybrid group negotiated".into());

    let report = Orchestrator::new(config(), p.services(WINDOW))
        .expect("orchestrator")
        .with_late_notices(late.clone())
        .start(RunId::new("r1"), "build a".into())
        .await
        .expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");

    let expected = [
        "TLS to host one: hybrid group negotiated",
        "stuck.example.test was not checked: the run ended first",
        "address unknown for route `bedrock`",
    ];
    for sentence in expected {
        assert!(
            report.notices.iter().any(|n| n.contains(sentence)),
            "{sentence} reported: {:?}",
            report.notices
        );
    }
    let events = TraceLog::open(&dir.path().join("runs/r1/trace.jsonl"))
        .await
        .expect("trace")
        .load()
        .await
        .expect("load");
    for sentence in expected {
        assert!(
            events.iter().any(|e| matches!(e,
                TraceEvent::Notice { detail, .. } if detail.contains(sentence))),
            "{sentence} traced"
        );
    }
    assert_eq!(late.pending(), 0, "every slot was said");
}
