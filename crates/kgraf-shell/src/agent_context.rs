//! One agent's context breakdown, from its ledger rows and its transcript
//! record. See `kgraf_galaxy::context_breakdown` for what is exact and why.
//!
//! The input size of a request is `usage.total_input()` as the ledger stores
//! it. Nothing here counts characters or runs a tokenizer.

use kgraf_galaxy::{ContextBreakdown, ReasoningTokens, SliceCount};
use kgraf_provider::{CallRecord, Settlement};

use crate::worker_record::WorkerRecord;

/// The call kind of a worker's model request.
pub const WORKER_ROUND: &str = "worker_round";

/// Whether the row's usage is final and non-empty: a settled request, or a
/// cancelled one that reported partial usage.
pub fn is_settled(row: &CallRecord) -> bool {
    matches!(row.settlement, Settlement::Counted | Settlement::Cancelled) && !row.usage.is_empty()
}

/// Whether the row is a request not yet counted: in flight, unreconciled, or
/// cancelled before any usage. A failed call (no spend) is not pending.
pub fn is_pending(row: &CallRecord) -> bool {
    row.settlement != Settlement::Failed && !is_settled(row)
}

/// The worker-round rows of `agent`, in ledger order.
pub fn rounds_of<'a>(rows: &'a [CallRecord], agent: &str) -> Vec<&'a CallRecord> {
    rows.iter()
        .filter(|r| r.agent_id == agent && r.trace.kind.as_deref() == Some(WORKER_ROUND))
        .collect()
}

/// The breakdown over `rows` (one agent's worker rounds, oldest first), or
/// `None` while no request has settled.
pub fn breakdown_of(
    rows: &[&CallRecord],
    record: Option<&WorkerRecord>,
) -> Option<ContextBreakdown> {
    let settled: Vec<&CallRecord> = rows.iter().copied().filter(|r| is_settled(r)).collect();
    let first = settled.first()?;
    let pending = rows.iter().filter(|r| is_pending(r)).count() as u32;
    let inputs: Vec<u64> = settled.iter().map(|r| r.usage.total_input()).collect();
    let (mut added, mut removed) = (0u64, 0u64);
    for w in inputs.windows(2) {
        if w[1] >= w[0] {
            added += w[1] - w[0];
        } else {
            removed += w[0] - w[1];
        }
    }
    let reasoning = if settled
        .iter()
        .any(|r| r.usage.unsplit_reasoning_chars.is_some())
    {
        ReasoningTokens::NotReported
    } else {
        ReasoningTokens::Reported(settled.iter().map(|r| r.usage.reasoning_output).sum())
    };
    Some(ContextBreakdown {
        requests: settled.len() as u32,
        pending,
        opening: first.usage.total_input(),
        now: inputs.last().copied().unwrap_or(0),
        peak: inputs.iter().copied().max().unwrap_or(0),
        added,
        removed,
        output: settled.iter().map(|r| r.usage.total_output()).sum(),
        reasoning,
        slices: record
            .and_then(|r| r.slices)
            .map(|(given, left_out)| SliceCount { given, left_out }),
        tool_results: record.map_or(0, |r| r.results),
    })
}

#[cfg(test)]
pub(crate) mod fixtures {
    //! Ledger rows for tests of the overlays.
    use kgraf_core::{Protocol, TokenUsage};
    use kgraf_provider::{CallRecord, CallTrace, Ledger};

    /// Settles one worker round on `agent` for `task` and returns the stored row.
    pub fn round(ledger: &Ledger, agent: &str, task: &str, usage: TokenUsage) -> CallRecord {
        let token = ledger
            .begin_traced(
                "a",
                Protocol::Additive,
                "m",
                agent,
                task,
                CallTrace {
                    kind: Some(super::WORKER_ROUND.to_owned()),
                    ..CallTrace::default()
                },
            )
            .expect("begin");
        let id = token.id().clone();
        token.settle(&usage, None).expect("settle");
        ledger
            .calls_in_run(task.split('/').next().unwrap_or(task))
            .expect("rows")
            .into_iter()
            .find(|r| r.id == id)
            .expect("row")
    }

    pub fn usage(input: u64, output: u64, reasoning: u64) -> TokenUsage {
        TokenUsage {
            uncached_input: input,
            text_output: output,
            reasoning_output: reasoning,
            ..TokenUsage::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{round, usage};
    use super::*;
    use kgraf_provider::Ledger;

    /// The figures are the ledger's own: opening is the first request's input,
    /// added and removed are the rises and falls, output and reasoning are sums.
    #[test]
    fn the_breakdown_equals_the_ledger_rows() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let rows = [
            round(&ledger, "w1", "r/c", usage(8_000, 100, 40)),
            round(&ledger, "w1", "r/c", usage(9_500, 200, 60)),
            round(&ledger, "w1", "r/c", usage(3_000, 50, 0)),
            round(&ledger, "w1", "r/c", usage(3_400, 70, 10)),
        ];
        let refs: Vec<&CallRecord> = rows.iter().collect();
        let record = WorkerRecord {
            results: 3,
            slices: Some((4, 1)),
            ..WorkerRecord::default()
        };
        let b = breakdown_of(&refs, Some(&record)).expect("breakdown");
        assert_eq!(b.requests, 4);
        assert_eq!(b.opening, rows[0].usage.total_input());
        assert_eq!(b.now, rows[3].usage.total_input());
        assert_eq!(b.peak, 9_500);
        assert_eq!(b.added, (9_500 - 8_000) + (3_400 - 3_000));
        assert_eq!(b.removed, 9_500 - 3_000);
        assert_eq!(
            b.output,
            rows.iter().map(|r| r.usage.total_output()).sum::<u64>()
        );
        assert_eq!(b.reasoning, ReasoningTokens::Reported(110));
        assert_eq!(b.tool_results, 3);
        assert_eq!(
            b.slices,
            Some(SliceCount {
                given: 4,
                left_out: 1
            })
        );
        // The sum identity: the opening plus rises minus falls is the context now.
        assert_eq!(b.opening + b.added - b.removed, b.now);
    }

    #[test]
    fn reasoning_text_without_a_count_is_not_reported_not_zero() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let mut u = usage(100, 10, 0);
        u.unsplit_reasoning_chars = Some(40);
        let row = round(&ledger, "w1", "r/c", u);
        let b = breakdown_of(&[&row], None).expect("breakdown");
        assert_eq!(b.reasoning, ReasoningTokens::NotReported);
        assert_eq!(b.slices, None);
    }

    #[test]
    fn an_unsettled_request_is_pending_and_no_figures_before_one_settles() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let settled = round(&ledger, "w1", "r/c", usage(500, 5, 0));
        let _open = ledger
            .begin_traced(
                "a",
                kgraf_core::Protocol::Additive,
                "m",
                "w1",
                "r/c",
                kgraf_provider::CallTrace {
                    kind: Some(WORKER_ROUND.to_owned()),
                    ..Default::default()
                },
            )
            .expect("begin");
        let rows = ledger.calls_in_run("r").expect("rows");
        let mine = rounds_of(&rows, "w1");
        assert_eq!(mine.len(), 2);
        let b = breakdown_of(&mine, None).expect("breakdown");
        assert_eq!((b.requests, b.pending), (1, 1));
        assert_eq!(b.now, settled.usage.total_input());
        let only_open: Vec<&CallRecord> = mine.iter().copied().filter(|r| is_pending(r)).collect();
        assert!(breakdown_of(&only_open, None).is_none());
    }
}
