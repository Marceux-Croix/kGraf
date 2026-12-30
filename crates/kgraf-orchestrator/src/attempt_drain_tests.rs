use super::*;

/// A drain stalled on a write (here, one that never ends) stops at the cut
/// plus the grace, within a small bound, and says it was cut short. Without
/// the bound it would wait on the write for good.
#[tokio::test]
async fn a_stalled_drain_stops_at_the_cut() {
    let started = Instant::now();
    let cut = started + Duration::from_millis(100);
    let short = tokio::time::timeout(
        Duration::from_secs(5),
        bounded(Some(cut), std::future::pending::<()>()),
    )
    .await
    .expect("the drain was bounded");
    let took = started.elapsed();
    assert!(short);
    assert!(took >= Duration::from_millis(100) + DRAIN_GRACE, "{took:?}");
    assert!(
        took < Duration::from_millis(100) + DRAIN_GRACE + Duration::from_millis(400),
        "{took:?}"
    );
}

/// A drain that ends before the cut is not cut short, and without a cut a
/// drain runs to its end.
#[tokio::test]
async fn a_drain_that_ends_runs_to_its_end() {
    let cut = Instant::now() + Duration::from_secs(5);
    assert!(!bounded(Some(cut), async {}).await);
    let ran = std::sync::atomic::AtomicBool::new(false);
    assert!(
        !bounded(None, async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            ran.store(true, std::sync::atomic::Ordering::SeqCst);
        })
        .await
    );
    assert!(ran.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn the_cut_short_note_is_recognized() {
    let note = cut_short_note(std::path::Path::new("runs/r1/w1.jsonl"));
    assert!(is_cut_short(&note), "{note}");
    assert!(!is_cut_short("transcript x: a torn last line was dropped"));
}
