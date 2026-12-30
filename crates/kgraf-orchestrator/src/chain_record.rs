//! The `chain_collapsed` records a run's trace holds for a plan or change
//! not yet taken.
//!
//! A chain's record is written when the chain is merged, before the plan or
//! the change that holds it is saved. A process that ends between the two
//! leaves the record in the trace and nothing in the run record, so the
//! resumed run asks for the plan again and merges the same chain again. A
//! reader that counts merged chains would then count it twice.
//!
//! The records written since the last taken plan (`plan_accepted`) or
//! applied change (`change`, step `applied`) belong to an attempt that was
//! cut off or asked again before it was taken. A merge identical to one of them (same ids in the same order,
//! same route) is that attempt done again, and its record stands. A merge
//! that differs is new and is recorded. Records before the last taken plan
//! or change never match: a later plan or change that merges the same ids is
//! its own event.

//!
//! A re-plan renames every contract of its answer (`re<n>.<id>`) after the
//! chains are merged, so the old plan's ids are never reused. The records and
//! notices of a re-plan's chains name the renamed ids ([`renamed`]), the ids
//! its `plan_accepted` carries; [`replan_id`] is the one rename both use.

use crate::plan_chain::Outcome;
use crate::trace::TraceEvent;
use std::collections::BTreeSet;

/// The id a re-plan gives the contract its planner called `id`.
pub(crate) fn replan_id(replan: u32, id: &str) -> String {
    format!("re{replan}.{id}")
}

/// `outcome` with every contract id passed through `name`.
pub(crate) fn renamed(outcome: Outcome, name: impl Fn(&str) -> String) -> Outcome {
    let all = |ids: Vec<String>| ids.iter().map(|i| name(i)).collect();
    match outcome {
        Outcome::Collapsed {
            ids,
            route,
            projected_tokens,
            target_tokens,
        } => Outcome::Collapsed {
            ids: all(ids),
            route,
            projected_tokens,
            target_tokens,
        },
        Outcome::Kept { ids, reason } => Outcome::Kept {
            ids: all(ids),
            reason,
        },
        Outcome::LinkKept {
            chain,
            from,
            to,
            reason,
        } => Outcome::LinkKept {
            chain: all(chain),
            from: name(&from),
            to: name(&to),
            reason,
        },
    }
}

/// One merged chain as its record names it: the ids in order, head first,
/// and the route.
pub(crate) type ChainKey = (Vec<String>, String);

/// The chains recorded as merged after the last taken plan or applied
/// change in `events` (a run's trace, oldest first).
pub(crate) fn untaken_collapses(events: &[TraceEvent]) -> BTreeSet<ChainKey> {
    let start = events
        .iter()
        .rposition(|e| match e {
            TraceEvent::PlanAccepted { .. } => true,
            TraceEvent::Change { step, .. } => step == "applied",
            _ => false,
        })
        .map_or(0, |i| i + 1);
    events[start..]
        .iter()
        .filter_map(|e| match e {
            TraceEvent::ChainCollapsed { merged, route, .. } => {
                Some((merged.clone(), route.clone()))
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
#[path = "chain_record_tests.rs"]
mod tests;
