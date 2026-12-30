//! The occupancy hold: a dispatch waits, for a bounded time, while every live
//! worker is near its stop point (decision 0055 addendum).
//!
//! A worker at its stop point hands its remainder back, and the remainder runs
//! as a new worker that needs a slot. If every running worker is that full,
//! the slots are about to be asked for again. Starting a fresh work item first
//! would queue the remainders behind it. So the dispatch waits.
//!
//! Three rules keep the hold from stalling a run:
//!
//! 1. Nothing live means nothing to wait for: dispatch at once.
//! 2. One live worker below the threshold means capacity is not about to be
//!    asked for again: dispatch at once.
//! 3. A hold ends on its own after `max_hold_ms`. After that the gate stays
//!    open until the condition clears (a worker finishes or a less full one
//!    starts), so one stuck worker cannot hold the queue for ever.
//!
//! A contract that already waits on held work is never held: a re-split
//! remainder (its parent's leases stay held under the lineage root until it
//! settles), a merge-conflict resolver and a gate remediation. [`Exemption`]
//! names them, and [`OccupancyGate::decide`] takes it as input, so the verdict
//! depends on the contract as well as the board.
//!
//! This module is pure: the loop passes the board snapshot and the clock, and
//! traces the verdict.

use crate::occupancy::Occupancy;

/// The prefix of an occupancy hold's deferral detail in the trace.
pub const DETAIL_PREFIX: &str = "occupancy hold:";

/// Configuration of the hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoldPolicy {
    /// Percent of the stop point at which a worker counts as full. `None`
    /// turns the hold off.
    pub percent: Option<u64>,
    /// Longest one hold lasts, in milliseconds.
    pub max_hold_ms: i64,
}

/// Why a contract is never held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exemption {
    /// A re-split remainder: its lineage has more than the contract itself.
    Remainder,
    /// A merge-conflict resolver (decision 0073).
    Resolver,
    /// A remediation a gate produced.
    Remediation,
}

impl Exemption {
    /// The exemption of a contract with these facts, if any. A fresh contract's
    /// lineage is itself alone (length one); a remainder's is longer.
    pub fn of(lineage_len: usize, is_resolver: bool, is_remediation: bool) -> Option<Self> {
        if is_resolver {
            Some(Self::Resolver)
        } else if is_remediation {
            Some(Self::Remediation)
        } else if lineage_len > 1 {
            Some(Self::Remainder)
        } else {
            None
        }
    }
}

/// What the loop does with the next dispatch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Dispatch now.
    Dispatch,
    /// Wait. `new_episode` is true on the first verdict of a hold, so the loop
    /// traces the hold once.
    Hold {
        new_episode: bool,
        /// The live workers and their percent of the stop point, for the trace.
        live: Vec<(String, u64)>,
        percent: u64,
        until_ms: i64,
    },
    /// The hold reached its limit and the dispatch goes ahead. True once per
    /// hold, so the loop traces the end.
    Expired { held_ms: i64 },
}

/// The state of the current hold, if any.
#[derive(Debug, Default)]
pub struct OccupancyGate {
    since_ms: Option<i64>,
    expired: bool,
}

impl OccupancyGate {
    /// An exempt contract dispatches and leaves the state of any hold on the
    /// ordinary contracts untouched.
    pub fn decide(
        &mut self,
        now_ms: i64,
        live: &[Occupancy],
        policy: HoldPolicy,
        exempt: Option<Exemption>,
    ) -> Verdict {
        if exempt.is_some() {
            return Verdict::Dispatch;
        }
        let Some(percent) = policy.percent else {
            *self = Self::default();
            return Verdict::Dispatch;
        };
        // An unknown stop point is not full (`percent_of_stop` is `None`).
        let all_full = !live.is_empty()
            && live
                .iter()
                .all(|o| o.percent_of_stop().is_some_and(|p| p >= percent));
        if !all_full {
            *self = Self::default();
            return Verdict::Dispatch;
        }
        if self.expired {
            return Verdict::Dispatch;
        }
        let new_episode = self.since_ms.is_none();
        let since = *self.since_ms.get_or_insert(now_ms);
        let until_ms = since.saturating_add(policy.max_hold_ms.max(0));
        if now_ms >= until_ms {
            self.expired = true;
            return Verdict::Expired {
                held_ms: now_ms - since,
            };
        }
        Verdict::Hold {
            new_episode,
            live: live
                .iter()
                .map(|o| (o.worker.clone(), o.percent_of_stop().unwrap_or(0)))
                .collect(),
            percent,
            until_ms,
        }
    }
}

#[cfg(test)]
#[path = "occupancy_gate_tests.rs"]
mod tests;
