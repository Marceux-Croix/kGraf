//! The run's spare worktree through the host's workspaces: real git in temp
//! repositories, the sandbox's own spare underneath.

use crate::workspaces::GitWorkspaces;
use kgraf_orchestrator::{OpenContract, Workspaces};
use kgraf_sandbox::{MergeBack, WorkspaceManager};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The sandbox's threshold, with a margin: the fixture must be large.
const LARGE: usize = 1600;

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    base: PathBuf,
    ws: Arc<GitWorkspaces>,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn commit(root: &Path, message: &str) {
    git(root, &["add", "."]);
    git(
        root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            message,
        ],
    );
}

fn fixture(files: usize) -> Fixture {
    let dir = tempfile::tempdir().expect("dir");
    let root = dir.path().join("repo");
    let base = dir.path().join("ws");
    std::fs::create_dir_all(&root).expect("mkdir");
    git(&root, &["init", "-q", "-b", "main"]);
    for i in 0..files {
        let sub = root.join(format!("d{}", i % 20));
        std::fs::create_dir_all(&sub).expect("mkdir");
        std::fs::write(sub.join(format!("f{i}.txt")), format!("{i}\n")).expect("write");
    }
    commit(&root, "init");
    git(&root, &["branch", "kgraf/r-1", "HEAD"]);
    let manager = Arc::new(WorkspaceManager::open(&root, &base).expect("manager"));
    let merge_back = Arc::new(
        MergeBack::open(
            manager.clone(),
            "kgraf/r-1",
            kgraf_sandbox::Identity {
                name: "Test Owner".into(),
                email: "owner@example.invalid".into(),
            },
        )
        .expect("merge-back"),
    );
    Fixture {
        _dir: dir,
        root,
        base,
        ws: Arc::new(GitWorkspaces::new(manager, merge_back)),
    }
}

fn contract() -> OpenContract {
    OpenContract::planned("c1", "t".into(), "add it", "it exists")
}

/// Wait until the sandbox holds a spare at `commit`.
fn wait_spare(f: &Fixture, commit: &str) {
    let end = Instant::now() + Duration::from_secs(120);
    while f.ws.manager.spare_commit().as_deref() != Some(commit) {
        assert!(Instant::now() < end, "no spare at {commit} in 120 s");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn spare_dirs(base: &Path) -> Vec<String> {
    std::fs::read_dir(base)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("spare-"))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_second_prepare_in_a_large_repository_claims_the_spare() {
    let f = fixture(LARGE);
    let tip = git(&f.root, &["rev-parse", "kgraf/r-1"]);
    f.ws.warm_spare();
    wait_spare(&f, &tip);
    let first =
        f.ws.prepare(&contract(), &"w-1".into())
            .await
            .expect("first");
    // The claim refills after itself.
    wait_spare(&f, &tip);
    let second =
        f.ws.prepare(&contract(), &"w-2".into())
            .await
            .expect("second");
    assert_eq!(git(&first, &["rev-parse", "HEAD"]), tip);
    assert_eq!(git(&second, &["rev-parse", "HEAD"]), tip);
    let lines = f.ws.take_claim_notices();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].worker == "w-1" && lines[0].detail.contains("claimed the spare"),
        "{lines:?}"
    );
    assert!(
        lines[1].worker == "w-2" && lines[1].detail.contains("claimed the spare"),
        "{lines:?}"
    );
}

#[tokio::test]
async fn a_small_repository_never_makes_a_spare() {
    let f = fixture(20);
    f.ws.warm_spare();
    f.ws.prepare(&contract(), &"w-1".into())
        .await
        .expect("first");
    f.ws.prepare(&contract(), &"w-2".into())
        .await
        .expect("second");
    // Let the detached refills finish before looking.
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(f.ws.manager.spare_commit(), None);
    assert!(spare_dirs(&f.base).is_empty());
    let lines = f.ws.take_claim_notices();
    assert!(
        lines.iter().all(|l| l.detail.contains("made fresh")),
        "no line says claimed: {lines:?}"
    );
}

#[tokio::test]
async fn closing_leaves_no_spare_directory_or_registration() {
    let f = fixture(LARGE);
    let tip = git(&f.root, &["rev-parse", "kgraf/r-1"]);
    f.ws.warm_spare();
    wait_spare(&f, &tip);
    assert_eq!(spare_dirs(&f.base).len(), 1);
    f.ws.close_spare();
    assert!(spare_dirs(&f.base).is_empty());
    assert_eq!(f.ws.manager.spare_commit(), None);
    assert!(!git(&f.root, &["worktree", "list"]).contains("spare-"));
}

#[tokio::test]
async fn a_refill_still_running_at_close_removes_what_it_made() {
    let f = fixture(LARGE);
    f.ws.warm_spare();
    // The refill is inside its checkout now; close does not wait for it.
    f.ws.close_spare();
    // A refill of this size takes about 2 s (checkout plus the 1.1 s settle
    // the sandbox waits out); 10 s leaves a wide margin.
    std::thread::sleep(Duration::from_secs(10));
    assert!(spare_dirs(&f.base).is_empty());
    assert_eq!(f.ws.manager.spare_commit(), None);
}

#[tokio::test]
async fn dropping_the_workspaces_removes_the_spare() {
    let f = fixture(LARGE);
    let tip = git(&f.root, &["rev-parse", "kgraf/r-1"]);
    f.ws.warm_spare();
    wait_spare(&f, &tip);
    let base = f.base.clone();
    let Fixture { ws, _dir, .. } = f;
    drop(ws);
    assert!(spare_dirs(&base).is_empty());
}

#[tokio::test]
async fn a_spare_at_an_old_base_is_not_used_after_the_tip_moves() {
    let f = fixture(LARGE);
    let old = git(&f.root, &["rev-parse", "kgraf/r-1"]);
    f.ws.warm_spare();
    wait_spare(&f, &old);
    // A merge moves the integration branch.
    std::fs::write(f.root.join("moved.txt"), "moved\n").expect("write");
    commit(&f.root, "moved");
    git(&f.root, &["branch", "-f", "kgraf/r-1", "HEAD"]);
    let new = git(&f.root, &["rev-parse", "kgraf/r-1"]);
    assert_ne!(old, new);
    let root =
        f.ws.prepare(&contract(), &"w-1".into())
            .await
            .expect("prepare");
    assert_eq!(
        git(&root, &["rev-parse", "HEAD"]),
        new,
        "the worker is at the new tip"
    );
    assert!(root.join("moved.txt").exists());
    let lines = f.ws.take_claim_notices();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].detail.contains("stale"), "{lines:?}");
    assert!(!lines[0].detail.contains("claimed"), "{lines:?}");
    // The refill after that claim is at the new tip.
    wait_spare(&f, &new);
}

/// The provider hands the orchestrator each claim once, in order, and writes
/// nothing itself: the trace is the orchestrator's.
#[tokio::test]
async fn each_claim_is_handed_over_once_and_closing_adds_none() {
    let f = fixture(LARGE);
    let tip = git(&f.root, &["rev-parse", "kgraf/r-1"]);
    f.ws.warm_spare();
    wait_spare(&f, &tip);
    f.ws.prepare(&contract(), &"w-1".into())
        .await
        .expect("prepare");
    let first = f.ws.take_claim_notices();
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0].worker, "w-1");
    assert!(first[0].detail.contains("claimed the spare"), "{first:?}");
    assert!(f.ws.take_claim_notices().is_empty(), "taken once");
    f.ws.close_spare();
    assert!(f.ws.take_claim_notices().is_empty(), "close adds none");
}
