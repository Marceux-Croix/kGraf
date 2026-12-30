use super::*;

fn late(elapsed_ms: u64) -> LateStop {
    LateStop {
        contract: "long".into(),
        worker: "r1-long-r0-a0".into(),
        elapsed_ms,
        deadline_ms: 3_600,
    }
}

#[test]
fn a_run_inside_its_limit_has_no_overrun() {
    assert_eq!(Overrun::at_end(4_000, 3_999, 400, None), None);
    assert_eq!(Overrun::at_end(4_000, 4_000, 400, Some(late(4_961))), None);
}

/// The captured failure: the worker ended 1,361 ms past its deadline and the
/// run ended 1,051 ms past its limit, 90 ms after the worker, inside the
/// reserve. The worker is the cause, said in milliseconds; rounded seconds
/// read "0 s before its deadline".
#[test]
fn a_late_worker_is_named_as_the_cause_in_milliseconds() {
    let o = Overrun::at_end(4_000, 5_051, 400, Some(late(4_961))).expect("overrun");
    assert_eq!(o.over_ms(), 1_051);
    let text = o.describe();
    for part in [
        "the run ended 1051 ms past its 4 s time limit (5051 ms in)",
        "contract long: worker r1-long-r0-a0 ended 4961 ms into the run",
        "1361 ms past its deadline at 3600 ms",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    // No fixed explanation of why: the numbers are what is known.
    assert!(!text.contains("model and tool calls"), "{text}");
}

/// A worker only a little late, after which the checks ran 2 s against a
/// 400 ms reserve, is not what ran the run over: the cause is what followed.
/// Without the filter the notice would name the worker.
#[test]
fn a_slightly_late_worker_is_not_named_when_the_checks_ran_long() {
    let o = Overrun::at_end(4_000, 5_700, 400, Some(late(3_700))).expect("overrun");
    assert_eq!(o.late, None);
    let text = o.describe();
    assert!(!text.contains("r1-long-r0-a0"), "{text}");
    assert!(
        text.contains("what followed the workers took longer than the 400 ms held back"),
        "{text}"
    );
}

#[test]
fn without_a_late_worker_what_followed_is_the_cause() {
    let o = Overrun::at_end(4_000, 4_300, 400, None).expect("overrun");
    assert!(
        o.describe()
            .contains("took longer than the 400 ms held back for it"),
        "{}",
        o.describe()
    );
}
