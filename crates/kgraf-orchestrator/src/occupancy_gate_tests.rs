use super::*;

fn occ(worker: &str, context: u64, stop: u64) -> Occupancy {
    Occupancy {
        worker: worker.into(),
        context_tokens: context,
        stop_tokens: stop,
        window_tokens: stop * 2,
        calls: 1,
    }
}

const POLICY: HoldPolicy = HoldPolicy {
    percent: Some(90),
    max_hold_ms: 1_000,
};

#[test]
fn nothing_live_dispatches() {
    let mut g = OccupancyGate::default();
    assert_eq!(g.decide(0, &[], POLICY, None), Verdict::Dispatch);
}

#[test]
fn one_roomy_worker_dispatches() {
    let mut g = OccupancyGate::default();
    let live = [occ("a", 95, 100), occ("b", 10, 100)];
    assert_eq!(g.decide(0, &live, POLICY, None), Verdict::Dispatch);
}

#[test]
fn all_full_holds_then_expires_once_and_stays_open() {
    let mut g = OccupancyGate::default();
    let live = [occ("a", 95, 100), occ("b", 100, 100)];
    match g.decide(10, &live, POLICY, None) {
        Verdict::Hold {
            new_episode: true,
            until_ms: 1_010,
            ..
        } => {}
        v => panic!("{v:?}"),
    }
    assert!(matches!(
        g.decide(500, &live, POLICY, None),
        Verdict::Hold {
            new_episode: false,
            ..
        }
    ));
    assert_eq!(
        g.decide(1_010, &live, POLICY, None),
        Verdict::Expired { held_ms: 1_000 }
    );
    assert_eq!(g.decide(1_020, &live, POLICY, None), Verdict::Dispatch);
}

#[test]
fn a_cleared_condition_starts_a_fresh_hold_later() {
    let mut g = OccupancyGate::default();
    let full = [occ("a", 95, 100)];
    g.decide(0, &full, POLICY, None);
    g.decide(2_000, &full, POLICY, None);
    assert_eq!(g.decide(2_001, &[], POLICY, None), Verdict::Dispatch);
    assert!(matches!(
        g.decide(3_000, &full, POLICY, None),
        Verdict::Hold {
            new_episode: true,
            ..
        }
    ));
}

#[test]
fn an_exempt_contract_dispatches_during_a_hold_and_leaves_it_running() {
    let mut g = OccupancyGate::default();
    let live = [occ("a", 95, 100)];
    assert!(matches!(
        g.decide(0, &live, POLICY, None),
        Verdict::Hold {
            new_episode: true,
            ..
        }
    ));
    for e in [
        Exemption::Remainder,
        Exemption::Resolver,
        Exemption::Remediation,
    ] {
        assert_eq!(g.decide(10, &live, POLICY, Some(e)), Verdict::Dispatch);
    }
    // The ordinary hold kept its start: it is not a new episode.
    assert!(matches!(
        g.decide(20, &live, POLICY, None),
        Verdict::Hold {
            new_episode: false,
            until_ms: 1_000,
            ..
        }
    ));
}

#[test]
fn exemption_follows_the_contract_facts() {
    assert_eq!(Exemption::of(1, false, false), None);
    assert_eq!(Exemption::of(2, false, false), Some(Exemption::Remainder));
    assert_eq!(Exemption::of(1, true, false), Some(Exemption::Resolver));
    assert_eq!(Exemption::of(1, false, true), Some(Exemption::Remediation));
}

#[test]
fn unknown_stop_point_and_off_policy_never_hold() {
    let mut g = OccupancyGate::default();
    assert_eq!(
        g.decide(0, &[occ("a", 500, 0)], POLICY, None),
        Verdict::Dispatch
    );
    let off = HoldPolicy {
        percent: None,
        ..POLICY
    };
    assert_eq!(
        g.decide(0, &[occ("a", 95, 100)], off, None),
        Verdict::Dispatch
    );
}
