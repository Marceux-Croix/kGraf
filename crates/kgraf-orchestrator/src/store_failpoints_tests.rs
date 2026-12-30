//! A fault at each run-state persistence step, then a restart: a fresh
//! store over the same database file, as a new process would open it.
//! Nothing saved is lost, nothing is half written (the record and its plan
//! mirror always agree), and the fault comes back to the caller as an error.

use super::*;
use crate::run_state::OpenContract;
use kgraf_core::failpoint::arm;

/// A store over `dir`'s graph file, opened fresh.
fn open(dir: &Path) -> RunStore {
    let graph = GraphStore::open(&dir.join("graph.db"), dir).expect("graph");
    RunStore::new(Arc::new(Mutex::new(graph)))
}

fn record(run: &str, contracts: &[&str]) -> RunStateRecord {
    let mut r = RunStateRecord::new(RunId::new(run), "build the parser", 1);
    for id in contracts {
        r.open_contracts.push(OpenContract::planned(
            *id,
            format!("t-{id}").into(),
            "write it",
            "it builds",
        ));
    }
    r
}

fn active(dir: &Path, run: &str) -> bool {
    let graph = GraphStore::open(&dir.join("graph.db"), dir).expect("graph");
    read_runs(&graph)
        .expect("runs")
        .into_iter()
        .any(|r| r.run == run && r.active)
}

/// The loud error: the caller gets the fault, naming its point.
fn assert_fault(e: StoreError, name: &str) {
    assert!(matches!(e, StoreError::Fault(_)), "{e:?}");
    assert!(e.to_string().contains(name), "{e}");
}

/// A fault before the write: the previous record stands, whole, with its
/// mirror; the save that failed is done again after the restart.
#[test]
fn a_fault_before_the_record_write_keeps_the_previous_record_whole() {
    let dir = tempfile::tempdir().expect("dir");
    let (old, new) = (
        record("fp-save-1", &["a"]),
        record("fp-save-1", &["a", "b"]),
    );
    let store = open(dir.path());
    store.save(&old).expect("save");
    let point = arm("run_state.save.before_write", "fp-save-1");
    assert_fault(
        store.save(&new).expect_err("fault"),
        "run_state.save.before_write",
    );
    assert!(point.fired());
    drop(store);

    let resumed = open(dir.path());
    assert_eq!(resumed.load(&old.run).expect("load"), Some(old.clone()));
    assert_eq!(
        resumed.mirror_matches(&old.run).expect("mirror"),
        Some(true)
    );
    resumed.save(&new).expect("save again");
    assert_eq!(resumed.load(&new.run).expect("load"), Some(new.clone()));
    assert_eq!(
        resumed.mirror_matches(&new.run).expect("mirror"),
        Some(true)
    );
}

/// A fault after the transaction committed: the caller sees an error, but
/// the new record and its mirror are on disk together. A save after the
/// restart writes nothing twice.
#[test]
fn a_fault_after_the_record_write_loses_nothing_and_leaves_no_half_mirror() {
    let dir = tempfile::tempdir().expect("dir");
    let (old, new) = (
        record("fp-save-2", &["a"]),
        record("fp-save-2", &["a", "b"]),
    );
    let store = open(dir.path());
    store.save(&old).expect("save");
    let point = arm("run_state.save.after_write", "fp-save-2");
    assert_fault(
        store.save(&new).expect_err("fault"),
        "run_state.save.after_write",
    );
    assert!(point.fired());
    drop(store);

    let resumed = open(dir.path());
    assert_eq!(resumed.load(&new.run).expect("load"), Some(new.clone()));
    assert_eq!(
        resumed.mirror_matches(&new.run).expect("mirror"),
        Some(true)
    );
    let repair = resumed
        .rebuild_mirror(&new.run)
        .expect("resume")
        .expect("record");
    assert!(repair.matched, "nothing to repair: {repair:?}");
    assert_eq!(repair.rows, 0);
}

/// A fault before the resume marker is set: the run is not marked, and the
/// caller knows; setting it again after the restart marks it once.
#[test]
fn a_fault_setting_the_resume_marker_leaves_it_unset_and_reported() {
    let dir = tempfile::tempdir().expect("dir");
    let r = record("fp-active-1", &["a"]);
    let store = open(dir.path());
    store.save(&r).expect("save");
    let point = arm("run_state.active.set", "fp-active-1");
    assert_fault(
        store.set_active(&r.run).expect_err("fault"),
        "run_state.active.set",
    );
    assert!(point.fired());
    assert!(!active(dir.path(), "fp-active-1"));
    drop(store);

    open(dir.path()).set_active(&r.run).expect("set");
    assert!(active(dir.path(), "fp-active-1"));
}

/// A fault before the marker is cleared: the run stays marked, so a restart
/// resumes it rather than losing it; clearing again then takes.
#[test]
fn a_fault_clearing_the_resume_marker_keeps_the_run_resumable() {
    let dir = tempfile::tempdir().expect("dir");
    let r = record("fp-active-2", &["a"]);
    let store = open(dir.path());
    store.save(&r).expect("save");
    store.set_active(&r.run).expect("set");
    let point = arm("run_state.active.clear", "fp-active-2");
    assert_fault(
        store.clear_active(&r.run).expect_err("fault"),
        "run_state.active.clear",
    );
    assert!(point.fired());
    drop(store);

    assert!(active(dir.path(), "fp-active-2"), "still resumable");
    let resumed = open(dir.path());
    assert_eq!(resumed.load(&r.run).expect("load"), Some(r.clone()));
    resumed.clear_active(&r.run).expect("clear");
    assert!(!active(dir.path(), "fp-active-2"));
}

/// A resume that stops before it repairs a stale mirror changes nothing;
/// the next resume repairs it from the record, which wins.
#[test]
fn a_fault_during_the_resume_repair_leaves_the_record_and_repairs_next_time() {
    let dir = tempfile::tempdir().expect("dir");
    let old = record("fp-resume-1", &["a"]);
    let new = record("fp-resume-1", &["a", "b", "c"]);
    let store = open(dir.path());
    store.save(&old).expect("save");
    // A record whose mirror was never written: what a build before the
    // mirror existed, or a kill in an older layout, leaves.
    store
        .with(|g| Ok(g.set_meta(&record_key(&new.run), &new.to_json()?)?))
        .expect("raw write");
    drop(store);

    let resumed = open(dir.path());
    assert_eq!(
        resumed.mirror_matches(&new.run).expect("mirror"),
        Some(false)
    );
    let point = arm("run_state.resume.mirror", "fp-resume-1");
    assert_fault(
        resumed.rebuild_mirror(&new.run).expect_err("fault"),
        "run_state.resume.mirror",
    );
    assert!(point.fired());
    assert_eq!(resumed.load(&new.run).expect("load"), Some(new.clone()));
    drop(resumed);

    let again = open(dir.path());
    let repair = again
        .rebuild_mirror(&new.run)
        .expect("resume")
        .expect("record");
    assert!(!repair.matched);
    assert!(repair.rows > 0, "{repair:?}");
    assert_eq!(again.mirror_matches(&new.run).expect("mirror"), Some(true));
}

/// Every catalogued point is passed exactly once in this crate's source, and
/// each one is fired by a test (here, or the real-git land tests in the
/// host crate, which use this crate's land function).
#[test]
fn every_catalogued_failpoint_is_wired_once_and_fired_by_a_test() {
    let wiring = [include_str!("store.rs"), include_str!("land_flow.rs")].concat();
    let tests = [
        include_str!("store_failpoints_tests.rs"),
        include_str!("../../kgraf-host/src/land_failpoint_tests.rs"),
    ]
    .concat();
    for name in crate::failpoints::CATALOG {
        let call = format!("failpoint::check(\"{name}\"");
        assert_eq!(wiring.matches(&call).count(), 1, "{name} wired once");
        // Each test asserts its point fired (`Armed::fired`), so a name
        // here that no test arms is the only gap left.
        assert!(
            tests.contains(&format!("(\"{name}\"")),
            "{name} is fired by a test"
        );
    }
}
