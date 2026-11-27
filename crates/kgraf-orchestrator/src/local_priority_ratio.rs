//! The overlapped-over-lone slowdown of one route, measured from finished
//! calls without the mechanism's own waits (decision 0100, section 3).
//!
//! A worker call held at its round boundary has an open ledger row while it
//! waits, and it records the wait as `queued_ms` once it starts. Counting
//! that row from its start would put the hold inside the call's latency and
//! would call every call that ran during the hold "overlapped" with a worker
//! that was only waiting. The ratio would then rise because of the hold, and
//! the hold would keep itself on. This module starts each call's span when
//! it was admitted: its start plus its recorded wait.
//!
//! Only finished calls are read, so a call still running is not yet a
//! reason to call another one overlapped; the next read sees it.

use crate::answer_wait::{LatencyHistory, RouteCall, SizeClass};
use crate::local_priority::overlap_slowdown;
use crate::route_speed::{RouteClass, RouteSpeed, WINDOW};
use kgraf_provider::{Ledger, RouteCallRow};

/// Spans that share no more than this are not an overlap. A wait is measured
/// from just after the row opened, so a call admitted the moment another one
/// ends can look a few milliseconds early.
const TOUCH_MS: i64 = 20;

/// When the call began to run on the server: its start plus its wait.
fn admitted_ms(row: &RouteCallRow) -> i64 {
    (row.started_ms + row.queued_ms.unwrap_or(0).max(0)).min(row.finished_ms)
}

/// The route's calls with the wait taken out of each latency and `overlapped`
/// set from the admitted spans of the rows given.
pub fn admitted_calls(rows: &[RouteCallRow]) -> Vec<RouteCall> {
    rows.iter()
        .enumerate()
        .map(|(i, row)| {
            let (from, to) = (admitted_ms(row), row.finished_ms);
            let overlapped = rows.iter().enumerate().any(|(j, other)| {
                let common = to.min(other.finished_ms) - from.max(admitted_ms(other));
                j != i && common > TOUCH_MS
            });
            let mut call = RouteCall::from_row(row);
            call.latency_ms = (to - from).max(0) as u64;
            call.queued_ms = None;
            call.overlapped = overlapped;
            call
        })
        .collect()
}

/// The ratio for `route`, or `None` when either side is not measured.
pub fn measured_slowdown(rows: &[RouteCallRow], route: &str) -> Option<f64> {
    let history = LatencyHistory {
        route_calls: admitted_calls(rows),
        ..LatencyHistory::default()
    };
    let speed = RouteSpeed::from_history(&history, route, RouteClass::Local, SizeClass::Small);
    overlap_slowdown(&speed)
}

/// Read `route`'s newest finished calls from the ledger and measure them.
pub fn read_slowdown(ledger: &Ledger, route: &str) -> Option<f64> {
    let rows = ledger.recent_route_calls(Some(route), WINDOW).ok()?;
    measured_slowdown(&rows, route)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kgraf_provider::Ledger;

    fn row(started: i64, finished: i64, queued: Option<i64>) -> RouteCallRow {
        RouteCallRow {
            route: "r".into(),
            call_kind: None,
            started_ms: started,
            finished_ms: finished,
            output_tokens: 10,
            ttft_ms: None,
            queued_ms: queued,
            http_status: None,
            retry_after_ms: None,
            counted: true,
            overlapped: true,
        }
    }

    /// Calls the planner made, each 1 s long, while workers sat held at the
    /// boundary: the workers started at the same time, waited the whole call
    /// and ran for 1 s after it. Nothing ran together.
    fn held_workers_only() -> Vec<RouteCallRow> {
        let mut rows = Vec::new();
        for k in 0..6 {
            let t = k * 100_000;
            rows.push(row(t, t + 1_000, None)); // the planner's call
            rows.push(row(t, t + 41_000, Some(1_000))); // a held worker call
            rows.push(row(t + 1, t + 41_001, Some(1_000))); // another
        }
        rows
    }

    #[test]
    fn calls_that_only_wait_together_are_not_overlapped_and_the_wait_is_not_latency() {
        let rows = held_workers_only();
        // As the ledger's own overlap test reads them, every row overlaps.
        assert!(rows.iter().all(|r| r.overlapped));
        let calls = admitted_calls(&rows);
        let planner: Vec<_> = calls.iter().filter(|c| c.latency_ms == 1_000).collect();
        assert_eq!(planner.len(), 6);
        assert!(planner.iter().all(|c| !c.overlapped), "lone: {planner:?}");
        // The held workers ran together with each other, for 40 s.
        let workers: Vec<_> = calls.iter().filter(|c| c.latency_ms == 40_000).collect();
        assert_eq!(workers.len(), 12);
        assert!(workers.iter().all(|c| c.overlapped));
    }

    #[test]
    fn a_real_overlap_is_still_slow_and_still_measured() {
        let mut rows = Vec::new();
        for k in 0..6 {
            let t = k * 100_000;
            rows.push(row(t, t + 4_000, None)); // lone: 4 s
            let u = t + 50_000;
            rows.push(row(u, u + 48_000, None)); // overlapped pair: 48 s each
            rows.push(row(u + 1_000, u + 49_000, None));
        }
        let ratio = measured_slowdown(&rows, "r").expect("measured");
        assert!((ratio - 12.0).abs() < 0.01, "{ratio}");
    }

    #[test]
    fn a_hold_does_not_turn_a_lone_route_into_a_slow_one() {
        // Planner calls of 4 s, lone. Workers wait 60 s at the boundary, then
        // run 4 s each, one at a time. With the wait counted, the workers
        // would look 15x slower than the lone calls.
        let mut rows = Vec::new();
        for k in 0..6 {
            let t = k * 200_000;
            rows.push(row(t, t + 4_000, None));
            rows.push(row(t, t + 68_000, Some(64_000)));
            rows.push(row(t + 100_000, t + 104_000, None));
        }
        let calls = admitted_calls(&rows);
        assert!(
            calls.iter().all(|c| c.latency_ms == 4_000 && !c.overlapped),
            "every call is a lone 4 s call: {calls:?}"
        );
        assert_eq!(measured_slowdown(&rows, "r"), None, "no overlapped side");
    }

    /// The read the loop's tick makes: real calls in a ledger, lone ones and
    /// overlapped ones, give the ratio that turns the mechanism on.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_ledger_read_measures_lone_and_overlapped_calls() {
        use kgraf_core::{Protocol, TokenUsage};
        use std::sync::Arc;
        use std::time::Duration;
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        let call = |ms: u64| {
            let ledger = ledger.clone();
            async move {
                let token = ledger
                    .begin("a", Protocol::Additive, "m", "agent", "task")
                    .expect("begin");
                token.record_route_async("r").await.expect("route");
                tokio::time::sleep(Duration::from_millis(ms)).await;
                let usage = TokenUsage {
                    uncached_input: 1,
                    text_output: 1,
                    ..TokenUsage::default()
                };
                token.settle(&usage, None).expect("settle");
            }
        };
        assert_eq!(read_slowdown(&ledger, "r"), None, "nothing measured yet");
        for _ in 0..6 {
            call(10).await;
        }
        assert_eq!(read_slowdown(&ledger, "r"), None, "no overlapped side yet");
        for _ in 0..3 {
            tokio::join!(call(150), call(150));
        }
        let ratio = read_slowdown(&ledger, "r").expect("both sides measured");
        assert!(ratio > crate::local_priority::OVERLAP_SLOWDOWN, "{ratio}");
    }
}
