use crate::store::GraphStore;

fn store() -> (tempfile::TempDir, GraphStore) {
    let dir = tempfile::tempdir().expect("dir");
    let s = GraphStore::open(&dir.path().join("graph.db"), dir.path()).expect("open");
    (dir, s)
}

#[test]
fn each_read_is_counted_by_kind_and_writes_are_not() {
    let (_dir, s) = store();
    s.reset_read_counts();
    s.set_meta("k", "v").expect("write");
    assert!(s.read_counts().is_empty(), "a write is not a read");
    assert_eq!(s.meta("k").expect("read").as_deref(), Some("v"));
    s.meta("k").expect("read");
    s.file_count().expect("read");
    let counts = s.read_counts();
    assert_eq!(counts.get("meta"), Some(&2));
    assert_eq!(counts.get("file_count"), Some(&1));
    assert_eq!(counts.len(), 2, "{counts:?}");
}

#[test]
fn each_handle_counts_only_its_own_reads() {
    let (dir, a) = store();
    let b = GraphStore::open(&dir.path().join("graph.db"), dir.path()).expect("open");
    a.reset_read_counts();
    b.reset_read_counts();
    a.node_count().expect("read");
    assert_eq!(a.read_counts().get("node_count"), Some(&1));
    assert!(b.read_counts().is_empty());
}

#[test]
fn a_reset_forgets_earlier_reads() {
    let (_dir, s) = store();
    s.meta("x").expect("read");
    s.reset_read_counts();
    assert!(s.read_counts().is_empty());
}

/// Every read entry point listed in the read counter's module calls it: the
/// list here is the one the wiring must keep.
#[test]
fn every_read_entry_point_counts_once() {
    let sources = [
        include_str!("store.rs"),
        include_str!("facts.rs"),
        include_str!("plan_mirror.rs"),
        include_str!("presumed.rs"),
        include_str!("sessions.rs"),
        include_str!("work.rs"),
        include_str!("work_schedule.rs"),
        include_str!("slice.rs"),
        include_str!("rank.rs"),
        include_str!("cochange.rs"),
        include_str!("snapshot.rs"),
        include_str!("query.rs"),
    ]
    .concat();
    for kind in super::KINDS {
        let line = format!("count_read(\"{kind}\");");
        assert_eq!(sources.matches(&line).count(), 1, "{kind} counted once");
    }
}
