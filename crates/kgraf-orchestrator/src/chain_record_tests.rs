use super::*;

fn collapsed(ids: &[&str], route: &str) -> TraceEvent {
    TraceEvent::ChainCollapsed {
        at_ms: 1,
        contract: ids[0].to_owned(),
        merged: ids.iter().map(|i| (*i).to_owned()).collect(),
        route: route.to_owned(),
        projected_tokens: 10,
        target_tokens: 100,
    }
}

fn accepted() -> TraceEvent {
    TraceEvent::PlanAccepted {
        at_ms: 2,
        revision: 1,
        contracts: Vec::new(),
        interfaces: Vec::new(),
        notices: Vec::new(),
    }
}

fn change(step: &str) -> TraceEvent {
    TraceEvent::Change {
        at_ms: 3,
        number: 1,
        step: step.to_owned(),
        class: None,
        detail: String::new(),
    }
}

fn key(ids: &[&str], route: &str) -> ChainKey {
    (
        ids.iter().map(|i| (*i).to_owned()).collect(),
        route.to_owned(),
    )
}

#[test]
fn a_record_with_no_taken_plan_after_it_is_untaken() {
    let events = [collapsed(&["a", "b"], "r")];
    assert_eq!(
        untaken_collapses(&events),
        BTreeSet::from([key(&["a", "b"], "r")])
    );
}

#[test]
fn a_taken_plan_closes_the_records_before_it() {
    let events = [collapsed(&["a", "b"], "r"), accepted()];
    assert!(untaken_collapses(&events).is_empty());
}

#[test]
fn an_applied_change_closes_the_records_before_it_and_other_steps_do_not() {
    let events = [accepted(), collapsed(&["x", "y"], "r"), change("applied")];
    assert!(untaken_collapses(&events).is_empty());
    let events = [accepted(), collapsed(&["x", "y"], "r"), change("answered")];
    assert_eq!(
        untaken_collapses(&events),
        BTreeSet::from([key(&["x", "y"], "r")])
    );
}

#[test]
fn only_the_records_after_the_last_taken_plan_count() {
    let events = [
        collapsed(&["a", "b"], "r"),
        accepted(),
        collapsed(&["c", "d"], "r"),
        collapsed(&["e", "f"], "s"),
    ];
    assert_eq!(
        untaken_collapses(&events),
        BTreeSet::from([key(&["c", "d"], "r"), key(&["e", "f"], "s")])
    );
}

#[test]
fn a_re_plan_names_every_id_of_an_outcome_and_nothing_else() {
    let name = |id: &str| replan_id(2, id);
    assert_eq!(replan_id(1, "a"), "re1.a");
    let ids = |v: &[&str]| v.iter().map(|i| (*i).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        renamed(
            Outcome::Collapsed {
                ids: ids(&["a", "b"]),
                route: "r".into(),
                projected_tokens: 1,
                target_tokens: 2,
            },
            name
        ),
        Outcome::Collapsed {
            ids: ids(&["re2.a", "re2.b"]),
            route: "r".into(),
            projected_tokens: 1,
            target_tokens: 2,
        }
    );
    assert_eq!(
        renamed(
            Outcome::Kept {
                ids: ids(&["a", "b"]),
                reason: "a b".into(),
            },
            name
        ),
        Outcome::Kept {
            ids: ids(&["re2.a", "re2.b"]),
            reason: "a b".into(),
        }
    );
    assert_eq!(
        renamed(
            Outcome::LinkKept {
                chain: ids(&["a", "b", "c"]),
                from: "a".into(),
                to: "b".into(),
                reason: "why".into(),
            },
            name
        ),
        Outcome::LinkKept {
            chain: ids(&["re2.a", "re2.b", "re2.c"]),
            from: "re2.a".into(),
            to: "re2.b".into(),
            reason: "why".into(),
        }
    );
}

#[test]
fn the_key_holds_the_order_and_the_route() {
    let events = [collapsed(&["a", "b"], "r")];
    let found = untaken_collapses(&events);
    assert!(!found.contains(&key(&["b", "a"], "r")));
    assert!(!found.contains(&key(&["a", "b"], "s")));
}
