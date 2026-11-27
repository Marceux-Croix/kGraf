//! A change's own streamed start, as the delta rules read it (decision 0100,
//! section 3, rule 7): the pure part. While a change's delta streams, an
//! added contract may start before the answer ends
//! (`orchestrator/delta_stream_hooks.rs`); the change then holds it as
//! [`RecordedChange::streamed`], or, once cut, in
//! [`RecordedChange::stream_cut`].
//!
//! ```text
//!   streamed add, in the form the delta adds it (added_form)
//!        |
//!   whole answer --holds the same add (streamed_index)--> kept: prepare reads
//!        |                                                 the record without it
//!        |no                                               (own_stream_view), and
//!        v                                                 apply_change keeps the
//!   cut: closed as superseded, its id in stream_cut        live contract for the add
//!        |
//!   the answer still adds that id --> a fresh contract whose worker takes a
//!                                     new id from the closure (renewals)
//! ```
//!
//! The started contract and its cut closures are the change's, not the plan
//! the change is made against: the model is not shown them on a re-ask, an
//! add under their id is not a taken id, and a dependency on such an id is
//! not one on closed work.

use crate::coordination::{ClosedContract, Closure};
use crate::delta::{AppliedOps, Prepared, RecordedChange, apply};
use crate::plan::{ContractSpec, PlanError};
use crate::run_state::RunStateRecord;

/// An added contract of change `number` as [`crate::delta::prepare`] adds
/// it: sanitized as a plan's, its `check` kept only with own checks on, its
/// id given the change's `d<n>.` prefix. A streamed add in this form is the
/// one the change applies when its whole answer holds the same.
pub fn added_form(
    raw: ContractSpec,
    number: u32,
    own_checks: bool,
) -> Result<ContractSpec, PlanError> {
    let mut s = crate::plan::sanitize_plan(vec![raw])?
        .into_iter()
        .next()
        .ok_or_else(|| PlanError::Invalid("an added contract with no spec".to_owned()))?;
    if !own_checks {
        s.check = None;
    }
    s.id = format!("d{number}.{}", s.id);
    Ok(s)
}

/// The position in `adds` (the answer's adds as written) of the streamed
/// contract: the add whose [`added_form`] equals it, field for field. `None`:
/// the answer changed it or dropped it, and it is cut.
pub fn streamed_index(
    streamed: &ContractSpec,
    adds: &[ContractSpec],
    number: u32,
    own_checks: bool,
) -> Option<usize> {
    adds.iter().position(|raw| {
        added_form(raw.clone(), number, own_checks).is_ok_and(|form| form == *streamed)
    })
}

/// Whether the answer still adds a contract under the streamed one's id,
/// changed: "changed" rather than "dropped" in the cut's reason.
pub fn adds_same_id(streamed: &ContractSpec, adds: &[ContractSpec], number: u32) -> bool {
    adds.iter()
        .any(|raw| format!("d{number}.{}", crate::plan::sanitize_id(&raw.id)) == streamed.id)
}

/// Whether a refusal of the whole answer names the streamed contract: the
/// final validation refused the answer because of it (an id it repeats, a
/// rule it breaks with a later add), not for another add of the answer.
pub fn refusal_names(why: &str, streamed: &ContractSpec) -> bool {
    why.contains(&format!("`{}`", streamed.id))
}

/// The words a re-ask adds when the change has a live started contract.
/// The re-ask's plan view does not show it ([`own_stream_view`]), so the
/// planner is told what runs and is given the add as it wrote it, so that a
/// keep is possible field for field ([`streamed_index`]).
pub fn keep_note(streamed: &ContractSpec, number: u32) -> String {
    let prefix = format!("d{number}.");
    let mut raw = streamed.clone();
    if let Some(id) = raw.id.strip_prefix(&prefix) {
        raw.id = id.to_owned();
    }
    let id = raw.id.clone();
    let spec = serde_json::to_string(&raw).unwrap_or_default();
    format!(
        "The added contract `{id}` is already running: it was started while your answer \
         streamed. To keep it, add it again exactly as before, field for field: {spec}. An add \
         under `{id}` that differs, or no add of it, stops it and its work is lost."
    )
}

/// A saved refusal without the words [`keep_note`] added: once the started
/// contract is cut, the planner must not be told it still runs.
pub fn without_keep_note(refusal: &str) -> &str {
    refusal
        .split_once("\nThe added contract `")
        .map_or(refusal, |(why, _)| why)
}

/// The record as change `change`'s own rules read it: without the contract
/// its answer started while it streamed, and without the closures of the
/// ones it cut. `None` when the change started nothing.
pub fn own_stream_view(record: &RunStateRecord, change: &RecordedChange) -> Option<RunStateRecord> {
    let live = change.streamed.as_ref().map(|s| s.id.as_str());
    if live.is_none() && change.stream_cut.is_empty() {
        return None;
    }
    let mut view = record.clone();
    view.open_contracts
        .retain(|c| Some(c.contract.as_str()) != live);
    view.coordination.closed.retain(|c| !is_own_cut(change, c));
    Some(view)
}

fn is_own_cut(change: &RecordedChange, c: &ClosedContract) -> bool {
    c.closure == Closure::Superseded && change.stream_cut.contains(&c.contract)
}

/// [`apply`] for a change that may have started a contract while it
/// streamed. The ops apply to [`own_stream_view`]; then the live contract
/// takes the place of the fresh copy its add opened (its worker runs on),
/// the cut closures go back to the record, and a fresh contract under a cut
/// id gets one renewal per cut, so its worker never takes a cut worker's id.
///
/// An error when the live contract is not added by `prepared` unchanged:
/// the caller cuts a streamed contract the answer does not hold before it
/// prepares, so this is a broken invariant, and nothing is applied.
pub fn apply_change(
    record: &mut RunStateRecord,
    prepared: &Prepared,
    run: &str,
    own_checks: bool,
    change: &RecordedChange,
) -> Result<AppliedOps, String> {
    let Some(mut view) = own_stream_view(record, change) else {
        return Ok(apply(record, prepared, run, own_checks, change.number));
    };
    let live = change
        .streamed
        .as_ref()
        .and_then(|s| record.contract(&s.id).cloned().map(|c| (s, c)));
    let cuts: Vec<ClosedContract> = record
        .coordination
        .closed
        .iter()
        .filter(|c| is_own_cut(change, c))
        .cloned()
        .collect();
    let done = apply(&mut view, prepared, run, own_checks, change.number);
    if let Some((spec, contract)) = live {
        let slot = view
            .open_contracts
            .iter_mut()
            .find(|c| c.contract == contract.contract)
            .filter(|_| view.plan_specs.get(&spec.id) == Some(spec));
        let Some(slot) = slot else {
            return Err(format!(
                "contract {} was started while change {} streamed, and the change does not add \
                 it unchanged",
                contract.contract, change.number
            ));
        };
        *slot = contract;
    }
    for c in &mut view.open_contracts {
        if done.added.contains(&c.contract) && change.stream_cut.contains(&c.contract) {
            let n = cuts.iter().filter(|k| k.contract == c.contract).count();
            c.renewals += u32::try_from(n).unwrap_or(u32::MAX);
        }
    }
    view.coordination.closed.extend(cuts);
    *record = view;
    Ok(done)
}
