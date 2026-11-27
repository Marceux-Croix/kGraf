//! A call's stated intent is recorded at `begin`, survives a reopen, leaves the
//! hash chain valid, and `calls_in_run` returns exactly one run's rows.

use kgraf_core::{Protocol, TokenUsage};
use kgraf_provider::{CallTrace, Ledger};

fn begin(ledger: &Ledger, task: &str, intent: Option<&str>) -> kgraf_core::CallId {
    let token = ledger
        .begin_traced(
            "a",
            Protocol::Additive,
            "m",
            "agent",
            task,
            CallTrace {
                kind: Some("worker_round".to_owned()),
                intent: intent.map(str::to_owned),
                ..CallTrace::default()
            },
        )
        .expect("begin");
    let id = token.id().clone();
    token
        .settle(
            &TokenUsage {
                uncached_input: 10,
                text_output: 5,
                ..TokenUsage::default()
            },
            None,
        )
        .expect("settle");
    id
}

#[test]
fn the_intent_is_stored_and_read_back_after_a_reopen() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("ledger.db");
    let (with, without) = {
        let ledger = Ledger::open(&path).expect("open");
        (
            begin(&ledger, "r/c1", Some("give the final answer")),
            begin(&ledger, "r/c1", None),
        )
    };
    let ledger = Ledger::open(&path).expect("reopen");
    let a = ledger.call(&with).expect("read").expect("row");
    let b = ledger.call(&without).expect("read").expect("row");
    assert_eq!(a.trace.intent.as_deref(), Some("give the final answer"));
    assert_eq!(b.trace.intent, None, "no stated purpose reads as none");
    ledger.verify().expect("the chain stays valid");
}

#[test]
fn calls_in_run_takes_the_run_and_its_tasks_and_no_other_run() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let own = begin(&ledger, "r1", None);
    let worker = begin(&ledger, "r1/c1", None);
    begin(&ledger, "r10/c1", None);
    begin(&ledger, "r1x", None);
    begin(&ledger, "r2/c1", None);
    let ids: Vec<_> = ledger
        .calls_in_run("r1")
        .expect("read")
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, vec![own, worker]);
}
