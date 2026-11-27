//! The direct-message marks of the shown runs, derived from their change logs.
//!
//! A message the user sends to one work node is a row of the run's change log with
//! `source = direct` (the orchestrator writes it; this module only reads). The mark on
//! the node (`kgraf_galaxy::direct_marks`) is derived here from the record alone, so
//! the graph shows what the record says and nothing else.
//!
//! - A message not yet applied or refused is **open**; it shows for as long as it is.
//! - An applied message is **answered**, and a refused one **refused**. Both show while
//!   the contract is still open in the run, and go away when it closes (it is verified
//!   and no worker holds the message any more).
//! - A node with several messages shows the most urgent state: refused (the user must
//!   act), then open, then answered; the count is how many messages it shows.

use std::collections::HashMap;

use kgraf_galaxy::{DirectMark, DirectState, PlanNode};
use kgraf_orchestrator::StoredRun;
use kgraf_orchestrator::delta::{ChangeSource, ChangeState};
use kgraf_orchestrator::direct_change::direct_target;

use crate::run_view::{contract_key, shown_runs};

/// The state one message shows, or `None` when it is closed.
fn state_of(change: &ChangeState, contract_is_open: bool) -> Option<DirectState> {
    match change {
        ChangeState::Applied => contract_is_open.then_some(DirectState::Answered),
        ChangeState::Refused { .. } => contract_is_open.then_some(DirectState::Refused),
        ChangeState::Received
        | ChangeState::Planning
        | ChangeState::Answered
        | ChangeState::Pending { .. } => Some(DirectState::Open),
    }
}

/// How urgent a state is for the user: the order a node's mark takes.
fn urgency(s: DirectState) -> u8 {
    match s {
        DirectState::Refused => 2,
        DirectState::Open => 1,
        DirectState::Answered => 0,
    }
}

/// The marks of every work node the shown runs hold a direct message for, by the
/// node's key (`run/contract`).
pub fn derive(runs: &[StoredRun]) -> HashMap<String, DirectMark> {
    let mut out: HashMap<String, DirectMark> = HashMap::new();
    for r in shown_runs(runs) {
        for c in r
            .changes
            .iter()
            .filter(|c| c.source == ChangeSource::Direct)
        {
            let Some(target) = direct_target(&c.text) else {
                continue;
            };
            let open = r.contract(target).is_some();
            let Some(state) = state_of(&c.state, open) else {
                continue;
            };
            let mark = out
                .entry(contract_key(r.run.as_str(), target))
                .or_insert(DirectMark { state, count: 0 });
            mark.count += 1;
            if urgency(state) > urgency(mark.state) {
                mark.state = state;
            }
        }
    }
    out
}

/// Adds the state in words to the label of each marked node (COL-9: the dot's color
/// and shape are never the only signal).
pub fn label_nodes(plan: &mut [PlanNode], marks: &HashMap<String, DirectMark>) {
    for n in plan {
        if let Some(m) = marks.get(&n.key) {
            n.label.push_str(&format!(" | {}", m.tip()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_view::tests::{contract, stored};
    use kgraf_core::RunId;
    use kgraf_orchestrator::delta::RecordedChange;
    use kgraf_orchestrator::{ContractStatus, RunStateRecord};

    fn direct(record: &mut RunStateRecord, text: &str, state: ChangeState) {
        let n = u32::try_from(record.changes.len() + 1).unwrap_or(u32::MAX);
        let mut c = RecordedChange::received(n, ChangeSource::Direct, text, None, 0, 0);
        c.state = state;
        record.changes.push(c);
    }

    fn record() -> RunStateRecord {
        let mut r = RunStateRecord::new(RunId::new("r1"), "build it", 0);
        r.open_contracts
            .push(contract("c1", ContractStatus::Dispatched, &["w1"]));
        r
    }

    #[test]
    fn a_message_waiting_for_the_work_is_open() {
        let mut r = record();
        direct(&mut r, "[to contract c1] use tabs", ChangeState::Received);
        let m = derive(&[stored(r)]);
        assert_eq!(
            m.get("r1/c1"),
            Some(&DirectMark {
                state: DirectState::Open,
                count: 1
            })
        );
    }

    #[test]
    fn an_applied_message_is_answered_while_the_contract_is_open() {
        let mut r = record();
        direct(&mut r, "[to contract c1] use tabs", ChangeState::Applied);
        let m = derive(&[stored(r)]);
        assert_eq!(m["r1/c1"].state, DirectState::Answered);
    }

    #[test]
    fn a_refused_message_needs_the_user_and_beats_open_and_answered() {
        let mut r = record();
        direct(&mut r, "[to contract c1] a", ChangeState::Applied);
        direct(&mut r, "[to contract c1] b", ChangeState::Received);
        direct(
            &mut r,
            "[to contract c1] c",
            ChangeState::Refused {
                reason: "conflict".into(),
            },
        );
        let m = derive(&[stored(r)]);
        assert_eq!(
            m["r1/c1"],
            DirectMark {
                state: DirectState::Refused,
                count: 3
            }
        );
    }

    #[test]
    fn the_mark_goes_away_when_the_contract_closes() {
        let mut r = record();
        direct(&mut r, "[to contract c1] use tabs", ChangeState::Applied);
        assert!(derive(&[stored(r.clone())]).contains_key("r1/c1"));
        // The contract is verified: no longer open in the record.
        r.open_contracts.clear();
        r.verified_contracts.push("c1".into());
        assert!(derive(&[stored(r)]).is_empty());
    }

    #[test]
    fn a_follow_up_for_verified_work_shows_open_until_it_is_applied() {
        let mut r = RunStateRecord::new(RunId::new("r1"), "build it", 0);
        r.verified_contracts.push("c1".into());
        direct(
            &mut r,
            "A direct message from the user for contract `c1`, which is verified: add a test",
            ChangeState::Received,
        );
        assert_eq!(
            derive(&[stored(r.clone())])["r1/c1"].state,
            DirectState::Open
        );
        r.changes[0].state = ChangeState::Applied;
        assert!(derive(&[stored(r)]).is_empty());
    }

    #[test]
    fn a_change_that_is_not_direct_or_names_no_node_leaves_no_mark() {
        let mut r = record();
        let c = RecordedChange::received(1, ChangeSource::Change, "[to contract c1] x", None, 0, 0);
        r.changes.push(c);
        direct(&mut r, "use tabs everywhere", ChangeState::Received);
        assert!(derive(&[stored(r)]).is_empty());
    }

    #[test]
    fn the_label_gets_the_state_in_words() {
        let mut r = record();
        direct(&mut r, "[to contract c1] use tabs", ChangeState::Received);
        let marks = derive(&[stored(r)]);
        let mut plan = vec![PlanNode {
            key: "r1/c1".into(),
            state: kgraf_galaxy::WorkState::InFlight,
            label: "c1: in flight".into(),
            blocked_by: Vec::new(),
            asks: 0,
            parent: None,
        }];
        label_nodes(&mut plan, &marks);
        assert_eq!(plan[0].label, "c1: in flight | 1 direct message: open");
    }
}
