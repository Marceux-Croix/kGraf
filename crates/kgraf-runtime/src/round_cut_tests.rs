use super::*;
use kgraf_provider::{Ledger, Settlement};
use kgraf_tools::CancellationToken;

const REAP: Duration = Duration::from_millis(100);

/// A round that ends before the cut keeps its result, and its cancel is not
/// tripped.
#[tokio::test]
async fn a_round_that_ends_in_time_keeps_its_result() {
    let cut_at = Instant::now() + Duration::from_secs(5);
    let on_cut = CancellationToken::new();
    assert_eq!(
        under_cut(cut_at, REAP, on_cut.clone(), async { 7 }).await,
        Ok(7)
    );
    assert!(!on_cut.is_cancelled());
}

/// A round stalled on something no deadline races (here, a wait that never
/// ends) is dropped at the cut plus the reap window, within a small bound,
/// and the ledger row it had open settles cancelled, not unreconciled.
/// Without the stop flag set before the drop the row would be unreconciled.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stalled_round_is_dropped_at_the_cut_and_its_row_settles_cancelled() {
    let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
    let opened = Arc::new(std::sync::Mutex::new(None));
    let started = Instant::now();
    let cut_at = started + Duration::from_millis(200);
    let round = {
        let (ledger, opened) = (ledger.clone(), opened.clone());
        async move {
            // Held open across the wait, as a round holds its call's row.
            let token = ledger
                .begin("test", kgraf_core::Protocol::Inclusive, "m", "w1", "t1")
                .expect("begin");
            *opened.lock().expect("lock") = Some(token.id().clone());
            std::future::pending::<()>().await;
            token.id().clone()
        }
    };
    let on_cut = CancellationToken::new();
    assert_eq!(
        under_cut(cut_at, REAP, on_cut.clone(), round).await,
        Err(Overran)
    );
    let took = started.elapsed();
    assert!(took >= Duration::from_millis(300), "{took:?}");
    assert!(took < Duration::from_millis(800), "cut late: {took:?}");
    assert!(on_cut.is_cancelled(), "the round's cancel is tripped first");
    let id = opened
        .lock()
        .expect("lock")
        .clone()
        .expect("a row was opened");
    let row = ledger.call(&id).expect("read").expect("row");
    assert_eq!(row.settlement, Settlement::Cancelled);
}

/// A round that stops through its cancel at the cut (a tool call that kills
/// its process group when its token is cancelled) ends inside the reap
/// window and keeps its result rather than being dropped. Without the cancel
/// tripped at the cut it would be dropped, its own stop path never run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_round_that_stops_on_its_cancel_ends_inside_the_reap_window() {
    let cut_at = Instant::now() + Duration::from_millis(100);
    let on_cut = CancellationToken::new();
    let token = on_cut.child_token();
    let round = async move {
        token.cancelled().await;
        "stopped through its own path"
    };
    assert_eq!(
        under_cut(cut_at, REAP, on_cut, round).await,
        Ok("stopped through its own path")
    );
}
