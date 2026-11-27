//! The calls made for one work node, as the node shows them: the ledger's rows
//! for that contract, one line each, and a one-line summary for its label.
//!
//! This module only holds and words the rows. The shell reads them from the
//! ledger and classifies each cost (`kgraf_provider::CallRecord::cost`), so the
//! figures shown are the ledger's own: every call is listed, tokens are summed
//! as stored, and a call with no price entry is never shown as zero cost
//! (STG-NUM-1 style: say what is unknown).

use std::collections::HashMap;

use kgraf_core::{ExactMoney, Money};

use crate::project::ProjectModel;

/// What one call cost, as the node says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceCost {
    /// Priced from the price table.
    Priced(ExactMoney),
    /// A failed call: no spend.
    NoSpend,
    /// Tokens used, no price entry. `local` marks a model that runs on this
    /// machine, worded "local, unpriced"; a hosted one is just "unpriced".
    Unpriced { local: bool },
    /// Not known yet: in flight, unreconciled, or cut before usage was reported.
    Unknown,
}

/// One ledger row for a contract, in the fields the node shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceLine {
    /// The catalog route id the call went to, or the wire adapter when the row
    /// has no route.
    pub route: String,
    /// The call kind (`worker_round`, `compaction`, ...), if the row has one.
    pub kind: Option<String>,
    /// Why the call was made, from the row's intent field.
    pub intent: Option<String>,
    /// All input tokens: uncached, cache read and cache write.
    pub input_tokens: u64,
    /// All output tokens: text and reasoning.
    pub output_tokens: u64,
    pub cost: TraceCost,
    pub started_ms: i64,
    /// `None` while the call has not finished.
    pub duration_ms: Option<i64>,
}

/// The calls made for one work node, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeTrace {
    pub lines: Vec<TraceLine>,
}

/// `n` with thousands separators: `12345` is `12,345`.
pub(crate) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn duration_text(ms: i64) -> String {
    format!("{:.1} s", ms.max(0) as f64 / 1000.0)
}

impl TraceCost {
    /// The words for one call's cost.
    pub fn text(self) -> String {
        match self {
            TraceCost::Priced(m) => m.to_money().to_string(),
            TraceCost::NoSpend => "failed, no spend".to_owned(),
            TraceCost::Unpriced { local: true } => "local, unpriced".to_owned(),
            TraceCost::Unpriced { local: false } => "unpriced".to_owned(),
            TraceCost::Unknown => "cost not yet known".to_owned(),
        }
    }
}

impl TraceLine {
    /// One line: kind and intent, route, tokens, cost, time.
    pub fn text(&self) -> String {
        let what = match (&self.kind, &self.intent) {
            (Some(k), Some(i)) => format!("{k}: {i}"),
            (Some(k), None) => k.clone(),
            (None, Some(i)) => i.clone(),
            (None, None) => "call".to_owned(),
        };
        let time = match self.duration_ms {
            Some(ms) => duration_text(ms),
            None => "running".to_owned(),
        };
        format!(
            "{what} | {} | {} in, {} out | {} | {time}",
            self.route,
            grouped(self.input_tokens),
            grouped(self.output_tokens),
            self.cost.text(),
        )
    }
}

impl NodeTrace {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Input tokens plus output tokens over every call.
    pub fn tokens(&self) -> u64 {
        self.lines
            .iter()
            .map(|l| l.input_tokens + l.output_tokens)
            .sum()
    }

    /// The priced spend, summed exactly and rounded once, as the ledger sums it.
    pub fn priced(&self) -> Money {
        let mut sum = ExactMoney::ZERO;
        for l in &self.lines {
            if let TraceCost::Priced(m) = l.cost {
                sum += m;
            }
        }
        sum.to_money()
    }

    /// The total cost in words. Calls with no price are named, not added as zero:
    /// "local, unpriced" when every call was, "$0.012 + 2 unpriced" when some were.
    pub fn cost_text(&self) -> String {
        let count =
            |pred: &dyn Fn(TraceCost) -> bool| self.lines.iter().filter(|l| pred(l.cost)).count();
        let priced = count(&|c| matches!(c, TraceCost::Priced(_)));
        let local = count(&|c| matches!(c, TraceCost::Unpriced { local: true }));
        let hosted = count(&|c| matches!(c, TraceCost::Unpriced { local: false }));
        let unknown = count(&|c| matches!(c, TraceCost::Unknown));
        let mut parts = Vec::new();
        if priced > 0 {
            parts.push(self.priced().to_string());
        }
        if local > 0 && hosted == 0 {
            parts.push("local, unpriced".to_owned());
        } else if hosted > 0 && local == 0 && priced == 0 {
            parts.push("unpriced".to_owned());
        } else if local + hosted > 0 {
            parts.push(format!("{} unpriced", local + hosted));
        }
        if unknown > 0 {
            parts.push(format!("{unknown} not yet known"));
        }
        if parts.is_empty() {
            "no spend".to_owned()
        } else {
            parts.join(" + ")
        }
    }

    /// The summary on the node's label: call count, tokens, cost.
    pub fn summary(&self) -> String {
        let n = self.lines.len();
        format!(
            "{n} call{}, {} tokens, {}",
            if n == 1 { "" } else { "s" },
            grouped(self.tokens()),
            self.cost_text()
        )
    }

    /// The full trace for the node's card: a header, then one line per call.
    pub fn card_text(&self) -> String {
        let mut out = format!("calls: {}", self.summary());
        for l in &self.lines {
            out.push_str("\n  ");
            out.push_str(&l.text());
        }
        out
    }
}

/// The trace of the work node drawn at `slot`, when it has calls.
pub fn trace_for<'a>(
    traces: &'a HashMap<String, NodeTrace>,
    model: &ProjectModel,
    slot: u32,
) -> Option<&'a NodeTrace> {
    let key = &model.plan_at(slot)?.key;
    traces.get(key).filter(|t| !t.is_empty())
}

/// A work node's label with its trace summary after it.
pub fn labeled(label: &str, trace: Option<&NodeTrace>) -> String {
    match trace {
        Some(t) => format!("{label} | {}", t.summary()),
        None => label.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(cost: TraceCost, input: u64, output: u64) -> TraceLine {
        TraceLine {
            route: "kimi".to_owned(),
            kind: Some("worker_round".to_owned()),
            intent: Some("give the final answer".to_owned()),
            input_tokens: input,
            output_tokens: output,
            cost,
            started_ms: 1,
            duration_ms: Some(1500),
        }
    }

    #[test]
    fn a_line_names_kind_intent_route_tokens_cost_and_time() {
        let l = line(TraceCost::Unpriced { local: true }, 12_345, 6);
        assert_eq!(
            l.text(),
            "worker_round: give the final answer | kimi | 12,345 in, 6 out | local, unpriced | 1.5 s"
        );
    }

    #[test]
    fn an_unfinished_call_says_running() {
        let mut l = line(TraceCost::Unknown, 1, 0);
        l.duration_ms = None;
        assert!(l.text().ends_with("cost not yet known | running"));
    }

    #[test]
    fn unpriced_is_never_dollars() {
        let t = NodeTrace {
            lines: vec![line(TraceCost::Unpriced { local: true }, 10, 5)],
        };
        assert_eq!(t.cost_text(), "local, unpriced");
        assert_eq!(t.summary(), "1 call, 15 tokens, local, unpriced");
        assert!(!t.card_text().contains('$'));
    }

    #[test]
    fn a_mix_names_each_part() {
        let t = NodeTrace {
            lines: vec![
                line(TraceCost::Priced(ExactMoney::default()), 1, 1),
                line(TraceCost::Unpriced { local: false }, 1, 1),
                line(TraceCost::Unknown, 1, 1),
            ],
        };
        let words = t.cost_text();
        assert!(words.contains("1 unpriced"), "{words}");
        assert!(words.contains("1 not yet known"), "{words}");
    }

    #[test]
    fn grouping_handles_the_edges() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }
}
