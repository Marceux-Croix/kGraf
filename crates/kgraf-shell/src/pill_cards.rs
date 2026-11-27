//! Which pinned card a click on a stage pill opens (STG-DRAW-8, CMP-CARD-5).
//!
//! A pill stands for work items, named by plan key. The cards pinned below the graph are
//! the failure cards (each keyed by the failure) and the approval cards (each keyed
//! `ask:<id>`). This maps the first to the second, most urgent first: failures come
//! before approvals, as the cards are laid out. The layout flashes every card listed and
//! scrolls to the first.

use crate::projects::Failure;
use kgraf_orchestrator::PendingAsk;

/// The keys of every pinned card a pill that stands for `plan_keys` covers: failure
/// cards first, then approval cards, each group in the order of `plan_keys`. Empty when
/// no pinned card belongs to any of them.
pub fn card_keys(plan_keys: &[String], failures: &[Failure], asks: &[PendingAsk]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |key: String| {
        if !out.contains(&key) {
            out.push(key);
        }
    };
    for key in plan_keys {
        if let Some((run, gate)) = key.split_once("/gate/") {
            let prefix = format!("gate:{run}/{gate}@");
            for f in failures.iter().filter(|f| f.key.starts_with(&prefix)) {
                push(f.key.clone());
            }
        }
    }
    for key in plan_keys {
        for a in asks.iter().filter(|a| &a.task == key) {
            push(format!("ask:{}", a.id));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(key: &str) -> Failure {
        Failure {
            key: key.into(),
            words: String::new(),
            dismissable: true,
        }
    }

    fn ask(id: u64, task: &str) -> PendingAsk {
        PendingAsk {
            id,
            worker: "w".into(),
            task: task.into(),
            tool: "t".into(),
            question: String::new(),
            asked_by: String::new(),
            input: String::new(),
            raised_at_ms: 0,
        }
    }

    #[test]
    fn a_failed_gate_lists_its_failure_card_before_any_approval() {
        let keys = vec!["r1/c1".to_owned(), "r1/gate/g".to_owned()];
        let failures = [failure("gate:r1/other@5"), failure("gate:r1/g@9")];
        let asks = [ask(7, "r1/c1")];
        assert_eq!(
            card_keys(&keys, &failures, &asks),
            vec!["gate:r1/g@9".to_owned(), "ask:7".to_owned()]
        );
    }

    #[test]
    fn a_pill_for_two_contracts_lists_both_approval_cards_in_pill_order() {
        let keys = vec!["r1/c2".to_owned(), "r1/c1".to_owned()];
        let asks = [ask(3, "r1/c1"), ask(4, "r1/c2"), ask(5, "r1/c9")];
        assert_eq!(card_keys(&keys, &[], &asks), vec!["ask:4", "ask:3"]);
    }

    #[test]
    fn one_card_is_listed_once() {
        let keys = vec!["r1/c1".to_owned(), "r1/c1".to_owned()];
        assert_eq!(card_keys(&keys, &[], &[ask(3, "r1/c1")]), vec!["ask:3"]);
    }

    #[test]
    fn a_pill_with_no_pinned_card_lists_nothing() {
        let keys = vec!["r1/c1".to_owned()];
        assert!(card_keys(&keys, &[failure("gate:r1/g@1")], &[]).is_empty());
    }
}
