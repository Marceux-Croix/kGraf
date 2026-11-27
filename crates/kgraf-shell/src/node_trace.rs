//! The calls behind each work node, read from the ledger.
//!
//! A contract's calls carry its task id, `<run>/<contract>`, which is also its
//! work-node key (`run_view::contract_key`). This module groups a run's ledger
//! rows by that id and words each one with the galaxy's [`NodeTrace`]. Every row
//! is listed: nothing is sampled, and each cost is classified by
//! `CallRecord::cost`, the rule `Ledger::spend_of` uses, so the node's figures
//! equal the ledger's. A call on a model with no price entry reads "unpriced"
//! (or "local, unpriced" on a local route), never `$0`.
//!
//! The read is one indexed range query per shown run, at most once per
//! [`INTERVAL`], on the frame that asks.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kgraf_core::PriceTable;
use kgraf_galaxy::{NodeTrace, TraceCost, TraceLine};
use kgraf_provider::{CallCost, CallRecord, Ledger};

/// The least time between two ledger reads.
pub const INTERVAL: Duration = Duration::from_secs(1);

/// Whether `route` runs on this machine (needs no credential).
pub fn route_is_local(route: Option<&str>) -> bool {
    route
        .and_then(|r| kgraf_fleet::entry(r).ok())
        .is_some_and(|e| !e.requires_credential)
}

/// One row as a trace line. `prices` is `None` when the price table could not
/// be read: a call that would be priced then reads "not yet known", not a
/// guess.
pub fn line_of(row: &CallRecord, prices: Option<&PriceTable>) -> TraceLine {
    let cost = match prices {
        Some(p) => match row.cost(p) {
            CallCost::Priced(m) => TraceCost::Priced(m),
            CallCost::NoSpend => TraceCost::NoSpend,
            CallCost::Unpriced => TraceCost::Unpriced {
                local: route_is_local(row.route.as_deref()),
            },
            CallCost::Unknown => TraceCost::Unknown,
        },
        None if row.settlement == kgraf_provider::Settlement::Failed => TraceCost::NoSpend,
        None => TraceCost::Unknown,
    };
    TraceLine {
        route: row.route.clone().unwrap_or_else(|| row.adapter.clone()),
        kind: row.trace.kind.clone(),
        intent: row.trace.intent.clone(),
        input_tokens: row.usage.total_input(),
        output_tokens: row.usage.total_output(),
        cost,
        started_ms: row.started_ms,
        duration_ms: row.finished_ms.map(|f| f - row.started_ms),
    }
}

/// The rows of `run` grouped into one trace per contract task. The run's own
/// calls (task `run`, the planner's) belong to no work node and are left out.
pub fn traces_of(
    run: &str,
    rows: &[CallRecord],
    prices: Option<&PriceTable>,
) -> HashMap<String, NodeTrace> {
    let mut out: HashMap<String, NodeTrace> = HashMap::new();
    for row in rows {
        let task = row.task_id.as_str();
        if task == run || !task.starts_with(&format!("{run}/")) {
            continue;
        }
        out.entry(task.to_owned())
            .or_default()
            .lines
            .push(line_of(row, prices));
    }
    out
}

/// Reads and remembers the traces of the shown runs, at most once per
/// [`INTERVAL`].
#[derive(Default)]
pub struct TraceReader {
    read_at: Option<Instant>,
    last: HashMap<String, NodeTrace>,
}

impl TraceReader {
    /// The traces of `runs` when they changed since the last call, else `None`.
    /// Does not read before [`INTERVAL`] has passed since the last read.
    pub fn poll(
        &mut self,
        ledger: &Arc<Ledger>,
        prices: Option<&PriceTable>,
        runs: &[&str],
    ) -> Option<HashMap<String, NodeTrace>> {
        if self.read_at.is_some_and(|t| t.elapsed() < INTERVAL) {
            return None;
        }
        self.read_at = Some(Instant::now());
        let mut all = HashMap::new();
        for run in runs {
            match ledger.calls_in_run(run) {
                Ok(rows) => all.extend(traces_of(run, &rows, prices)),
                // A read that fails keeps what the node showed; the next read
                // tries again.
                Err(_) => return None,
            }
        }
        (all != self.last).then(|| {
            self.last = all.clone();
            all
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kgraf_core::{ModelPrice, Protocol, TokenUsage};
    use kgraf_provider::CallTrace;

    fn prices() -> PriceTable {
        let mut t = PriceTable::new();
        t.set(
            "hosted",
            ModelPrice {
                uncached_input: 3_000_000,
                cache_read: 300_000,
                cache_write: 3_750_000,
                output: 15_000_000,
                reasoning: 15_000_000,
            },
        );
        t
    }

    fn call(ledger: &Ledger, model: &str, task: &str, intent: Option<&str>, input: u64, out: u64) {
        let token = ledger
            .begin_traced(
                "a",
                Protocol::Additive,
                model,
                "worker",
                task,
                CallTrace {
                    kind: Some("worker_round".to_owned()),
                    intent: intent.map(str::to_owned),
                    ..CallTrace::default()
                },
            )
            .expect("begin");
        token
            .settle(
                &TokenUsage {
                    uncached_input: input,
                    text_output: out,
                    ..TokenUsage::default()
                },
                None,
            )
            .expect("settle");
    }

    /// A node's trace equals the ledger's rows for that contract: the same count,
    /// the same token sums, the same priced total as `spend_of`.
    #[test]
    fn a_nodes_trace_equals_the_ledger_rows_for_its_contract() {
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        call(
            &ledger,
            "hosted",
            "r1/c1",
            Some("work on the task"),
            1000,
            200,
        );
        call(
            &ledger,
            "hosted",
            "r1/c1",
            Some("give the final answer"),
            500,
            100,
        );
        call(&ledger, "hosted", "r1/c2", None, 7, 7);
        call(&ledger, "hosted", "r1", Some("plan"), 9, 9);
        call(&ledger, "hosted", "r10/c1", None, 3, 3);
        let table = prices();
        let mut reader = TraceReader::default();
        let traces = reader.poll(&ledger, Some(&table), &["r1"]).expect("traces");
        assert_eq!(
            traces.len(),
            2,
            "the run's own calls and other runs are not nodes"
        );
        let t = &traces["r1/c1"];
        let rows: Vec<_> = ledger
            .calls_in_run("r1")
            .expect("rows")
            .into_iter()
            .filter(|r| r.task_id == "r1/c1")
            .collect();
        assert_eq!(t.lines.len(), rows.len());
        let in_sum: u64 = rows.iter().map(|r| r.usage.total_input()).sum();
        let out_sum: u64 = rows.iter().map(|r| r.usage.total_output()).sum();
        assert_eq!(t.tokens(), in_sum + out_sum);
        let ids: Vec<_> = rows.iter().map(|r| r.id.clone()).collect();
        let spend = ledger.spend_of(&ids, &table).expect("spend");
        assert!(spend.unknown.is_empty());
        assert_eq!(t.priced(), spend.total);
        assert_eq!(t.lines[0].intent.as_deref(), Some("work on the task"));
        assert_eq!(t.lines[1].intent.as_deref(), Some("give the final answer"));
        assert!(t.card_text().contains("give the final answer"));
        // Unchanged rows give no second update inside the interval.
        assert!(reader.poll(&ledger, Some(&table), &["r1"]).is_none());
    }

    #[test]
    fn a_call_with_no_price_reads_unpriced_never_zero_dollars() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        call(&ledger, "unknown-model", "r1/c1", None, 100, 10);
        let rows = ledger.calls_in_run("r1").expect("rows");
        let traces = traces_of("r1", &rows, Some(&prices()));
        let t = &traces["r1/c1"];
        assert_eq!(t.lines[0].cost, TraceCost::Unpriced { local: false });
        assert_eq!(t.cost_text(), "unpriced");
        assert!(!t.card_text().contains('$'));
    }

    #[test]
    fn a_local_route_reads_local_unpriced() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        call(&ledger, "llama", "r1/c1", None, 100, 10);
        let mut rows = ledger.calls_in_run("r1").expect("rows");
        let local = kgraf_fleet::CATALOG
            .iter()
            .find(|e| !e.requires_credential)
            .expect("the catalog has a local route")
            .id;
        rows[0].route = Some(local.to_owned());
        let traces = traces_of("r1", &rows, Some(&prices()));
        assert_eq!(traces["r1/c1"].cost_text(), "local, unpriced");
    }

    #[test]
    fn an_unreadable_price_table_never_invents_a_cost() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        call(&ledger, "hosted", "r1/c1", None, 100, 10);
        let rows = ledger.calls_in_run("r1").expect("rows");
        let traces = traces_of("r1", &rows, None);
        assert_eq!(traces["r1/c1"].lines[0].cost, TraceCost::Unknown);
    }
}
