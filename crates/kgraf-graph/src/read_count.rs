//! Counts of a store handle's reads, by kind, for cost tests.
//!
//! Each read entry point of [`GraphStore`] (and each free read function over
//! one: slices, ranks, co-change, queries, snapshots) calls
//! [`GraphStore::count_read`] once with its own name as the kind. A read that
//! calls another read method counts both. Writes are not counted.
//!
//! In a build without this crate's `test-support` feature (every release
//! build) the counter field does not exist and `count_read` is an inlined
//! no-op. In a test build each handle keeps its own counts, so a test reads
//! exactly the reads made through the handle it gave the code under test.
//!
//! Method from Omnigraph's cost goldens (MIT, `ModernRelay/omnigraph`): pin
//! the count of storage calls per operation.

use crate::store::GraphStore;

/// Every kind counted, one per read entry point. A test checks each is
/// counted exactly once in the source.
pub const KINDS: &[&str] = &[
    "meta_with_prefix",
    "data_version",
    "meta_digests",
    "meta_keys",
    "meta",
    "file",
    "file_paths",
    "file_count",
    "node_count",
    "edge_count",
    "line_total",
    "file_source_root",
    "nodes_in_file",
    "node",
    "resolve_symbol",
    "resolve_symbol_from",
    "resolve_file_form",
    "neighbors",
    "position",
    "source_of",
    "source_of_in",
    "change_watermark",
    "intake_after",
    "fact",
    "fact_history",
    "open_facts",
    "plan_mirror_matches",
    "presumed_nodes",
    "session_by_id",
    "sessions_of_run",
    "all_sessions",
    "session_children",
    "inbox_undelivered",
    "inbox_item",
    "connections_of",
    "connections_of_run",
    "work_nodes",
    "work_deps",
    "work_plans",
    "work_node",
    "schedule",
    "schedules",
    "schedule_events",
    "node_schedule_events",
    "has_schedule_event",
    "schedule_run_ids_with",
    "node_has_schedule_history",
    "last_schedule_run",
    "last_schedule_event",
    "resolve_unambiguous",
    "slice_for_symbol",
    "rank_repository",
    "partners_of",
    "pairs_among",
    "task_writers",
    "collision_count",
    "index_pass_running",
    "read_snapshot_at",
    "query",
];

impl GraphStore {
    /// Note one read of `kind` on this handle.
    #[inline(always)]
    pub(crate) fn count_read(&self, kind: &'static str) {
        #[cfg(any(test, feature = "test-support"))]
        self.reads.note(kind);
        #[cfg(not(any(test, feature = "test-support")))]
        let _ = kind;
    }
}

#[cfg(any(test, feature = "test-support"))]
pub use counter::ReadCounter;

#[cfg(any(test, feature = "test-support"))]
mod counter {
    use super::GraphStore;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    /// Reads by kind, for one store handle.
    #[derive(Debug, Default)]
    pub struct ReadCounter(Mutex<BTreeMap<&'static str, u64>>);

    impl ReadCounter {
        fn counts(&self) -> std::sync::MutexGuard<'_, BTreeMap<&'static str, u64>> {
            // A test that panicked holding the lock left valid counts.
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }

        pub(crate) fn note(&self, kind: &'static str) {
            *self.counts().entry(kind).or_default() += 1;
        }
    }

    impl GraphStore {
        /// The reads made through this handle so far, by kind.
        pub fn read_counts(&self) -> BTreeMap<&'static str, u64> {
            self.reads.counts().clone()
        }

        /// Forget the reads counted so far (setup reads before an action).
        pub fn reset_read_counts(&self) {
            self.reads.counts().clear();
        }
    }
}

#[cfg(test)]
#[path = "read_count_tests.rs"]
mod tests;
