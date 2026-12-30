use super::*;

fn w(route: &str, waited_ms: u64, waits: u64) -> RouteWaits {
    RouteWaits {
        route: route.into(),
        waited_ms,
        waits,
    }
}

#[test]
fn a_route_is_reported_when_its_totals_move_and_not_when_they_repeat() {
    let mut s = RateLimitSnapshots::default();
    assert!(
        s.changed(vec![w("a", 0, 0)]).is_empty(),
        "no wait, no record"
    );
    assert_eq!(s.changed(vec![w("a", 100, 1)]), vec![w("a", 100, 1)]);
    assert!(s.changed(vec![w("a", 100, 1)]).is_empty(), "same totals");
    assert_eq!(
        s.changed(vec![w("a", 250, 2), w("b", 5, 1)]),
        vec![w("a", 250, 2), w("b", 5, 1)]
    );
}
