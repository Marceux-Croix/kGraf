//! Which rate-limit totals still need a trace record.
//!
//! A route's limiter keeps running totals (`waited_ms`, `waits`). A record
//! written only when the run ends is lost when the process is killed first,
//! which is how a time-limited benchmark run ends. The loop therefore writes a
//! record each time a worker finishes and a total moved, and once more at the
//! run's end. Each record carries the route's running total, so a reader takes
//! the largest `waited_ms` per route and a repeated write is harmless.

use crate::trace::RouteWaits;
use std::collections::BTreeMap;

/// The totals last written, per route.
#[derive(Debug, Default)]
pub struct RateLimitSnapshots {
    written: BTreeMap<String, (u64, u64)>,
}

impl RateLimitSnapshots {
    /// The routes in `now` that waited and whose totals differ from the last
    /// ones written. Marks them written.
    pub fn changed(&mut self, now: Vec<RouteWaits>) -> Vec<RouteWaits> {
        let mut out = Vec::new();
        for w in now {
            if w.waited_ms == 0 && w.waits == 0 {
                continue;
            }
            let totals = (w.waited_ms, w.waits);
            if self.written.get(&w.route) == Some(&totals) {
                continue;
            }
            self.written.insert(w.route.clone(), totals);
            out.push(w);
        }
        out
    }
}

#[cfg(test)]
#[path = "rate_limit_snapshots_tests.rs"]
mod tests;
