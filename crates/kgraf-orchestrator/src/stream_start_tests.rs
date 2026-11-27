//! The streamed-start rule ([`crate::stream_start`]): each condition alone
//! refuses, every refusal names its reason, and the cut rate turns a route
//! off past one in four.

use crate::plan::ContractSpec;
use crate::run_state::WriteTarget;
use crate::stream_start::{
    CallFacts, ContractFacts, CutRate, DeltaCallFacts, MIN_STARTS_FOR_RATE, call_gate,
    contract_gate, delta_call_gate, delta_default_ms, survives,
};

fn spec(id: &str, write: &str, deps: &[&str]) -> ContractSpec {
    ContractSpec {
        id: id.into(),
        instruction: format!("do {id}"),
        acceptance: format!("{write} exists"),
        writes: vec![WriteTarget {
            path: write.into(),
            node: None,
        }],
        depends_on: deps.iter().map(|d| (*d).to_owned()).collect(),
        slices: Vec::new(),
        tools: Vec::new(),
        route: None,
        attempts: 1,
        task_kind: None,
        check: None,
    }
}

/// One change to a met set of call facts.
type Change = Box<dyn Fn(&mut CallFacts)>;

fn call_ok() -> CallFacts {
    CallFacts {
        enabled: true,
        plan_review: false,
        first_plan: true,
        model_tools: false,
        rate: CutRate::default(),
        route: "anthropic".into(),
        route_recorded: true,
    }
}

fn facts(spec: &ContractSpec) -> ContractFacts<'_> {
    ContractFacts {
        spec,
        earlier_writes: Vec::new(),
        projects_split: false,
        slot_free: true,
        predicted_call_ms: 20_000,
        elapsed_ms: 2_000,
        prediction_source: "measured from 6 calls".into(),
    }
}

#[test]
fn a_call_with_every_condition_met_streams() {
    assert!(call_gate(&call_ok()).is_ok());
}

#[test]
fn each_call_condition_alone_refuses_and_names_its_reason() {
    let cases: [(&str, Change); 6] = [
        ("off", Box::new(|f| f.enabled = false)),
        ("plan review", Box::new(|f| f.plan_review = true)),
        ("first plan", Box::new(|f| f.first_plan = false)),
        ("model tools", Box::new(|f| f.model_tools = true)),
        ("cut", Box::new(|f| f.rate = CutRate { started: 8, cut: 3 })),
        ("recorded", Box::new(|f| f.route_recorded = false)),
    ];
    for (word, change) in cases {
        let mut f = call_ok();
        change(&mut f);
        let reasons = call_gate(&f).expect_err(word);
        assert_eq!(reasons.len(), 1, "{word}: {reasons:?}");
        assert!(
            reasons[0].to_lowercase().contains(word),
            "{word}: {reasons:?}"
        );
    }
    let mut all = call_ok();
    all.enabled = false;
    all.plan_review = true;
    assert_eq!(call_gate(&all).expect_err("two").len(), 2);
}

/// Past one cut in four starts, over enough starts, the route is off; at one
/// in four, or on too few starts, it is not.
#[test]
fn the_cut_rate_turns_a_route_off_past_one_in_four() {
    let rate = |started, cut| CutRate { started, cut };
    assert!(!rate(8, 2).too_high(), "exactly one in four is allowed");
    assert!(rate(8, 3).too_high());
    assert!(rate(4, 2).too_high());
    assert!(
        !rate(MIN_STARTS_FOR_RATE - 1, MIN_STARTS_FOR_RATE - 1).too_high(),
        "too few starts say little"
    );
    assert!(!rate(0, 0).too_high());
}

#[test]
fn an_independent_first_contract_with_time_left_starts() {
    let s = spec("c1", "src/a.rs", &[]);
    assert!(contract_gate(&facts(&s)).is_ok());
}

#[test]
fn each_contract_condition_alone_refuses_and_names_its_reason() {
    let dependent = spec("c2", "src/b.rs", &["c1"]);
    let reasons = contract_gate(&facts(&dependent)).expect_err("depends_on");
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(reasons[0].contains("depends on c1"), "{reasons:?}");

    let s = spec("c1", "src/a.rs", &[]);
    let mut f = facts(&s);
    f.projects_split = true;
    let reasons = contract_gate(&f).expect_err("split");
    assert!(reasons[0].contains("split"), "{reasons:?}");

    let mut f = facts(&s);
    f.earlier_writes = vec!["src/a.rs".into()];
    let reasons = contract_gate(&f).expect_err("overlap");
    assert!(
        reasons[0].contains("earlier contract also writes src/a.rs"),
        "{reasons:?}"
    );

    let mut f = facts(&s);
    f.slot_free = false;
    let reasons = contract_gate(&f).expect_err("slot");
    assert!(reasons[0].contains("no worker slot"), "{reasons:?}");

    // The call is nearly over: the remaining time is not over the overhead.
    let mut f = facts(&s);
    f.elapsed_ms = 19_000;
    let reasons = contract_gate(&f).expect_err("time");
    assert!(reasons[0].contains("dispatch overhead"), "{reasons:?}");
    assert!(reasons[0].contains("measured from 6 calls"), "{reasons:?}");

    let mut none = spec("c1", "src/a.rs", &[]);
    none.writes.clear();
    let reasons = contract_gate(&facts(&none)).expect_err("no writes");
    assert!(reasons[0].contains("no file it writes"), "{reasons:?}");
}

/// One change to a met set of delta call facts.
type DeltaChange = Box<dyn Fn(&mut DeltaCallFacts)>;

fn delta_ok() -> DeltaCallFacts {
    DeltaCallFacts {
        enabled: true,
        rate: CutRate::default(),
        route: "anthropic".into(),
        route_recorded: true,
        plan_accepted: true,
        add_asks: false,
        started_before: false,
    }
}

/// The delta call's gate: the plan's setting and route conditions, and the
/// delta's own; each alone refuses and names its reason.
#[test]
fn each_delta_call_condition_alone_refuses_and_names_its_reason() {
    assert!(delta_call_gate(&delta_ok()).is_ok());
    let cases: [(&str, DeltaChange); 6] = [
        ("off", Box::new(|f| f.enabled = false)),
        ("cut", Box::new(|f| f.rate = CutRate { started: 8, cut: 3 })),
        ("recorded", Box::new(|f| f.route_recorded = false)),
        ("not accepted", Box::new(|f| f.plan_accepted = false)),
        ("may ask", Box::new(|f| f.add_asks = true)),
        ("already", Box::new(|f| f.started_before = true)),
    ];
    for (word, change) in cases {
        let mut f = delta_ok();
        change(&mut f);
        let reasons = delta_call_gate(&f).expect_err(word);
        assert_eq!(reasons.len(), 1, "{word}: {reasons:?}");
        assert!(
            reasons[0].to_lowercase().contains(word),
            "{word}: {reasons:?}"
        );
    }
}

/// With no measured delta call, its length is the first-run default per
/// 1,000 output tokens times its cap.
#[test]
fn a_delta_call_is_predicted_from_its_cap_with_no_measured_call() {
    assert_eq!(delta_default_ms(false, 1_200), 24_000);
    assert_eq!(delta_default_ms(true, 2_000), 30_000);
}

/// A started contract survives only as the plan holds it, field for field.
#[test]
fn a_started_contract_survives_only_when_the_plan_holds_it_unchanged() {
    let started = spec("c1", "src/a.rs", &[]);
    let other = spec("c2", "src/b.rs", &["c1"]);
    assert!(survives(&started, &[started.clone(), other.clone()]));
    assert!(survives(&started, &[other.clone(), started.clone()]));
    let mut changed = started.clone();
    changed.instruction.push_str(" and more");
    assert!(!survives(&started, &[changed, other.clone()]));
    let mut moved = started.clone();
    moved.writes[0].path = "src/z.rs".into();
    assert!(!survives(&started, &[moved]));
    assert!(!survives(&started, &[other]));
}
