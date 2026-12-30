//! A begin future dropped inside a stop scope whose caller has stopped (a
//! worker round dropped at the run's time limit while its row was being
//! written) settles the row cancelled, by either half of the guard. Outside
//! a stopped scope it stays unreconciled (the tests in `accounting.rs`).

use super::*;
use std::sync::atomic::AtomicBool;

fn settlement_of_only_row(ledger: &Ledger) -> String {
    ledger.read_barrier();
    let calls = ledger.calls().expect("calls");
    assert_eq!(calls.len(), 1, "{calls:?}");
    let conn = ledger.conn.lock().unwrap_or_else(|p| p.into_inner());
    conn.query_row(
        "SELECT settlement FROM calls WHERE id = ?1",
        [calls[0].id.to_string()],
        |r| r.get(0),
    )
    .expect("row")
}

/// The writer's half: the caller is gone before the writer replies (the
/// writer is held off until the future is dropped), so the writer settles
/// the row, reading the scope's probe.
#[tokio::test]
async fn a_stopped_begin_dropped_before_the_writer_replies_settles_cancelled() {
    let dir = tempfile::tempdir().expect("dir");
    let ledger = Ledger::open(&dir.path().join("l.sqlite")).expect("open");
    let stopped = Arc::new(AtomicBool::new(false));
    let probe = stopped.clone();
    within_stop_scope(move || probe.load(Ordering::SeqCst), async {
        let _writer_held = ledger.conn.lock().expect("lock");
        let begin = ledger.begin_async("test", Protocol::Inclusive, "m", "a", "t");
        stopped.store(true, Ordering::SeqCst);
        drop(begin);
    })
    .await;
    assert_eq!(settlement_of_only_row(&ledger), "cancelled");
    assert!(ledger.verify().expect("verify").ok);
}

/// The future's half: the writer has replied, the id sits unread, and the
/// future's own guard settles the row, reading the probe it captured.
#[tokio::test]
async fn a_stopped_begin_dropped_after_the_writer_replied_settles_cancelled() {
    let dir = tempfile::tempdir().expect("dir");
    let ledger = Ledger::open(&dir.path().join("l.sqlite")).expect("open");
    let stopped = Arc::new(AtomicBool::new(false));
    let probe = stopped.clone();
    within_stop_scope(move || probe.load(Ordering::SeqCst), async {
        let begin = ledger.begin_async("test", Protocol::Inclusive, "m", "a", "t");
        ledger.read_barrier();
        stopped.store(true, Ordering::SeqCst);
        drop(begin);
    })
    .await;
    assert_eq!(settlement_of_only_row(&ledger), "cancelled");
    assert!(ledger.verify().expect("verify").ok);
}

/// In a scope whose caller has not stopped, a dropped begin is unreconciled,
/// as outside any scope: the probe, not the scope, decides.
#[tokio::test]
async fn a_begin_dropped_in_a_scope_that_did_not_stop_stays_unreconciled() {
    let dir = tempfile::tempdir().expect("dir");
    let ledger = Ledger::open(&dir.path().join("l.sqlite")).expect("open");
    within_stop_scope(|| false, async {
        let _writer_held = ledger.conn.lock().expect("lock");
        drop(ledger.begin_async("test", Protocol::Inclusive, "m", "a", "t"));
    })
    .await;
    assert_eq!(settlement_of_only_row(&ledger), "unreconciled");
}
