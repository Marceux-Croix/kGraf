//! When the first contract of a streaming plan may start before the plan
//! ends (decision 0100, section 6): the rule, as pure functions over facts the
//! run reads.
//!
//! Two gates, each naming every condition it finds unmet:
//!
//! - [`call_gate`], once per planning call: the setting, plan review, a first
//!   plan, a planner that does not call model tools, a route with a recorded
//!   streamed exchange, and the route's cut rate.
//! - [`contract_gate`], per parsed contract, the five conditions of the
//!   decision: plan review is off (checked at the call), the contract has no
//!   `depends_on`, the sizer projects no split, no parsed contract writes its
//!   files, and the predicted rest of the call is longer than the dispatch
//!   overhead. A free worker slot is a sixth fact: a contract that cannot
//!   start now is not started.
//!
//! The cut rate is per planner route: a streamed contract the finished plan
//! changed or dropped is a cut. Past one cut in four starts, the route plans
//! as before until a measured plan says otherwise (the count is kept per
//! route in the run's graph meta).

use crate::plan::ContractSpec;
use crate::triage::DISPATCH_OVERHEAD_MS;

/// Starts a route needs before its cut rate counts: one early cut in two
/// starts says little.
pub const MIN_STARTS_FOR_RATE: u32 = 4;
/// The cut share a route may not pass: one in four.
pub const CUT_RATE_DENOMINATOR: u32 = 4;

/// Streamed starts and cuts seen on one planner route.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CutRate {
    pub started: u32,
    pub cut: u32,
}

impl CutRate {
    /// Whether the route's cut rate is past one in four, over enough starts.
    pub fn too_high(&self) -> bool {
        self.started >= MIN_STARTS_FOR_RATE && self.cut * CUT_RATE_DENOMINATOR > self.started
    }
}

/// What the call-level gate reads.
#[derive(Clone, Debug, Default)]
pub struct CallFacts {
    /// The setting resolved on (flag, run file, user setting).
    pub enabled: bool,
    /// Plan review would show the plan first.
    pub plan_review: bool,
    /// This is the run's first plan: not a split, a re-plan, a held plan's
    /// re-ask or a change.
    pub first_plan: bool,
    /// The planner may call model tools in this answer, which streams no
    /// plan.
    pub model_tools: bool,
    pub rate: CutRate,
    /// The planner route's id, for the reason text.
    pub route: String,
    /// A streamed exchange with the real service is recorded for the route.
    /// A route without one gets the complete call: its streaming path has
    /// not been seen to work.
    pub route_recorded: bool,
}

/// Every unmet call-level condition, with its reason. `Ok`: streaming may
/// start contracts in this call.
pub fn call_gate(f: &CallFacts) -> Result<(), Vec<String>> {
    let mut unmet = Vec::new();
    if !f.enabled {
        unmet.push("plan streaming is off (flag, run file or setting)".to_owned());
    }
    if f.plan_review {
        unmet.push(
            "plan review shows the plan first, so no worker starts before the yes".to_owned(),
        );
    }
    if !f.first_plan {
        unmet.push("this is not the run's first plan".to_owned());
    }
    if f.model_tools {
        unmet.push("the planner may call model tools, so its answer is not streamed".to_owned());
    }
    if !f.route_recorded {
        unmet.push(format!(
            "route `{}` has no recorded live streamed exchange, so the plan is asked as one \
             complete call",
            f.route
        ));
    }
    if f.rate.too_high() {
        unmet.push(format!(
            "{} of {} streamed contracts on this planner route were cut, more than one in {}",
            f.rate.cut, f.rate.started, CUT_RATE_DENOMINATOR
        ));
    }
    if unmet.is_empty() { Ok(()) } else { Err(unmet) }
}

/// What the per-contract gate reads.
#[derive(Clone, Debug)]
pub struct ContractFacts<'a> {
    pub spec: &'a ContractSpec,
    /// Files written by the contracts parsed before this one.
    pub earlier_writes: Vec<String>,
    /// The sizer projects a split for this contract.
    pub projects_split: bool,
    pub slot_free: bool,
    /// The planner call's predicted length, and how long it has run.
    pub predicted_call_ms: u64,
    pub elapsed_ms: u64,
    /// "measured from N calls" or "default for a hosted route".
    pub prediction_source: String,
}

/// Every unmet per-contract condition, with its reason. `Ok`: start it.
pub fn contract_gate(f: &ContractFacts<'_>) -> Result<(), Vec<String>> {
    let mut unmet = Vec::new();
    if !f.spec.depends_on.is_empty() {
        unmet.push(format!(
            "contract `{}` depends on {}",
            f.spec.id,
            f.spec.depends_on.join(", ")
        ));
    }
    if f.projects_split {
        unmet.push(format!(
            "the sizer projects a split of contract `{}`",
            f.spec.id
        ));
    }
    let overlap: Vec<&str> = f
        .spec
        .writes
        .iter()
        .map(|w| w.path.as_str())
        .filter(|p| f.earlier_writes.iter().any(|e| e == p))
        .collect();
    if !overlap.is_empty() {
        unmet.push(format!(
            "an earlier contract also writes {}",
            overlap.join(", ")
        ));
    }
    if f.spec.writes.is_empty() {
        unmet.push(format!(
            "contract `{}` declares no file it writes, so it has no write scope",
            f.spec.id
        ));
    }
    if !f.slot_free {
        unmet.push("no worker slot is free".to_owned());
    }
    let remaining = f.predicted_call_ms.saturating_sub(f.elapsed_ms);
    if remaining <= DISPATCH_OVERHEAD_MS {
        unmet.push(format!(
            "the call is predicted to end in {remaining} ms ({}, {} ms elapsed), not over the \
             {DISPATCH_OVERHEAD_MS} ms dispatch overhead",
            f.prediction_source, f.elapsed_ms
        ));
    }
    if unmet.is_empty() { Ok(()) } else { Err(unmet) }
}

/// Whether the started contract survives the finished plan: the plan holds a
/// contract with its id and every field equal. A contract the plan changed,
/// merged or dropped is cut.
pub fn survives(started: &ContractSpec, plan: &[ContractSpec]) -> bool {
    plan.iter().any(|s| s == started)
}
