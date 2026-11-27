//! Spare-worktree claims reach the trace when they happen, through the real
//! loop with fake providers and no network: a claim a provider reports after
//! `prepare` is in the trace while the attempt it served is still running,
//! not after the run ends.

mod support;

use kgraf_core::{AgentId, RunId};
use kgraf_orchestrator::OpenContract;
use kgraf_orchestrator::{
    ClaimNotice, DirWorkspaces, Orchestrator, PrepareFailure, RunStatus, Workspaces,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use support::*;

const WINDOW: u64 = 200_000;

/// Plain directories for worktrees, and one claim line per `prepare`.
struct Claiming {
    inner: DirWorkspaces,
    lines: Mutex<Vec<ClaimNotice>>,
}

#[async_trait::async_trait]
impl Workspaces for Claiming {
    async fn prepare(
        &self,
        contract: &OpenContract,
        worker: &AgentId,
    ) -> Result<PathBuf, PrepareFailure> {
        let path = self.inner.prepare(contract, worker).await?;
        self.lines.lock().expect("lines").push(ClaimNotice {
            at_ms: 1,
            worker: worker.as_str().to_owned(),
            detail: "worktree: claimed the spare".to_owned(),
        });
        Ok(path)
    }

    async fn release(&self, workspace: &Path, keep: bool) {
        self.inner.release(workspace, keep).await;
    }

    fn take_claim_notices(&self) -> Vec<ClaimNotice> {
        std::mem::take(&mut *self.lines.lock().expect("lines"))
    }
}

/// The workers named by claim notices in the trace file so far. Read as
/// text: the loop holds the log open while the run goes on.
async fn claims_in_trace(path: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .filter(|l| l.contains(r#""event":"notice""#) && l.contains("claimed the spare"))
        .map(str::to_owned)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_claim_is_traced_while_the_attempt_it_served_still_runs() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let p = Parts::open(
        dir.path(),
        move |_| plan.clone(),
        |_| SERVES.into(),
        Duration::from_millis(20),
    );
    let release = p.hold_workers("make a");
    let mut services = p.services(WINDOW);
    services.workspaces = Arc::new(Claiming {
        inner: DirWorkspaces {
            base: dir.path().join("claimed"),
        },
        lines: Mutex::new(Vec::new()),
    });
    let o = Orchestrator::new(config(), services).expect("orchestrator");
    let run = tokio::spawn(o.start(RunId::new("r1"), "make a".into()));

    let trace = dir.path().join("runs").join("r1").join("trace.jsonl");
    let started = Instant::now();
    let seen = loop {
        let seen = claims_in_trace(&trace).await;
        if !seen.is_empty() {
            break seen;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "no claim in the trace"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert!(
        !run.is_finished(),
        "the claim is traced before the run ends"
    );
    assert_eq!(seen.len(), 1, "{seen:?}");
    release.add_permits(8);
    let report = run.await.expect("join").expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    assert_eq!(
        claims_in_trace(&trace).await.len(),
        1,
        "each claim is traced once"
    );
}
