//! The lease measurements of decision 0022, read for the Settings panel.
//!
//! Serialization is a measured cost: the paths that more than one agent held one
//! after another, and the share of those handoffs whose declared ranges did not
//! overlap. The run report carries them per run; this module reads them over every
//! grant in each open project's index, off the UI thread, at most once per
//! [`INTERVAL`]. Settings shows the text as a read-only figure (configuration and
//! diagnostics, never work state).
//!
//! The read is read-only ([`kgraf_graph::snapshot::open_existing`]). A project with
//! no index, or an index of another schema, is reported by name, not left out.

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kgraf_graph::snapshot::{ProjectIndex, open_existing};
use kgraf_graph::{LeaseMeasurements, LeaseRegistry};

/// How often the indexes are read again.
pub const INTERVAL: Duration = Duration::from_secs(30);

/// One project's measurements, or why they could not be read.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectLeases {
    pub root: PathBuf,
    pub result: Result<LeaseMeasurements, String>,
}

/// The measurements of every grant in one project's index.
pub fn read_project(root: &Path) -> Result<LeaseMeasurements, String> {
    match open_existing(root).map_err(|e| e.to_string())? {
        ProjectIndex::Ready(store) => LeaseRegistry::new(&store)
            .measurements("")
            .map_err(|e| e.to_string()),
        ProjectIndex::Missing { db_path } => Err(format!("no index at {}", db_path.display())),
        ProjectIndex::OtherSchema {
            found, expected, ..
        } => Err(format!(
            "the index has schema {found:?}; this build reads {expected}"
        )),
    }
}

/// Every project's measurements, in the order given.
pub fn read_projects(roots: &[PathBuf]) -> Vec<ProjectLeases> {
    roots
        .iter()
        .map(|root| ProjectLeases {
            root: root.clone(),
            result: read_project(root),
        })
        .collect()
}

/// The figures as one line. No handoff with declared ranges on both sides is
/// "not measured", never a zero share.
pub fn describe(m: &LeaseMeasurements) -> String {
    let waits = match m.needless_wait_fraction {
        Some(f) => format!(
            "needless waits {:.0}% of {} handoff(s) with declared ranges",
            f * 100.0,
            m.known_handoffs
        ),
        None => {
            "needless waits not measured: no handoff had declared ranges on both sides".to_owned()
        }
    };
    format!(
        "{} path(s) held by more than one agent; {waits}",
        m.serialized_paths
    )
}

/// A background read, started at most once per [`INTERVAL`] and polled from the
/// UI's render pass.
#[derive(Default)]
pub struct LeaseStats {
    started: Option<Instant>,
    running: Option<JoinHandle<Vec<ProjectLeases>>>,
    latest: Vec<ProjectLeases>,
}

impl LeaseStats {
    /// Takes a finished read and starts the next one when the interval has
    /// passed. `roots` is read only when a read starts.
    pub fn poll(&mut self, now: Instant, roots: impl FnOnce() -> Vec<PathBuf>) {
        if self.running.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(handle) = self.running.take()
        {
            match handle.join() {
                Ok(found) => self.latest = found,
                Err(_) => log::warn!("the lease measurement thread panicked"),
            }
        }
        let due = self
            .started
            .is_none_or(|t| now.duration_since(t) >= INTERVAL);
        if self.running.is_none() && due {
            let roots = roots();
            self.started = Some(now);
            match std::thread::Builder::new()
                .name("lease-stats".into())
                .spawn(move || read_projects(&roots))
            {
                Ok(handle) => self.running = Some(handle),
                Err(e) => log::warn!("cannot start the lease measurement: {e}"),
            }
        }
    }

    /// The newest finished read; empty until the first one finishes.
    pub fn latest(&self) -> &[ProjectLeases] {
        &self.latest
    }

    /// True while a read runs, so the caller asks for another frame.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kgraf_graph::GraphStore;
    use kgraf_graph::snapshot::graph_db_path;

    fn project_with_two_handoffs() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(graph_db_path(dir.path()).parent().expect("state dir"))
            .expect("mkdir");
        let store = GraphStore::open(&graph_db_path(dir.path()), dir.path()).expect("store");
        let reg = LeaseRegistry::new(&store).with_ttl_ms(10);
        // One overlapping handoff, one disjoint (needless) handoff.
        for (agent, path, range, now) in [
            ("a", "x.rs", (1, 20), 1_000),
            ("b", "x.rs", (15, 30), 2_000),
            ("a", "y.rs", (1, 10), 1_000),
            ("b", "y.rs", (50, 60), 2_000),
        ] {
            reg.acquire_all(agent, "t", &[path.to_owned()], &[Some(range)], now)
                .expect("acquire");
            reg.release_all(agent).expect("release");
        }
        dir
    }

    #[test]
    fn a_project_index_yields_its_lease_measurements() {
        let dir = project_with_two_handoffs();
        let m = read_project(dir.path()).expect("read");
        assert_eq!(m.serialized_paths, 2);
        assert_eq!(m.known_handoffs, 2);
        assert_eq!(m.needless_wait_fraction, Some(0.5));
        assert_eq!(
            describe(&m),
            "2 path(s) held by more than one agent; needless waits 50% of 2 handoff(s) \
             with declared ranges"
        );
    }

    #[test]
    fn a_project_without_an_index_is_named_not_dropped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let all = read_projects(&[dir.path().to_path_buf()]);
        assert_eq!(all.len(), 1);
        assert!(
            all[0]
                .result
                .as_ref()
                .is_err_and(|e| e.contains("no index"))
        );
    }

    #[test]
    fn no_ranged_handoff_is_not_measured_rather_than_zero() {
        let text = describe(&LeaseMeasurements::default());
        assert!(text.contains("not measured"), "{text}");
        assert!(!text.contains("0%"), "{text}");
    }

    #[test]
    fn the_poll_reads_off_thread_and_keeps_the_result() {
        let dir = project_with_two_handoffs();
        let root = dir.path().to_path_buf();
        let mut stats = LeaseStats::default();
        let t0 = Instant::now();
        stats.poll(t0, || vec![root.clone()]);
        assert!(stats.is_running());
        while stats.is_running() {
            std::thread::sleep(Duration::from_millis(5));
            stats.poll(t0, || panic!("no second read inside the interval"));
        }
        assert_eq!(stats.latest().len(), 1);
        assert_eq!(
            stats.latest()[0]
                .result
                .as_ref()
                .expect("read")
                .serialized_paths,
            2
        );
    }
}
