//! The disk rule in admission: injected readings, no file system.

use crate::admission::{AdmissionGate, Limits, MachineGate, Refusal};
use crate::disk_admission::{
    DISK_FOLDER_FLOOR_BYTES, DISK_HARD_FLOOR_BYTES, DiskProbe, DiskRule, DiskState, allowed_items,
};
use kgraf_core::ParallelismLimits;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const GIB: u64 = 1024 * 1024 * 1024;

/// A probe whose readings the test sets.
#[derive(Default)]
struct Probe {
    free: Mutex<Option<Result<u64, String>>>,
    estimate: Mutex<Option<u64>>,
    live: AtomicUsize,
    reads: AtomicUsize,
}

impl Probe {
    fn with(free_gib: u64, estimate_gib: Option<u64>) -> Arc<Self> {
        let p = Arc::new(Self::default());
        p.set_free(free_gib);
        *p.estimate.lock().unwrap() = estimate_gib.map(|g| g * GIB);
        p
    }

    fn set_free(&self, gib: u64) {
        *self.free.lock().unwrap() = Some(Ok(gib * GIB));
    }
}

impl DiskProbe for Probe {
    fn free_bytes(&self) -> Result<u64, String> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.free.lock().unwrap().clone().expect("a reading is set")
    }
    fn build_estimate(&self) -> Option<u64> {
        *self.estimate.lock().unwrap()
    }
    fn live_build_folders(&self) -> usize {
        self.live.load(Ordering::SeqCst)
    }
}

/// A gate with cap 4 whose disk rule reads at every decision.
fn gate_with(probe: &Arc<Probe>) -> AdmissionGate {
    let mut gate = AdmissionGate::new(Limits::new(4, 16).expect("limits"));
    gate.set_disk_rule(DiskRule::with_ttl(probe.clone(), Duration::ZERO));
    gate
}

#[test]
fn the_floors_are_the_pool_floor_and_eight_gib() {
    assert_eq!(
        DISK_FOLDER_FLOOR_BYTES,
        kgraf_sandbox::warm_pool::POOL_MIN_FREE_BYTES
    );
    assert_eq!(DISK_HARD_FLOOR_BYTES, 8 * GIB);
}

#[test]
fn plenty_of_disk_admits_up_to_the_cap() {
    let probe = Probe::with(200, Some(10));
    let mut gate = gate_with(&probe);
    let held: Vec<_> = (0..4).map(|_| gate.try_admit(1).expect("admit")).collect();
    assert!(matches!(
        gate.try_admit(1).expect_err("fifth"),
        Refusal::WorkItemCap { .. }
    ));
    assert!(gate.take_disk_notices().is_empty(), "plenty says nothing");
    drop(held);
}

#[test]
fn less_disk_admits_fewer_work_items() {
    // (50 - 32) / 8 = 2 new folders.
    let probe = Probe::with(50, Some(8));
    probe.live.store(3, Ordering::SeqCst);
    let mut gate = gate_with(&probe);
    let a = gate.try_admit(1).expect("first");
    let b = gate.try_admit(1).expect("second");
    let refused = gate.try_admit(1).expect_err("third");
    match &refused {
        Refusal::DiskLimit {
            allowed,
            in_flight,
            live_folders,
            ..
        } => assert_eq!((*allowed, *in_flight, *live_folders), (2, 2, 3)),
        other => panic!("expected a disk refusal, got {other:?}"),
    }
    assert!(refused.to_string().contains("3 build folders live"));
    assert_eq!(gate.in_flight(), (2, 2), "a refusal changes no count");
    gate.release(a);
    gate.release(b);
}

#[test]
fn one_work_item_runs_at_a_time_above_the_hard_floor() {
    // Under the folder floor but above the hard floor: one at a time.
    let probe = Probe::with(12, Some(10));
    let mut gate = gate_with(&probe);
    let a = gate.try_admit(1).expect("one is always allowed");
    assert!(matches!(
        gate.try_admit(1).expect_err("second"),
        Refusal::DiskLimit { allowed: 1, .. }
    ));
    gate.release(a);
    let again = gate.try_admit(1).expect("again once it is released");
    gate.release(again);
}

#[test]
fn under_the_hard_floor_new_admissions_are_held_and_running_work_stays() {
    let probe = Probe::with(100, Some(10));
    let mut gate = gate_with(&probe);
    let running = gate.try_admit(2).expect("admitted at plenty");
    probe.set_free(7);
    assert!(matches!(
        gate.try_admit(1).expect_err("held"),
        Refusal::DiskLimit { allowed: 0, .. }
    ));
    assert_eq!(gate.in_flight(), (1, 2), "the running item is untouched");
    assert!(gate.disk_blocks_next_item());
    gate.release(running);
    // Held with nothing running still holds: it is the disk, not the count.
    assert!(matches!(
        gate.try_admit(1).expect_err("still held"),
        Refusal::DiskLimit { allowed: 0, .. }
    ));
    probe.set_free(100);
    let again = gate.try_admit(1).expect("restored");
    gate.release(again);
}

#[test]
fn the_hard_floor_holds_without_an_estimate() {
    let probe = Probe::with(7, None);
    let mut gate = gate_with(&probe);
    assert!(matches!(
        gate.try_admit(1).expect_err("held"),
        Refusal::DiskLimit { allowed: 0, .. }
    ));
}

#[test]
fn without_an_estimate_admission_is_unchanged() {
    // Free is under the folder floor: with an estimate this would reduce.
    let probe = Probe::with(20, None);
    let mut gate = gate_with(&probe);
    let held: Vec<_> = (0..4).map(|_| gate.try_admit(1).expect("admit")).collect();
    assert!(matches!(
        gate.try_admit(1).expect_err("fifth"),
        Refusal::WorkItemCap { .. }
    ));
    assert!(gate.take_disk_notices().is_empty());
    drop(held);
}

#[test]
fn each_crossing_is_said_once_not_every_decision() {
    let probe = Probe::with(200, Some(8));
    probe.live.store(5, Ordering::SeqCst);
    let mut gate = gate_with(&probe);
    gate.try_admit(1).map(|a| gate.release(a)).expect("plenty");
    assert!(gate.take_disk_notices().is_empty());

    probe.set_free(50);
    for _ in 0..5 {
        let _ = gate.try_admit(1).map(|a| gate.release(a));
        let _ = gate.disk_blocks_next_item();
    }
    let reduced = gate.take_disk_notices();
    assert_eq!(reduced.len(), 1, "{reduced:?}");
    assert!(reduced[0].contains("5 build folders live"), "{reduced:?}");

    probe.set_free(7);
    for _ in 0..5 {
        let _ = gate.try_admit(1);
    }
    let held = gate.take_disk_notices();
    assert_eq!(held.len(), 1, "{held:?}");
    assert!(held[0].contains("no new work item starts"), "{held:?}");

    probe.set_free(200);
    for _ in 0..5 {
        let _ = gate.try_admit(1).map(|a| gate.release(a));
    }
    let restored = gate.take_disk_notices();
    assert_eq!(restored.len(), 1, "{restored:?}");
    assert!(restored[0].contains("back to the cap"), "{restored:?}");
    assert!(gate.take_disk_notices().is_empty(), "taken once");
}

#[test]
fn an_unreadable_disk_is_said_once_and_does_not_limit() {
    let probe = Probe::with(100, Some(8));
    *probe.free.lock().unwrap() = Some(Err("no such volume".into()));
    let mut gate = gate_with(&probe);
    for _ in 0..3 {
        let a = gate.try_admit(1).expect("not limited by disk");
        gate.release(a);
    }
    let said = gate.take_disk_notices();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("no such volume"), "{said:?}");
}

#[test]
fn a_reading_is_kept_for_the_ttl() {
    let probe = Probe::with(100, Some(8));
    let mut gate = AdmissionGate::new(Limits::new(4, 16).expect("limits"));
    gate.set_disk_rule(DiskRule::with_ttl(probe.clone(), Duration::from_secs(3600)));
    for _ in 0..10 {
        let _ = gate.disk_blocks_next_item();
        let a = gate.try_admit(1).expect("admit");
        gate.release(a);
    }
    assert_eq!(probe.reads.load(Ordering::SeqCst), 1);
}

#[test]
fn a_disk_refusal_gives_the_machine_slots_back() {
    let machine = MachineGate::new(ParallelismLimits::derive(8, 8, 8));
    let probe = Probe::with(7, Some(8));
    let mut gate =
        AdmissionGate::new_with_machine(Limits::new(4, 16).expect("limits"), machine.clone());
    gate.set_disk_rule(DiskRule::with_ttl(probe, Duration::ZERO));
    assert!(gate.try_admit(3).is_err());
    assert_eq!(machine.agents_live(), 0);
    assert_eq!(gate.refusals().0, 1, "counted as a capacity refusal");
}

#[test]
fn the_pure_rule_matches_its_description() {
    let est = Some(10 * GIB);
    assert_eq!(allowed_items(7 * GIB, est, 4), (DiskState::Held, 0));
    assert_eq!(allowed_items(9 * GIB, est, 4), (DiskState::Reduced, 1));
    assert_eq!(allowed_items(32 * GIB, est, 4), (DiskState::Reduced, 1));
    assert_eq!(allowed_items(52 * GIB, est, 4), (DiskState::Reduced, 2));
    assert_eq!(allowed_items(72 * GIB, est, 4), (DiskState::Plenty, 4));
    assert_eq!(allowed_items(20 * GIB, None, 4), (DiskState::Plenty, 4));
    assert_eq!(allowed_items(20 * GIB, Some(0), 4), (DiskState::Plenty, 4));
}
