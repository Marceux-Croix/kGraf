//! A change's own streamed start in the delta rules ([`crate::delta_stream`]),
//! on records built in memory: the streamed add is found in the whole answer
//! only unchanged; a live started contract and a cut one are not taken ids;
//! application keeps the live contract and renews a cut id's worker.

use crate::coordination::{ClosedContract, Closure};
use crate::delta::{self, ChangeSource, DeltaRules, NotApplied, RecordedChange};
use crate::delta_stream::{
    added_form, adds_same_id, apply_change, keep_note, own_stream_view, streamed_index,
    without_keep_note,
};
use crate::plan::ContractSpec;
use crate::run_state::{RunStateRecord, WriteTarget};
use kgraf_core::RunId;
use kgraf_tools::PermissionMode;

fn spec(id: &str, write: &str) -> ContractSpec {
    ContractSpec {
        id: id.into(),
        instruction: format!("do {id}"),
        acceptance: format!("{write} exists"),
        writes: vec![WriteTarget {
            path: write.into(),
            node: None,
        }],
        depends_on: Vec::new(),
        slices: Vec::new(),
        tools: Vec::new(),
        route: None,
        attempts: 1,
        task_kind: None,
        check: None,
    }
}

/// A planned record with `a` verified, and change 1 received.
fn record() -> (RunStateRecord, RecordedChange) {
    let mut r = RunStateRecord::new(RunId::new("r1"), "build it", 0);
    let a = spec("a", "src/a.rs");
    let open = crate::plan::contract_from_spec(&a, "a".into(), "r1", vec![], vec![], vec![]);
    r.coordination
        .closed
        .push(ClosedContract::of(&open, Closure::Verified));
    r.verified_contracts.push("a".into());
    r.plan_specs.insert("a".into(), a);
    r.planned = true;
    let mut c = RecordedChange::received(1, ChangeSource::Change, "add b", None, 1, 1);
    c.snapshot = delta::snapshot(&r);
    (r, c)
}

/// The record after `b` was started early for change 1: open, its spec on
/// the change.
fn started() -> (RunStateRecord, RecordedChange, ContractSpec) {
    let (mut r, mut c) = record();
    let form = added_form(spec("b", "src/b.rs"), 1, false).expect("form");
    r.open_contracts.push(delta::open_of(&form, "r1", false));
    c.streamed = Some(form.clone());
    c.stream_started = true;
    (r, c, form)
}

fn prepare(
    r: &RunStateRecord,
    c: &RecordedChange,
    adds: Vec<ContractSpec>,
) -> Result<delta::Prepared, NotApplied> {
    let roster = vec!["alpha".to_owned()];
    delta::prepare(
        r,
        c,
        adds,
        Vec::new(),
        Vec::new(),
        &DeltaRules {
            roster: &roster,
            tools: &[],
            max_contracts: 32,
            bypass_git_files: false,
            mode: PermissionMode::Bypass,
            own_checks: None,
        },
    )
}

#[test]
fn the_added_form_is_the_one_prepare_adds() {
    let (r, c) = record();
    let mut raw = spec("b", "src/b.rs");
    raw.check = Some("cargo test".into());
    let form = added_form(raw.clone(), 1, false).expect("form");
    assert_eq!(form.id, "d1.b");
    assert_eq!(form.check, None, "a check is kept only with own checks on");
    let p = prepare(&r, &c, vec![raw]).expect("prepared");
    let mut applied = r.clone();
    let done = delta::apply(&mut applied, &p, "r1", false, 1);
    assert_eq!(done.added, ["d1.b"]);
    assert_eq!(applied.plan_specs.get("d1.b"), Some(&form));
}

/// The streamed add is found only unchanged; a changed one under its id is
/// told apart from a dropped one.
#[test]
fn the_streamed_add_is_found_only_unchanged() {
    let form = added_form(spec("b", "src/b.rs"), 1, false).expect("form");
    let other = spec("c", "src/c.rs");
    assert_eq!(
        streamed_index(&form, &[other.clone(), spec("b", "src/b.rs")], 1, false),
        Some(1)
    );
    let mut changed = spec("b", "src/b.rs");
    changed.instruction.push_str(" and more");
    assert_eq!(
        streamed_index(&form, &[changed.clone(), other.clone()], 1, false),
        None
    );
    assert!(adds_same_id(&form, &[changed], 1));
    assert!(!adds_same_id(&form, &[other], 1));
}

/// A live started contract is not a taken id for the add that started it,
/// and application keeps the live contract, not a fresh copy.
#[test]
fn a_live_started_contract_is_kept_by_its_add() {
    let (r, c, form) = started();
    let mut live = r.clone();
    live.contract_mut("d1.b").expect("open").attempts = 7;
    let p = prepare(&live, &c, vec![spec("b", "src/b.rs")]).expect("not a taken id");
    let mut next = live.clone();
    let done = apply_change(&mut next, &p, "r1", false, &c).expect("applied");
    assert_eq!(done.added, ["d1.b"]);
    let open: Vec<_> = next
        .open_contracts
        .iter()
        .filter(|o| o.contract == "d1.b")
        .collect();
    assert_eq!(open.len(), 1, "one contract, not two");
    assert_eq!(open[0].attempts, 7, "the live contract, as it stands");
    assert_eq!(next.plan_specs.get("d1.b"), Some(&form));
}

/// Without the view, the same add is refused as a taken id: the view is what
/// lets the change add its own started contract.
#[test]
fn without_the_stream_state_the_started_id_is_taken() {
    let (r, mut c, _) = started();
    c.streamed = None;
    let got = prepare(&r, &c, vec![spec("b", "src/b.rs")]);
    assert!(
        matches!(&got, Err(NotApplied::Refused(r)) if r.why.contains("already taken") && r.names("d1.b")),
        "{got:?}"
    );
}

/// A cut contract's id may be added again; the fresh contract takes one
/// renewal per cut, so its worker never takes the cut worker's id, and the
/// cut closure stays in the record.
#[test]
fn a_cut_id_added_again_renews_its_worker() {
    let (mut r, mut c, _) = started();
    let cut = r.open_contracts.pop().expect("started");
    r.coordination
        .closed
        .push(ClosedContract::of(&cut, Closure::Superseded));
    c.streamed = None;
    c.stream_cut.push("d1.b".into());
    let view = own_stream_view(&r, &c).expect("view");
    assert!(
        !view
            .coordination
            .closed
            .iter()
            .any(|k| k.contract == "d1.b"),
        "the change's own cut is not in its view"
    );
    let p = prepare(&r, &c, vec![spec("b", "src/b.rs")]).expect("not a taken id");
    let mut next = r.clone();
    apply_change(&mut next, &p, "r1", false, &c).expect("applied");
    let fresh = next.contract("d1.b").expect("added again");
    assert_eq!(fresh.renewals, cut.renewals + 1);
    assert!(
        next.coordination
            .closed
            .iter()
            .any(|k| k.contract == "d1.b" && k.closure == Closure::Superseded),
        "the closure stays for the record and a later resume"
    );
}

/// A live started contract the prepared ops do not add unchanged is an
/// invariant break: nothing is applied.
#[test]
fn a_live_contract_the_answer_does_not_hold_is_refused_at_apply() {
    let (r, c, _) = started();
    let p = prepare(&r, &c, vec![spec("x", "src/x.rs")]).expect("prepared");
    let mut next = r.clone();
    let got = apply_change(&mut next, &p, "r1", false, &c);
    assert!(got.is_err(), "{got:?}");
    assert_eq!(next, r, "nothing applied");
}

/// A re-ask's prompt shows the plan without the change's own started
/// contract.
#[test]
fn a_reask_prompt_does_not_show_the_started_contract() {
    let (r, c, _) = started();
    let text = delta::delta_prompt(&r, &c, "", false).text();
    assert!(!text.contains("d1.b"), "{text}");
    let mut plain = c.clone();
    plain.streamed = None;
    assert!(
        delta::delta_prompt(&r, &plain, "", false)
            .text()
            .contains("d1.b")
    );
}

/// The keep note gives the add as the planner wrote it: written back as an
/// add, it is the started contract field for field.
#[test]
fn the_keep_note_gives_the_add_that_keeps_the_started_contract() {
    let (_, _, form) = started();
    let note = keep_note(&form, 1);
    assert!(note.contains("`b` is already running"), "{note}");
    let json = note
        .split("field for field: ")
        .nth(1)
        .and_then(|t| t.split(". An add").next())
        .expect("spec in the note");
    let raw: ContractSpec = serde_json::from_str(json).expect("the note's spec parses");
    assert_eq!(raw.id, "b", "the id as the planner writes it");
    assert_eq!(streamed_index(&form, &[raw], 1, false), Some(0));
}

/// The refusal names the started contract when the rule that refused found
/// it the cause: a plan check that reports text only passes without it.
#[test]
fn a_refusal_names_the_started_contract_when_the_plan_passes_without_it() {
    // The started contract pins a route the roster no longer has: the plan
    // check refuses the answer, and passes with `c` alone.
    let (mut r, mut c) = record();
    let mut raw = spec("b", "src/b.rs");
    raw.route = Some("gone".into());
    let form = added_form(raw.clone(), 1, false).expect("form");
    r.open_contracts.push(delta::open_of(&form, "r1", false));
    c.streamed = Some(form.clone());
    c.stream_started = true;
    let got = prepare(&r, &c, vec![raw, spec("c", "src/c.rs")]);
    match got {
        Err(NotApplied::Refused(refusal)) => {
            assert!(refusal.names(&form.id), "{refusal:?}");
        }
        other => panic!("refused: {other:?}"),
    }
}

/// A refusal whose text quotes the answer's raw ids, not the started
/// contract's, still names it: the cause is found by id. Here a second add
/// whose id sanitizes to the started one's collides with it.
#[test]
fn a_refusal_in_raw_ids_still_names_the_started_contract() {
    let (r, c, form) = started();
    let got = prepare(&r, &c, vec![spec("b", "src/b.rs"), spec(" b", "src/x.rs")]);
    match got {
        Err(NotApplied::Refused(refusal)) => {
            assert!(
                !refusal.why.contains(&format!("`{}`", form.id)),
                "the text does not quote the started id: {}",
                refusal.why
            );
            assert!(refusal.names(&form.id), "{refusal:?}");
        }
        other => panic!("refused: {other:?}"),
    }
}

/// Another add's own fault is not the started contract's, even when the
/// text of the refusal quotes the started contract's id.
#[test]
fn a_refusal_another_add_causes_does_not_name_the_started_contract() {
    let (r, c, form) = started();
    let mut bad = spec("c", "src/c.rs");
    bad.depends_on = vec!["nope".into()];
    let got = prepare(&r, &c, vec![spec("b", "src/b.rs"), bad.clone()]);
    match got {
        Err(NotApplied::Refused(refusal)) => {
            assert!(!refusal.names(&form.id), "{refusal:?}");
        }
        other => panic!("refused: {other:?}"),
    }
    // `c` names the started contract in its own instruction and still
    // fails alone: not the started contract's doing.
    bad.instruction = format!("extend `{}`", form.id);
    let got = prepare(&r, &c, vec![spec("b", "src/b.rs"), bad]);
    match got {
        Err(NotApplied::Refused(refusal)) => {
            assert!(!refusal.names(&form.id), "{refusal:?}");
        }
        other => panic!("refused: {other:?}"),
    }
}

#[test]
fn the_keep_words_are_taken_out_of_a_saved_refusal() {
    let (_, _, form) = started();
    let saved = format!("a rule failed\n{}", keep_note(&form, 1));
    assert_eq!(without_keep_note(&saved), "a rule failed");
    assert_eq!(without_keep_note("no note here"), "no note here");
}
