//! Reuse of released worktrees and the warm build pool through the host's
//! workspaces: real git in temp repositories, the sandbox's recycle and pool
//! underneath, an injected toolchain probe and free-space reading.

use crate::config::WorktreeRetention;
use crate::workspaces::GitWorkspaces;
use kgraf_orchestrator::{OpenContract, Workspaces};
use kgraf_sandbox::warm_pool::{PoolLimits, WARM_DIR};
use kgraf_sandbox::{MergeBack, ToolchainProbe, WarmPool, WorkspaceManager};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    base: PathBuf,
    manager: Arc<WorkspaceManager>,
    merge_back: Arc<MergeBack>,
}

/// A probe whose id the test can change, as a toolchain update would.
#[derive(Clone)]
struct Probe(Arc<AtomicU64>);

impl ToolchainProbe for Probe {
    fn id(&self, _tree: &Path) -> Result<String, String> {
        Ok(format!(
            "rustc\ncommit-hash: h{}\n",
            self.0.load(Ordering::SeqCst)
        ))
    }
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

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("dir");
    let root = dir.path().join("repo");
    let base = dir.path().join("ws");
    std::fs::create_dir_all(root.join("src")).expect("mkdir");
    git(&root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join("src/lib.rs"), "pub fn f() {}\n").expect("write");
    std::fs::write(root.join(".gitignore"), "target/\n").expect("write");
    git(&root, &["add", "."]);
    git(
        &root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "init",
        ],
    );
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
        manager,
        merge_back,
    }
}

/// One run's workspaces with `probe`, and a pool of `max` entries whose
/// free-space reading is `free`.
fn run(f: &Fixture, probe: &Probe, max: usize, free: Arc<AtomicU64>) -> GitWorkspaces {
    let base = f.base.clone();
    GitWorkspaces::new(f.manager.clone(), f.merge_back.clone()).with_reuse(
        Box::new(probe.clone()),
        Box::new(move || {
            let free = free.clone();
            WarmPool::open_with(
                &base,
                PoolLimits {
                    max_entries: max,
                    min_free_bytes: 1000,
                },
                Box::new(move |_: &Path| Ok(free.load(Ordering::SeqCst))),
            )
        }),
    )
}

/// Whether this file system makes copy-on-write clones: where it does not,
/// the pool takes nothing, and the tests check that instead.
fn clones(f: &Fixture) -> bool {
    kgraf_sandbox::warm_pool::clone_works(&f.base).is_ok()
}

fn plenty() -> Arc<AtomicU64> {
    Arc::new(AtomicU64::new(u64::MAX))
}

fn contract() -> OpenContract {
    OpenContract::planned("c1", "t".into(), "add it", "it exists")
}

/// What a worker's build leaves in its build folder.
fn build_in(f: &Fixture, name: &str, marker: &str) -> PathBuf {
    let build = f.base.join(".scratch").join(name).join("target");
    std::fs::create_dir_all(build.join("debug/deps")).expect("mkdir");
    std::fs::write(build.join("debug/deps/libdep.rlib"), marker).expect("write");
    build
}

fn pool_entries(f: &Fixture) -> Vec<PathBuf> {
    match std::fs::read_dir(f.base.join(WARM_DIR)) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("entry-"))
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[tokio::test]
async fn the_next_attempt_reuses_a_released_tree_and_its_build_folder() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    std::fs::write(first.join("stray.txt"), "left behind").expect("write");
    ws.release(&first, false).await;
    assert!(first.is_dir(), "kept for the next attempt, not deleted");

    let second = ws.prepare(&contract(), &"w-2".into()).await.expect("w-2");
    assert_eq!(second, f.manager.base().join("w-2"));
    assert!(!first.exists(), "the kept tree was renamed");
    assert!(!second.join("stray.txt").exists(), "cleaned");
    assert_eq!(
        git(&second, &["rev-parse", "HEAD"]),
        git(&f.root, &["rev-parse", "kgraf/r-1"])
    );
    assert_eq!(
        std::fs::read_to_string(f.base.join(".scratch/w-2/target/debug/deps/libdep.rlib"))
            .expect("the build folder came along"),
        "warm"
    );
    let lines = ws.take_claim_notices();
    assert!(
        lines
            .iter()
            .any(|l| l.worker == "w-2" && l.detail.contains("reused a released worktree")),
        "{lines:?}"
    );
    assert!(ws.take_problems().is_empty());
    ws.release(&second, false).await;
    ws.close_spare();
}

/// A reuse that fails a check: the kept tree is deleted, a fresh one made,
/// and the run's report carries exactly one warning with the reason.
#[tokio::test]
async fn a_failed_reuse_check_is_one_warning_and_a_fresh_tree() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    ws.release(&first, false).await;
    probe.0.store(2, Ordering::SeqCst);

    let second = ws.prepare(&contract(), &"w-2".into()).await.expect("w-2");
    assert!(!first.exists() && !f.base.join(".scratch/w-1").exists());
    assert!(second.join("src/lib.rs").is_file());
    assert!(
        !f.base.join(".scratch/w-2/target").exists(),
        "a fresh tree builds cold"
    );
    let problems = ws.take_problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("w-2") && problems[0].contains("toolchain changed"),
        "{problems:?}"
    );
    ws.close_spare();
}

#[tokio::test]
async fn a_tree_without_a_build_folder_or_kept_by_its_caller_is_not_reused() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    // No build folder: removed as before.
    let bare = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    ws.release(&bare, false).await;
    assert!(!bare.exists());
    // Released with `keep`: its worker continues in it, so it is never
    // reset for another attempt.
    let kept = ws.prepare(&contract(), &"w-2".into()).await.expect("w-2");
    build_in(&f, "w-2", "mine");
    ws.release(&kept, true).await;
    let next = ws.prepare(&contract(), &"w-3".into()).await.expect("w-3");
    assert!(kept.is_dir(), "a kept tree stays as it is");
    assert_eq!(
        std::fs::read_to_string(f.base.join(".scratch/w-2/target/debug/deps/libdep.rlib"))
            .expect("its build folder stays"),
        "mine"
    );
    let lines = ws.take_claim_notices();
    assert!(
        lines.iter().all(|l| !l.detail.contains("reused")),
        "{lines:?}"
    );
    ws.release(&next, false).await;
    ws.close_spare();
}

#[tokio::test]
async fn the_keep_policy_never_reuses_or_removes() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty()).with_retention(WorktreeRetention::Keep);
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    ws.release(&first, false).await;
    ws.prepare(&contract(), &"w-2".into()).await.expect("w-2");
    ws.close_spare();
    assert!(first.is_dir(), "kept for the user");
    assert!(pool_entries(&f).is_empty());
}

/// The run's close gives the kept tree's build folder to the pool; the next
/// run's first attempt gets a clone of it, with its sources marked changed.
#[tokio::test]
async fn run_close_pools_the_build_and_the_next_run_seeds_from_it() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let one = run(&f, &probe, 2, plenty());
    let first = one.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    one.release(&first, false).await;
    one.close_spare();
    assert!(!first.exists(), "removed at run close");
    if !clones(&f) {
        // No clone here: the pool takes nothing, and says so once.
        assert!(pool_entries(&f).is_empty());
        let problems = one.take_problems();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("no copy-on-write clone")),
            "{problems:?}"
        );
        return;
    }
    assert_eq!(pool_entries(&f).len(), 1);
    drop(one);

    let two = run(&f, &probe, 2, plenty());
    let next = two.prepare(&contract(), &"w-9".into()).await.expect("w-9");
    let seeded = f.base.join(".scratch/w-9/target/debug/deps/libdep.rlib");
    let lines = two.take_claim_notices();
    let problems = two.take_problems();
    {
        assert_eq!(std::fs::read_to_string(&seeded).expect("read"), "warm");
        assert!(
            lines
                .iter()
                .any(|l| l.worker == "w-9" && l.detail.contains("cloned from the warm pool")),
            "{lines:?}"
        );
        let source = std::fs::metadata(next.join("src/lib.rs"))
            .and_then(|m| m.modified())
            .expect("mtime");
        let output = std::fs::metadata(&seeded)
            .and_then(|m| m.modified())
            .expect("mtime");
        assert!(source > output, "sources are newer than the cloned outputs");
        assert!(problems.is_empty(), "{problems:?}");
    }
    two.release(&next, false).await;
    two.close_spare();
}

/// A clone that cannot be made is a cold build with the reason in the report.
#[cfg(unix)]
#[tokio::test]
async fn a_forced_clone_failure_builds_cold_with_its_reason() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let one = run(&f, &probe, 2, plenty());
    let first = one.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    one.release(&first, false).await;
    one.close_spare();
    drop(one);
    if !clones(&f) {
        // No pool where no clone exists; covered above.
        return;
    }
    let entry = pool_entries(&f).pop().expect("an entry");
    let locked = entry.join("target/debug/deps/locked.rlib");
    std::fs::write(&locked, "x").expect("write");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    if std::fs::read(&locked).is_ok() {
        // Running as root: nothing can be made unreadable.
        return;
    }

    let two = run(&f, &probe, 2, plenty());
    let next = two.prepare(&contract(), &"w-2".into()).await.expect("w-2");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    assert!(!f.base.join(".scratch/w-2/target").exists(), "cold");
    let problems = two.take_problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("builds cold") && problems[0].contains("no clone"),
        "{problems:?}"
    );
    two.release(&next, false).await;
    two.close_spare();
}

/// Many releases and runs: the pool never passes its count; under the disk
/// floor it evicts, takes nothing, and says so once.
#[tokio::test]
async fn the_pool_stays_within_its_count_and_its_disk_floor() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let free = plenty();
    let clone = clones(&f);
    for round in 0..3 {
        let ws = run(&f, &probe, 2, free.clone());
        for i in 0..3 {
            let name = format!("r{round}-{i}");
            let root = ws
                .prepare(&contract(), &name.as_str().into())
                .await
                .expect("prepare");
            // A reused tree already has the folder; a fresh one gets one.
            build_in(&f, &name, &name);
            ws.release(&root, false).await;
            assert!(pool_entries(&f).len() <= 2, "{:?}", pool_entries(&f));
        }
        ws.close_spare();
        assert!(pool_entries(&f).len() <= 2);
        let problems = ws.take_problems();
        if clone {
            assert!(problems.is_empty(), "{problems:?}");
        } else {
            // No clone here: nothing joins, said once per run.
            assert_eq!(problems.len(), 1, "{problems:?}");
            assert!(
                problems[0].contains("no copy-on-write clone"),
                "{problems:?}"
            );
        }
    }
    if !clone {
        assert!(pool_entries(&f).is_empty());
        return;
    }
    assert_eq!(pool_entries(&f).len(), 2);

    free.store(10, Ordering::SeqCst);
    let ws = run(&f, &probe, 2, free.clone());
    for i in 0..2 {
        let name = format!("low-{i}");
        let root = ws
            .prepare(&contract(), &name.as_str().into())
            .await
            .expect("prepare");
        build_in(&f, &name, &name);
        ws.release(&root, false).await;
    }
    ws.close_spare();
    assert!(pool_entries(&f).is_empty(), "evicted under the floor");
    let problems = ws.take_problems();
    assert_eq!(
        problems
            .iter()
            .filter(|p| p.contains("took no build folder"))
            .count(),
        1,
        "{problems:?}"
    );
}

#[tokio::test]
async fn a_kept_tree_asked_for_by_name_is_handed_back_unchanged() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    std::fs::write(first.join("work.txt"), "unsaved").expect("write");
    ws.release(&first, false).await;
    let back = ws.reuse().reclaim("w-1").expect("in the slot");
    assert_eq!(back.root(), first);
    assert!(first.join("work.txt").is_file(), "not reset");
    assert!(ws.reuse().reclaim("w-1").is_none(), "taken once");
    f.manager.remove(back).expect("remove");
    ws.close_spare();
}

/// A worker can replace its build folder by a link to any folder. Such a
/// tree is never kept, its link never joins the pool, and nothing is cloned.
#[cfg(unix)]
#[tokio::test]
async fn a_linked_build_folder_is_never_kept_pooled_or_cloned() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    let secret = f._dir.path().join("secret");
    std::fs::create_dir_all(&secret).expect("mkdir");
    std::fs::write(secret.join("key"), "s").expect("write");
    let scratch = f.base.join(".scratch/w-1");
    std::os::unix::fs::symlink(&secret, scratch.join("target")).expect("link");
    ws.release(&first, false).await;
    assert!(!first.exists(), "not kept: removed as before");
    ws.close_spare();
    assert!(pool_entries(&f).is_empty());
    let next = run(&f, &probe, 2, plenty());
    let w2 = next.prepare(&contract(), &"w-2".into()).await.expect("w-2");
    assert!(std::fs::symlink_metadata(f.base.join(".scratch/w-2/target")).is_err());
    assert!(
        secret.join("key").is_file(),
        "the link's target is untouched"
    );
    next.release(&w2, false).await;
    next.close_spare();
}

/// Only cargo's cache folders are kept from a released build folder.
#[tokio::test]
async fn a_kept_build_folder_keeps_only_cargo_s_cache() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    let build = build_in(&f, "w-1", "warm");
    for extra in ["tmp/fixture", "doc/index.html", "criterion/r", "debug/app"] {
        let p = build.join(extra);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(&p, "x").expect("write");
    }
    ws.release(&first, false).await;
    let second = ws.prepare(&contract(), &"w-2".into()).await.expect("w-2");
    let kept = f.base.join(".scratch/w-2/target");
    assert!(kept.join("debug/deps/libdep.rlib").is_file());
    for gone in ["tmp", "doc", "criterion", "debug/app"] {
        assert!(!kept.join(gone).exists(), "{gone} was kept");
    }
    ws.release(&second, false).await;
    ws.close_spare();
}

/// A build folder whose own compiler record names another compiler than
/// the one named at release is not kept.
#[tokio::test]
async fn a_build_folder_made_by_another_compiler_is_not_kept() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    let build = build_in(&f, "w-1", "warm");
    std::fs::write(
        build.join(".rustc_info.json"),
        r#"{"outputs":{"1":{"success":true,"status":"","code":0,"stdout":"rustc\ncommit-hash: other\n","stderr":""}}}"#,
    )
    .expect("write");
    ws.release(&first, false).await;
    assert!(!first.exists(), "not kept");
    let problems = ws.take_problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("another compiler"), "{problems:?}");
    ws.close_spare();
}

/// A kept tree whose stamp went missing still goes at close, and the
/// report says why its build folder did not join the pool.
#[tokio::test]
async fn a_missing_stamp_at_close_is_said() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    ws.release(&first, false).await;
    std::fs::remove_file(f.base.join(".scratch/w-1/toolchain-stamp")).expect("rm");
    ws.close_spare();
    assert!(!first.exists());
    let problems = ws.take_problems();
    assert!(
        problems.iter().any(|p| p.contains("no toolchain stamp")),
        "{problems:?}"
    );
}

/// A pool with entries of other toolchains only: the attempt builds cold,
/// and the trace says why.
#[tokio::test]
async fn no_entry_of_this_toolchain_is_said_in_the_trace() {
    let f = fixture();
    if !clones(&f) {
        return;
    }
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let one = run(&f, &probe, 2, plenty());
    let first = one.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    one.release(&first, false).await;
    one.close_spare();
    drop(one);
    probe.0.store(2, Ordering::SeqCst);
    let two = run(&f, &probe, 2, plenty());
    let next = two.prepare(&contract(), &"w-2".into()).await.expect("w-2");
    let lines = two.take_claim_notices();
    assert!(
        lines
            .iter()
            .any(|l| l.worker == "w-2" && l.detail.contains("none of the 1 warm build folders")),
        "{lines:?}"
    );
    two.release(&next, false).await;
    two.close_spare();
}

/// An offer after the run closed is settled at once, never left kept.
#[tokio::test]
async fn an_offer_after_close_is_settled_at_once() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    let held = ws.get(&first).expect("live");
    ws.close_spare();
    ws.reuse().offer(held);
    assert!(!first.exists());
    assert!(ws.reuse().reclaim("w-1").is_none());
}

/// What a file system with no copy-on-write clone does, on any machine: the
/// pool takes nothing, each run says so once, and no attempt reports a cold
/// build for a pool that could never seed.
#[tokio::test]
async fn where_no_clone_exists_the_pool_takes_nothing_and_says_so_once() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    for round in 0..2 {
        let base = f.base.clone();
        let ws = GitWorkspaces::new(f.manager.clone(), f.merge_back.clone()).with_reuse(
            Box::new(probe.clone()),
            Box::new(move || {
                WarmPool::open_with(
                    &base,
                    PoolLimits::default(),
                    Box::new(|_: &Path| Ok(u64::MAX)),
                )
                .map(|(pool, found)| {
                    (
                        pool.with_clone_probe(Box::new(|_: &Path| Err("no clone".into()))),
                        found,
                    )
                })
            }),
        );
        for i in 0..3 {
            let name = format!("n{round}-{i}");
            let root = ws
                .prepare(&contract(), &name.as_str().into())
                .await
                .expect("prepare");
            build_in(&f, &name, &name);
            ws.release(&root, false).await;
        }
        ws.close_spare();
        assert!(pool_entries(&f).is_empty());
        let problems = ws.take_problems();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].contains("no copy-on-write clone"),
            "{problems:?}"
        );
    }
}

/// A worker leaves its stamp's name as a link to a host file: the offer
/// never writes through it, and the link's target keeps its bytes.
#[cfg(unix)]
#[tokio::test]
async fn a_linked_stamp_at_offer_never_writes_through() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    let secret = f._dir.path().join("authorized_keys");
    std::fs::write(&secret, "ssh-key").expect("write");
    let stamp = f.base.join(".scratch/w-1/toolchain-stamp");
    std::os::unix::fs::symlink(&secret, &stamp).expect("link");
    ws.release(&first, false).await;
    assert_eq!(std::fs::read_to_string(&secret).expect("read"), "ssh-key");
    assert!(std::fs::symlink_metadata(&stamp).expect("stamp").is_file());
    assert!(first.is_dir(), "kept, with its own stamp");
    ws.close_spare();
    assert_eq!(std::fs::read_to_string(&secret).expect("read"), "ssh-key");
}

/// A process left running in the released tree: nothing is pruned, kept or
/// removed; the report says the next start removes it.
#[cfg(unix)]
#[tokio::test]
async fn a_tree_with_a_running_process_is_not_touched_at_offer() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    let build = build_in(&f, "w-1", "warm");
    std::fs::create_dir_all(build.join("tmp")).expect("mkdir");
    std::fs::write(build.join("tmp/fixture"), "x").expect("write");
    let held = ws.get(&first).expect("live");
    let hold_path = held.hold_file().to_path_buf();
    std::fs::create_dir_all(hold_path.parent().expect("parent")).expect("mkdir");
    let hold = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&hold_path)
        .expect("hold");
    hold.lock_shared().expect("lock");
    ws.release(&first, false).await;
    assert!(build.join("tmp/fixture").is_file(), "nothing pruned");
    assert!(first.is_dir(), "not removed under the process");
    assert!(ws.reuse().reclaim("w-1").is_none(), "not kept");
    let problems = ws.take_problems();
    assert!(
        problems.iter().any(|p| p.contains("still runs")),
        "{problems:?}"
    );
    hold.unlock().expect("unlock");
    f.manager
        .remove(held)
        .expect("removed once the process ended");
    ws.close_spare();
}

/// A backend that does not confine writes completely: no tree is kept or
/// recycled, nothing is pooled, and the trace says why once per run.
#[tokio::test]
async fn a_partial_backend_never_recycles_and_says_so_once() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let base = f.base.clone();
    let ws = GitWorkspaces::new(f.manager.clone(), f.merge_back.clone()).with_partial_backend(
        Box::new(probe.clone()),
        Box::new(move || {
            WarmPool::open_with(
                &base,
                PoolLimits::default(),
                Box::new(|_: &Path| Ok(u64::MAX)),
            )
        }),
    );
    for i in 0..3 {
        let name = format!("p-{i}");
        let root = ws
            .prepare(&contract(), &name.as_str().into())
            .await
            .expect("prepare");
        assert!(
            !f.base.join(format!(".scratch/{name}/target")).exists(),
            "never seeded"
        );
        build_in(&f, &name, "warm");
        ws.release(&root, false).await;
        assert!(!root.exists(), "removed at release, as before");
    }
    ws.close_spare();
    assert!(pool_entries(&f).is_empty());
    let lines = ws.take_claim_notices();
    assert!(
        lines.iter().all(|l| !l.detail.contains("reused")),
        "{lines:?}"
    );
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.detail.contains("reuse and the warm build pool are off"))
            .count(),
        1,
        "{lines:?}"
    );
    assert!(ws.take_problems().is_empty());
}

/// A kept tree a process runs in again at close: one report line, and the
/// tree is left for the next start.
#[cfg(unix)]
#[tokio::test]
async fn a_busy_tree_at_close_is_one_line() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    build_in(&f, "w-1", "warm");
    let held = ws.get(&first).expect("live");
    ws.release(&first, false).await;
    std::fs::create_dir_all(held.hold_file().parent().expect("parent")).expect("mkdir");
    let hold = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(held.hold_file())
        .expect("hold");
    hold.lock_shared().expect("lock");
    ws.close_spare();
    let problems = ws.take_problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(first.is_dir());
    hold.unlock().expect("unlock");
    f.manager.remove(held).expect("remove");
}

/// A compiler that reports no commit: trees are still kept, and the trace
/// says once that the builder was not checked.
#[tokio::test]
async fn an_unknown_commit_is_a_note_said_once() {
    struct Unknown;
    impl ToolchainProbe for Unknown {
        fn id(&self, _tree: &Path) -> Result<String, String> {
            Ok("rustc\ncommit-hash: unknown\n".into())
        }
    }
    let f = fixture();
    let base = f.base.clone();
    let ws = GitWorkspaces::new(f.manager.clone(), f.merge_back.clone()).with_reuse(
        Box::new(Unknown),
        Box::new(move || {
            WarmPool::open_with(
                &base,
                PoolLimits::default(),
                Box::new(|_: &Path| Ok(u64::MAX)),
            )
        }),
    );
    for i in 0..3 {
        let name = format!("u-{i}");
        let root = ws
            .prepare(&contract(), &name.as_str().into())
            .await
            .expect("prepare");
        build_in(&f, &name, "warm");
        std::fs::write(
            f.base
                .join(format!(".scratch/{name}/target/.rustc_info.json")),
            "commit-hash: unknown",
        )
        .expect("write");
        ws.release(&root, false).await;
    }
    let lines = ws.take_claim_notices();
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.detail.contains("reports no commit"))
            .count(),
        1,
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.detail.contains("reused")),
        "{lines:?}"
    );
    assert!(ws.take_problems().is_empty());
    ws.close_spare();
}

/// A released build folder's size reaches admission's estimate.
#[tokio::test]
async fn a_released_build_folder_s_size_reaches_the_estimate() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let sizes = Arc::new(crate::build_sizes::BuildSizes::default());
    let ws = run(&f, &probe, 2, plenty()).with_build_sizes(sizes.clone());
    let first = ws.prepare(&contract(), &"w-1".into()).await.expect("w-1");
    let build = build_in(&f, "w-1", "warm");
    std::fs::write(build.join("debug/deps/big.rlib"), vec![1u8; 1 << 20]).expect("write");
    assert_eq!(
        sizes.estimate(),
        None,
        "nothing is measured before a release"
    );
    ws.release(&first, false).await;
    ws.close_spare();
    let estimate = sizes.estimate().expect("measured at the release");
    assert!(estimate >= 1 << 20, "{estimate}");
}

/// A unit cargo recorded (`kept`, hash file `hash`) and what a build that
/// never finished left (`left`: a record folder with no record, and a
/// 1000-byte output).
fn recorded_and_left(build: &Path, kept: &str, hash: &str, left: &str) {
    let dir = build.join(format!("debug/.fingerprint/app-{kept}"));
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(
        dir.join("bin-app.json"),
        r#"{"features":"[]","profile":1,"compile_kind":0,"deps":[]}"#,
    )
    .expect("write");
    std::fs::write(dir.join("bin-app"), hash).expect("write");
    let dir = build.join(format!("debug/.fingerprint/bad-{left}"));
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join("invoked.timestamp"), "x").expect("write");
    std::fs::write(build.join(format!("debug/deps/bad-{left}.d")), [0u8; 1000]).expect("write");
}

/// What keeping a build folder pruned reaches the trace: the removed
/// outputs at each keep that removed any, and each reason none were removed
/// once per run.
#[tokio::test]
async fn a_kept_build_folder_s_prune_is_said_in_the_trace() {
    let f = fixture();
    let probe = Probe(Arc::new(AtomicU64::new(1)));
    let ws = run(&f, &probe, 2, plenty());
    // Folders with no cargo records: not pruned, said once.
    for name in ["w-1", "w-2"] {
        let root = ws.prepare(&contract(), &name.into()).await.expect(name);
        build_in(&f, name, "warm");
        ws.release(&root, false).await;
    }
    let lines = ws.take_claim_notices();
    let said = |lines: &[kgraf_orchestrator::ClaimNotice], needle: &str| {
        lines
            .iter()
            .filter(|l| {
                l.detail
                    .contains("unaccounted build outputs are not pruned")
                    && l.detail.contains(needle)
            })
            .count()
    };
    assert_eq!(said(&lines, "no fingerprint records"), 1, "{lines:?}");
    // Leftovers of a build that never finished: pruned, and said.
    let root = ws.prepare(&contract(), &"w-3".into()).await.expect("w-3");
    let build = build_in(&f, "w-3", "warm");
    std::fs::remove_file(build.join("debug/deps/libdep.rlib")).expect("rm");
    let (kept, left) = ("00000000000000a1", "00000000000000a2");
    recorded_and_left(&build, kept, "0000000000000001", left);
    ws.release(&root, false).await;
    let lines = ws.take_claim_notices();
    assert!(
        lines.iter().any(|l| l.worker == "w-3"
            && l.detail
                .contains("kept build folder pruned of 2 old or unaccounted outputs")),
        "{lines:?}"
    );
    assert!(!build.join(format!("debug/deps/bad-{left}.d")).exists());
    assert!(
        build
            .join(format!("debug/.fingerprint/app-{kept}"))
            .is_dir()
    );
    // Another reason is said too: one per reason, not one per run.
    let root = ws.prepare(&contract(), &"w-4".into()).await.expect("w-4");
    let build = build_in(&f, "w-4", "warm");
    recorded_and_left(&build, kept, "garbled", left);
    ws.release(&root, false).await;
    let lines = ws.take_claim_notices();
    assert_eq!(said(&lines, "is not a fingerprint"), 1, "{lines:?}");
    assert!(build.join(format!("debug/deps/bad-{left}.d")).exists());
    assert!(ws.take_problems().is_empty());
    ws.close_spare();
}
