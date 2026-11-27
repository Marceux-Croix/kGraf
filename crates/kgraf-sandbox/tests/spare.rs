//! The spare worktree against the real git CLI. Assertions read git's own
//! output and the filesystem.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use common::{Fixture, fixture, git};
use kgraf_sandbox::{
    FreshReason, LOCK_TAG, SpareClaim, SpareStatus, WorkspaceManager, WorkspaceSpec,
};

fn spec(name: &str) -> WorkspaceSpec<'_> {
    WorkspaceSpec {
        name,
        base: "HEAD",
        branch: None,
    }
}

fn commit_all(repo: &Path, msg: &str) {
    git(repo, &["add", "."]);
    git(
        repo,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            msg,
        ],
    );
}

/// A fixture with enough tracked files that a spare is kept.
fn big_fixture() -> Fixture {
    let f = fixture();
    let dir = f.repo.join("src");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..1600 {
        std::fs::write(dir.join(format!("f{i}.txt")), format!("{i}\n")).unwrap();
    }
    commit_all(&f.repo, "many files");
    f
}

fn manager(f: &Fixture) -> WorkspaceManager {
    let mgr = WorkspaceManager::open(&f.repo, &f.base).unwrap();
    mgr.startup().unwrap();
    mgr
}

/// The path of the registered spare worktree.
fn spare_path(mgr: &WorkspaceManager) -> PathBuf {
    mgr.list()
        .unwrap()
        .into_iter()
        .map(|e| e.path)
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("spare-"))
        })
        .expect("a registered spare")
}

fn status(dir: &Path) -> String {
    git(
        dir,
        &[
            "status",
            "--porcelain",
            "--ignored",
            "--untracked-files=all",
        ],
    )
}

#[test]
fn a_small_repository_keeps_no_spare() {
    let f = fixture();
    let mgr = manager(&f);
    assert!(matches!(
        mgr.prepare_spare("HEAD").unwrap(),
        SpareStatus::SmallRepository(n) if n < 10
    ));
    let (ws, how) = mgr.create_with_spare(&spec("w1")).unwrap();
    assert_eq!(how, SpareClaim::Fresh(FreshReason::NoSpare));
    assert!(ws.root().join("README").is_file());
}

#[test]
fn a_claimed_spare_is_clean_at_the_base_and_locked_under_the_new_name() {
    let f = big_fixture();
    let mgr = manager(&f);
    assert_eq!(mgr.prepare_spare("HEAD").unwrap(), SpareStatus::Ready);
    let old = spare_path(&mgr);

    let (ws, how) = mgr.create_with_spare(&spec("w1")).unwrap();
    assert_eq!(how, SpareClaim::Claimed);
    assert_eq!(ws.head(), git(&f.repo, &["rev-parse", "HEAD"]));
    assert_eq!(git(ws.root(), &["rev-parse", "HEAD"]), ws.head());
    assert_eq!(status(ws.root()), "");
    assert!(ws.root().join("src/f1599.txt").is_file());
    assert!(ws.scratch().is_dir());
    assert!(!old.exists(), "the spare directory was renamed");
    let list = mgr.list().unwrap();
    assert!(list.iter().all(|e| e.path != old));
    let entry = list.iter().find(|e| e.path == ws.root()).expect("listed");
    let reason = entry.locked.as_deref().expect("locked");
    assert!(reason.starts_with(&format!("{LOCK_TAG}:pid={}", std::process::id())));
    assert!(reason.ends_with("name=w1"), "{reason}");
    assert!(entry.detached);
    // The worker's gitlink still resolves: git works inside the worktree.
    ws.verify_gitlink().unwrap();
    assert!(mgr.spare_commit().is_none());
    mgr.remove(ws).unwrap();
}

#[test]
fn a_claim_on_a_branch_creates_the_branch_at_the_base() {
    let f = big_fixture();
    let mgr = manager(&f);
    mgr.prepare_spare("HEAD").unwrap();
    let (ws, how) = mgr
        .create_with_spare(&WorkspaceSpec {
            name: "w1",
            base: "HEAD",
            branch: Some("attempt-1"),
        })
        .unwrap();
    assert_eq!(how, SpareClaim::Claimed);
    assert_eq!(git(ws.root(), &["branch", "--show-current"]), "attempt-1");
    assert_eq!(
        git(&f.repo, &["rev-parse", "attempt-1"]),
        git(&f.repo, &["rev-parse", "HEAD"])
    );
}

#[test]
fn a_dirty_spare_is_never_used() {
    let f = big_fixture();
    let mgr = manager(&f);
    mgr.prepare_spare("HEAD").unwrap();
    let spare = spare_path(&mgr);
    std::fs::write(spare.join("stray.txt"), "left behind\n").unwrap();

    let (ws, how) = mgr.create_with_spare(&spec("w1")).unwrap();
    assert!(
        matches!(&how, SpareClaim::Fresh(FreshReason::Dirty(s)) if s.contains("stray.txt")),
        "{how:?}"
    );
    assert!(how.to_string().contains("spare not used"));
    assert!(!ws.root().join("stray.txt").exists());
    assert_eq!(status(ws.root()), "");
    assert!(!spare.exists(), "the dirty spare is removed");
    assert!(mgr.list().unwrap().iter().all(|e| e.path != spare));
}

#[test]
fn an_ignored_file_makes_the_spare_dirty() {
    let f = big_fixture();
    let mgr = manager(&f);
    mgr.prepare_spare("HEAD").unwrap();
    let spare = spare_path(&mgr);
    std::fs::create_dir_all(spare.join("target")).unwrap();
    std::fs::write(spare.join("target/junk"), "x").unwrap();
    let (ws, how) = mgr.create_with_spare(&spec("w1")).unwrap();
    assert!(matches!(how, SpareClaim::Fresh(FreshReason::Dirty(_))));
    assert!(!ws.root().join("target").exists());
}

#[test]
fn a_modified_tracked_file_makes_the_spare_dirty() {
    let f = big_fixture();
    let mgr = manager(&f);
    mgr.prepare_spare("HEAD").unwrap();
    let spare = spare_path(&mgr);
    std::fs::write(spare.join("README"), "changed\n").unwrap();
    let (ws, how) = mgr.create_with_spare(&spec("w1")).unwrap();
    assert!(matches!(how, SpareClaim::Fresh(FreshReason::Dirty(_))));
    assert_eq!(
        std::fs::read_to_string(ws.root().join("README")).unwrap(),
        "hello\n"
    );
}

#[test]
fn a_spare_at_another_commit_is_stale_and_replaced() {
    let f = big_fixture();
    let mgr = manager(&f);
    mgr.prepare_spare("HEAD").unwrap();
    let old = git(&f.repo, &["rev-parse", "HEAD"]);
    std::fs::write(f.repo.join("NEW"), "new\n").unwrap();
    commit_all(&f.repo, "second");
    let new = git(&f.repo, &["rev-parse", "HEAD"]);

    let (ws, how) = mgr.create_with_spare(&spec("w1")).unwrap();
    assert_eq!(
        how,
        SpareClaim::Fresh(FreshReason::Stale {
            spare: old,
            wanted: new.clone()
        })
    );
    assert_eq!(ws.head(), new);
    assert!(ws.root().join("NEW").is_file());

    // A refill after the base moved makes the new spare at the new commit.
    assert_eq!(mgr.prepare_spare("HEAD").unwrap(), SpareStatus::Ready);
    assert_eq!(mgr.spare_commit().as_deref(), Some(new.as_str()));
}

#[test]
fn refilling_over_an_old_spare_removes_it() {
    let f = big_fixture();
    let mgr = manager(&f);
    mgr.prepare_spare("HEAD").unwrap();
    let first = spare_path(&mgr);
    std::fs::write(f.repo.join("NEW"), "new\n").unwrap();
    commit_all(&f.repo, "second");
    mgr.prepare_spare("HEAD").unwrap();
    let second = spare_path(&mgr);
    assert_ne!(first, second);
    assert!(!first.exists());
    // Same commit again: nothing to do.
    assert_eq!(mgr.prepare_spare("HEAD").unwrap(), SpareStatus::Ready);
    assert_eq!(spare_path(&mgr), second);
}

#[test]
fn two_claims_never_share_a_tree() {
    let f = big_fixture();
    let mgr = manager(&f);
    mgr.prepare_spare("HEAD").unwrap();
    let (a, how_a) = mgr.create_with_spare(&spec("wa")).unwrap();
    let (b, how_b) = mgr.create_with_spare(&spec("wb")).unwrap();
    assert_eq!(how_a, SpareClaim::Claimed);
    assert_eq!(how_b, SpareClaim::Fresh(FreshReason::NoSpare));
    assert_ne!(a.root(), b.root());
    std::fs::write(a.root().join("only-a"), "a").unwrap();
    assert!(!b.root().join("only-a").exists());
    assert_eq!(status(b.root()), "");
}

#[test]
fn racing_claims_take_the_spare_once() {
    let f = big_fixture();
    let mgr = Arc::new(manager(&f));
    mgr.prepare_spare("HEAD").unwrap();
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let mgr = Arc::clone(&mgr);
            std::thread::spawn(move || {
                let name = format!("w{i}");
                mgr.create_with_spare(&spec(&name)).unwrap()
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    let claimed = results
        .iter()
        .filter(|(_, how)| *how == SpareClaim::Claimed)
        .count();
    assert_eq!(claimed, 1);
    let mut roots: Vec<_> = results
        .iter()
        .map(|(w, _)| w.root().to_path_buf())
        .collect();
    roots.sort();
    roots.dedup();
    assert_eq!(roots.len(), 4);
    for (w, _) in &results {
        assert_eq!(status(w.root()), "");
    }
}

#[test]
fn a_taken_name_keeps_the_spare_for_the_next_claim() {
    let f = big_fixture();
    let mgr = manager(&f);
    mgr.create(&spec("w1")).unwrap();
    mgr.prepare_spare("HEAD").unwrap();
    assert!(mgr.create_with_spare(&spec("w1")).is_err());
    assert!(mgr.spare_commit().is_some(), "the spare is still ready");
    let (_, how) = mgr.create_with_spare(&spec("w2")).unwrap();
    assert_eq!(how, SpareClaim::Claimed);
}

#[test]
fn discard_removes_the_spare() {
    let f = big_fixture();
    let mgr = manager(&f);
    mgr.prepare_spare("HEAD").unwrap();
    let spare = spare_path(&mgr);
    mgr.discard_spare().unwrap();
    assert!(!spare.exists());
    assert!(mgr.spare_commit().is_none());
}

#[test]
fn the_background_refill_makes_the_next_spare() {
    let f = big_fixture();
    let mgr = Arc::new(manager(&f));
    mgr.prepare_spare("HEAD").unwrap();
    let (_, how) = mgr.create_with_spare(&spec("w1")).unwrap();
    assert_eq!(how, SpareClaim::Claimed);
    mgr.spawn_spare_refill("HEAD".into());
    let deadline = Instant::now() + std::time::Duration::from_secs(60);
    while mgr.spare_commit().is_none() {
        assert!(Instant::now() < deadline, "the refill did not finish");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let (_, how) = mgr.create_with_spare(&spec("w2")).unwrap();
    assert_eq!(how, SpareClaim::Claimed);
}

/// Timing on a large repository, run by hand:
/// `KGRAF_SPARE_BENCH_REPO=<path> cargo test -p kgraf-sandbox --test spare -- --ignored --nocapture`.
/// Prints the median and p90 of a fresh create and of a claim, in ms.
#[test]
#[ignore = "timing run on a large repository named by KGRAF_SPARE_BENCH_REPO"]
fn timing_on_a_large_repository() {
    let repo = PathBuf::from(std::env::var("KGRAF_SPARE_BENCH_REPO").expect("set the repo"));
    let tmp = tempfile::tempdir().unwrap();
    let mgr = WorkspaceManager::open(&repo, &tmp.path().join("ws")).unwrap();
    let n = 10;
    let (mut fresh, mut claim) = (Vec::new(), Vec::new());
    for i in 0..n {
        let name = format!("f{i}");
        let t = Instant::now();
        let ws = mgr.create(&spec(&name)).unwrap();
        fresh.push(t.elapsed().as_secs_f64() * 1e3);
        mgr.remove(ws).unwrap();
    }
    for i in 0..n {
        assert!(matches!(
            mgr.prepare_spare("HEAD").unwrap(),
            SpareStatus::Ready
        ));
        let name = format!("c{i}");
        let t = Instant::now();
        let (ws, how) = mgr.create_with_spare(&spec(&name)).unwrap();
        claim.push(t.elapsed().as_secs_f64() * 1e3);
        assert_eq!(how, SpareClaim::Claimed);
        mgr.remove(ws).unwrap();
    }
    for (label, v) in [("fresh create", &mut fresh), ("spare claim", &mut claim)] {
        v.sort_by(|a, b| a.total_cmp(b));
        let p90 = v[((n - 1) as f64 * 0.9).round() as usize];
        println!(
            "{label}: n={n} median={:.0} p90={p90:.0} min={:.0} max={:.0} ms",
            (v[n / 2 - 1] + v[n / 2]) / 2.0,
            v[0],
            v[n - 1]
        );
    }
    mgr.discard_spare().unwrap();
}
