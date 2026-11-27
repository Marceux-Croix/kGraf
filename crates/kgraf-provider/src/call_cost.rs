//! What one ledger row cost, by the same rules as [`crate::Ledger::spend_of`].
//!
//! A call's cost is one of four things, never a bare zero for the ones that are
//! not: priced, no spend (a failed call), no price entry, or not yet known
//! (in flight, unreconciled, or cut before the provider reported usage).

use kgraf_core::{ExactMoney, PriceTable};

use crate::accounting::{CallRecord, Settlement};

/// The cost of one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallCost {
    /// Priced from the table, exactly (sum these, then round once).
    Priced(ExactMoney),
    /// The call failed: no spend.
    NoSpend,
    /// The call used tokens but the table has no price for its route and model
    /// (a local model, or one never priced). Never read as zero.
    Unpriced,
    /// The spend is not known yet: in flight, unreconciled, or cancelled
    /// before any usage was reported.
    Unknown,
}

impl CallRecord {
    /// This row's cost under `prices`. The same classification as
    /// [`crate::Ledger::spend_of`], so a sum over rows equals it.
    pub fn cost(&self, prices: &PriceTable) -> CallCost {
        match self.settlement {
            Settlement::Counted => {}
            Settlement::Cancelled if !self.usage.is_empty() => {}
            Settlement::Failed => return CallCost::NoSpend,
            _ => return CallCost::Unknown,
        }
        match prices.cost_exact_on(self.route.as_deref(), &self.model, &self.usage) {
            Ok(cost) => CallCost::Priced(cost),
            Err(_) => CallCost::Unpriced,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ledger;
    use kgraf_core::{CallId, ModelPrice, Protocol, TokenUsage};

    fn usage(input: u64, output: u64) -> TokenUsage {
        TokenUsage {
            uncached_input: input,
            text_output: output,
            ..TokenUsage::default()
        }
    }

    fn prices() -> PriceTable {
        let mut t = PriceTable::new();
        t.set(
            "priced",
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

    /// One row per settlement kind and model; the per-row classification, summed,
    /// equals `spend_of`'s total and its unknown list.
    #[test]
    fn row_costs_sum_to_spend_of() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let begin = |model: &str| {
            ledger
                .begin("a", Protocol::Additive, model, "ag", "t")
                .expect("begin")
        };
        let mut ids: Vec<CallId> = Vec::new();
        let t = begin("priced");
        ids.push(t.id().clone());
        t.settle(&usage(1000, 200), None).expect("settle");
        let t = begin("local-model");
        ids.push(t.id().clone());
        t.settle(&usage(500, 50), None).expect("settle");
        let t = begin("priced");
        ids.push(t.id().clone());
        t.fail().expect("fail");
        let t = begin("priced");
        ids.push(t.id().clone());
        std::mem::forget(t); // left in flight
        let table = prices();
        let rows: Vec<CallRecord> = ids
            .iter()
            .map(|i| ledger.call(i).expect("read").expect("row"))
            .collect();
        let costs: Vec<CallCost> = rows.iter().map(|r| r.cost(&table)).collect();
        assert!(matches!(costs[0], CallCost::Priced(_)));
        assert_eq!(costs[1], CallCost::Unpriced);
        assert_eq!(costs[2], CallCost::NoSpend);
        assert_eq!(costs[3], CallCost::Unknown);
        let mut exact = ExactMoney::ZERO;
        for c in &costs {
            if let CallCost::Priced(m) = c {
                exact += *m;
            }
        }
        let spend = ledger.spend_of(&ids, &table).expect("spend");
        assert_eq!(exact.to_money(), spend.total);
        let unknown: Vec<CallId> = rows
            .iter()
            .zip(&costs)
            .filter(|(_, c)| matches!(c, CallCost::Unpriced | CallCost::Unknown))
            .map(|(r, _)| r.id.clone())
            .collect();
        assert_eq!(unknown, spend.unknown);
    }
}
