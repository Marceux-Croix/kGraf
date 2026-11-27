//! Interactive priority on a shared local server (decision 0100, section 3),
//! through the real loop with fake providers and no network: a line typed in
//! the box reaches the state machine (the reserved slot starts), and the run's
//! report says what the mechanism did, or why it was off.

mod support;

use kgraf_core::RunId;
use kgraf_orchestrator::local_priority::{PriorityConfig, SharedPriority};
use kgraf_orchestrator::{InboundKind, Orchestrator, RunStatus, channel_port};
use std::sync::Arc;
use std::time::Duration;
use support::*;

const WINDOW: u64 = 200_000;

/// Six slots fit the reserve in the 20% cap; the slowdown is set as the loop
/// would measure it.
fn in_force() -> Arc<SharedPriority> {
    let shared = SharedPriority::new(PriorityConfig {
        enabled: true,
        slots: Some(6),
        shared_local_route: true,
    });
    shared.set_slowdown(Some(12.0));
    shared
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_typed_line_starts_the_reserved_slot_and_the_report_says_what_it_did() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        move |_| plan.clone(),
        |_| SERVES.into(),
        Duration::from_millis(20),
    );
    let release = p.planner.hold("make a");
    let shared = in_force();
    assert_eq!(shared.decide().worker_limit, Some(6), "no input yet");

    let (port, mut client) = channel_port("box", Arc::new(|| {}));
    let mut cfg = config();
    cfg.local_priority = Some(shared.clone());
    let o = Orchestrator::new(cfg, p.services(WINDOW)).expect("orchestrator");
    o.attach_port(port);
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));
    until("the decompose call is held", || p.planner.calls() == 1).await;

    client
        .send(InboundKind::Note, "prefer small functions", 1)
        .expect("send");
    until("the line reached the state machine", || {
        shared.decide().worker_limit == Some(5)
    })
    .await;
    release.add_permits(1);

    let report = run.await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let said = report
        .notices
        .iter()
        .find(|n| n.starts_with("interactive priority on the local server"))
        .unwrap_or_else(|| panic!("no priority line: {:?}", report.notices));
    assert!(said.contains("reserved slot"), "{said}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_setting_on_with_nothing_shared_says_why_it_was_off_and_off_says_nothing() {
    for on in [true, false] {
        let dir = tempfile::tempdir().expect("dir");
        let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
        let p = Parts::open(
            dir.path(),
            move |_| plan.clone(),
            |_| SERVES.into(),
            Duration::from_millis(20),
        );
        let mut cfg = config();
        cfg.local_priority = on.then(|| {
            SharedPriority::new(PriorityConfig {
                enabled: true,
                slots: Some(4),
                shared_local_route: false,
            })
        });
        let o = Orchestrator::new(cfg, p.services(WINDOW)).expect("orchestrator");
        let report = o
            .start(RunId::new("r1"), "make a".into())
            .await
            .expect("run");
        let said: Vec<_> = report
            .notices
            .iter()
            .filter(|n| n.contains("interactive priority"))
            .collect();
        if on {
            assert_eq!(said.len(), 1, "{:?}", report.notices);
            assert!(said[0].contains("no local server shared"), "{}", said[0]);
        } else {
            assert!(said.is_empty(), "{said:?}");
        }
    }
}
