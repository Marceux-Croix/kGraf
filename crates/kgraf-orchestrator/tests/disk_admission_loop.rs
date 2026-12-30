//! Free disk in the real dispatch loop: fewer work items run at once, a hold
//! under the hard floor waits for space and then continues, and each change is
//! one run notice. The arithmetic is unit tested in `disk_admission_tests.rs`.

mod support;

use kgraf_core::RunId;
use kgraf_orchestrator::disk_admission::{DiskProbe, DiskRule};
use kgraf_orchestrator::{Limits, OrchestratorConfig, RunReport, RunStatus};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use support::*;

const GIB: u64 = 1024 * 1024 * 1024;
const WINDOW: u64 = 200_000;
const DELAY: Duration = Duration::from_millis(250);

/// Free GiB the test changes while the run goes.
struct Disk {
    free_gib: AtomicU64,
    estimate_gib: u64,
}

impl DiskProbe for Disk {
    fn free_bytes(&self) -> Result<u64, String> {
        Ok(self.free_gib.load(Ordering::SeqCst) * GIB)
    }
    fn build_estimate(&self) -> Option<u64> {
        Some(self.estimate_gib * GIB)
    }
    fn live_build_folders(&self) -> usize {
        0
    }
}

async fn run(dir: &Path, disk: Arc<Disk>) -> (RunReport, u64) {
    let contracts = [
        c("a", "edit a", "a.txt", &[]),
        c("b", "edit b", "b.txt", &[]),
        c("x", "edit x", "c.txt", &[]),
    ];
    let plan = plan_json(&contracts);
    let mut p = Parts::open(dir, move |_| plan.clone(), |_| SERVES.into(), DELAY);
    p.admission = admission(Limits::new(8, 8).expect("limits"));
    p.admission
        .gate()
        .set_disk_rule(DiskRule::with_ttl(disk, Duration::ZERO));
    let services = p.services(WINDOW);
    let config = OrchestratorConfig {
        tick: Duration::from_millis(10),
        step_budget: 6,
        speculate_every: None,
        ..OrchestratorConfig::default()
    };
    let o = kgraf_orchestrator::Orchestrator::new(config, services).expect("orchestrator");
    let report = o
        .start(RunId::new("r1"), "edits".into())
        .await
        .expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let max = p.stats.max_in_flight.load(Ordering::SeqCst) as u64;
    (report, max)
}

fn said(report: &RunReport, text: &str) -> usize {
    report.notices.iter().filter(|n| n.contains(text)).count()
}

/// 12 GiB free is under the 32 GiB folder floor and above the 8 GiB hard
/// floor: one work item at a time, the others wait, all finish.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_low_disk_runs_one_work_item_at_a_time_and_finishes_all() {
    let dir = tempfile::tempdir().expect("dir");
    let disk = Arc::new(Disk {
        free_gib: AtomicU64::new(12),
        estimate_gib: 10,
    });
    let (report, max) = run(dir.path(), disk).await;
    assert_eq!(max, 1, "disk allows one work item at once");
    assert_eq!(
        said(&report, "work items run at once"),
        1,
        "{:?}",
        report.notices
    );
}

/// Under the hard floor nothing starts; the run waits, says so once, and
/// carries on when space is freed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_held_run_waits_for_space_and_continues_once() {
    let dir = tempfile::tempdir().expect("dir");
    let disk = Arc::new(Disk {
        free_gib: AtomicU64::new(5),
        estimate_gib: 10,
    });
    let freed = disk.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(600)).await;
        freed.free_gib.store(500, Ordering::SeqCst);
    });
    let (report, _) = run(dir.path(), disk).await;
    assert_eq!(
        said(&report, "no new work item starts"),
        1,
        "{:?}",
        report.notices
    );
    assert_eq!(said(&report, "back to the cap"), 1, "{:?}", report.notices);
}
