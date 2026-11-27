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
//! - [`delta_call_gate`], once per delta call (section 3, rule 7): the same
//!   setting, route and cut rate, an accepted plan, a mode that does not ask
//!   before the change's adds apply, and one start per change. Each added
//!   contract then meets [`contract_gate`]; a delta's adds are never
//!   pre-split, so the split condition is not read for them.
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
    route_unmet(&f.route, f.route_recorded, f.rate, &mut unmet);
    if unmet.is_empty() { Ok(()) } else { Err(unmet) }
}

/// The route's conditions, shared by a plan and a delta: a recorded
/// streamed exchange, and a cut rate not past one in four. The rate is one
/// per planner route: a plan's cuts and a delta's count together.
fn route_unmet(route: &str, recorded: bool, rate: CutRate, unmet: &mut Vec<String>) {
    if !recorded {
        unmet.push(format!(
            "route `{route}` has no recorded live streamed exchange, so the plan is asked as one \
             complete call"
        ));
    }
    if rate.too_high() {
        unmet.push(format!(
            "{} of {} streamed contracts on this planner route were cut, more than one in {}",
            rate.cut, rate.started, CUT_RATE_DENOMINATOR
        ));
    }
}

/// What the call-level gate of a delta (a change's `replan_delta` call)
/// reads. The setting, the route and its cut rate are the plan's; the rest
/// is the delta's own (decision 0100, section 3, rule 7).
#[derive(Clone, Debug, Default)]
pub struct DeltaCallFacts {
    /// The plan-streaming setting resolved on: one setting governs both.
    pub enabled: bool,
    pub rate: CutRate,
    pub route: String,
    pub route_recorded: bool,
    /// The run's plan is accepted. Plan review's Change re-plans a plan the
    /// user has not said yes to, so no worker starts on it.
    pub plan_accepted: bool,
    /// The permission mode may ask before this change applies: it asks for
    /// some class of change that is not covered by the user's own words
    /// (under every mode but Orchestrator decides and Bypass, a cutting
    /// change asks even when the user typed it). The class is known only from
    /// the whole answer, after the start, so no worker starts before a yes
    /// the answer may need.
    pub add_asks: bool,
    /// A contract was started early for this change already, in this process
    /// or before a restart. One start per change.
    pub started_before: bool,
}

/// Every unmet condition of a delta call, with its reason. `Ok`: an added
/// contract may start while the delta streams.
pub fn delta_call_gate(f: &DeltaCallFacts) -> Result<(), Vec<String>> {
    let mut unmet = Vec::new();
    if !f.enabled {
        unmet.push("plan streaming is off (flag, run file or setting)".to_owned());
    }
    route_unmet(&f.route, f.route_recorded, f.rate, &mut unmet);
    if !f.plan_accepted {
        unmet
            .push("the plan is not accepted yet, so no worker starts on a change to it".to_owned());
    }
    if f.add_asks {
        unmet.push(
            "the permission mode may ask before this change applies (its class is known only \
             from the whole answer), so no worker starts before the yes"
                .to_owned(),
        );
    }
    if f.started_before {
        unmet.push("a contract was started early for this change already".to_owned());
    }
    if unmet.is_empty() { Ok(()) } else { Err(unmet) }
}

/// The predicted length of a delta call with no measured one: decision
/// 0100's first-run default per 1,000 output tokens (hosted 20 s, local
/// 15 s), times the call's output cap.
pub fn delta_default_ms(local: bool, cap: u32) -> u64 {
    let per_thousand: u64 = if local { 15_000 } else { 20_000 };
    per_thousand.saturating_mul(u64::from(cap)) / 1_000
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
