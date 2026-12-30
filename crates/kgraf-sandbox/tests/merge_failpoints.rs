//! A fault at each step of merging an attempt into the integration branch,
//! then a fresh merge-back over the same repository: the branch moves once,
//! never twice, and the fault reaches the caller as an error naming its
//! point. Every assertion reads git's refs.

mod common;

use std::path::Path;
use std::sync::Arc;

use common::{fixture, git};
use kgraf_core::failpoint::arm;
use kgraf_sandbox::{
    Attempt, AttemptState, CommitOutcome, Identity, MERGE_FAILPOINTS, MergeBack, MergeError,
    MergeOutcome, WorkspaceManager, WorkspaceSpec,
};

const BRANCH: &str = "integration";

struct Env {
    f: common::Fixture,
    mgr: Arc<WorkspaceManager>,
}

fn env() -> Env {
    let f = fixture();
    git(&f.repo, &["branch", BRANCH, "main"]);
    let mgr = Arc::new(WorkspaceManager::open(&f.repo, &f.base).unwrap());
    mgr.startup().unwrap();
    Env { f, mgr }
}

/// A fresh merge-back, as a new process opens it.
fn merger(e: &Env) -> MergeBack {
    let identity = Identity {
        name: "kGraf Merge".into(),
        email: "merge@kgraf.invalid".into(),
    };
    MergeBack::open(e.mgr.clone(), BRANCH, identity).unwrap()
}

/// An attempt named `name` that wrote `a.txt`, committed; its commit.
fn committed(e: &Env, mb: &MergeBack, name: &str) -> (Attempt, String) {
    let ws = e
        .mgr
        .create(&WorkspaceSpec {
            name,
            base: BRANCH,
            branch: None,
        })
        .unwrap();
    let mut a = mb.attempt(ws).unwrap();
    std::fs::write(a.workspace().root().join("a.txt"), "from the worker\n").unwrap();
    match mb.commit_declared(&mut a, "work", &["a.txt"]).unwrap() {
        CommitOutcome::Committed { commit } => (a, commit),
        other => panic!("{other:?}"),
    }
}

fn tip(repo: &Path) -> String {
    git(repo, &["rev-parse", BRANCH])
}

fn merges_since(repo: &Path, start: &str) -> Vec<String> {
    git(
        repo,
        &["rev-list", "--merges", &format!("{start}..{BRANCH}")],
    )
    .lines()
    .map(str::to_owned)
    .collect()
}

fn assert_fault(e: MergeError, name: &str) {
    assert!(matches!(e, MergeError::Fault(_)), "{e:?}");
    assert!(e.to_string().contains(name), "{e}");
}

/// The merge commit exists, the branch has not moved: the attempt is still
/// committed, and merging it again lands it once.
#[test]
fn a_fault_before_the_branch_moves_leaves_it_and_the_retry_merges_once() {
    let e = env();
    let mb = merger(&e);
    let (mut a, commit) = committed(&e, &mb, "fp-before");
    let start = tip(&e.f.repo);
    let point = arm("merge.ref_move.before", "fp-before");
    assert_fault(
        mb.merge(&mut a).expect_err("fault"),
        "merge.ref_move.before",
    );
    assert!(point.fired());
    assert_eq!(tip(&e.f.repo), start, "the branch did not move");
    assert!(matches!(a.state(), AttemptState::Committed { .. }));
    drop(mb);

    let mb = merger(&e);
    assert!(!mb.commit_is_on_branch(&commit).unwrap());
    let out = mb.merge(&mut a).unwrap();
    assert!(matches!(out, MergeOutcome::Merged { .. }), "{out:?}");
    let merges = merges_since(&e.f.repo, &start);
    assert_eq!(merges.len(), 1, "{merges:?}");
    assert_eq!(
        git(&e.f.repo, &["rev-parse", &format!("{BRANCH}^2")]),
        commit
    );
}

/// The branch moved and the attempt was not marked merged: the commit is on
/// the branch (the ground truth a resume checks), and merging the same
/// attempt again does not add a second merge commit.
#[test]
fn a_fault_after_the_branch_moves_is_on_the_branch_and_never_merged_twice() {
    let e = env();
    let mb = merger(&e);
    let (mut a, commit) = committed(&e, &mb, "fp-after");
    let start = tip(&e.f.repo);
    let point = arm("merge.ref_move.after", "fp-after");
    assert_fault(mb.merge(&mut a).expect_err("fault"), "merge.ref_move.after");
    assert!(point.fired());
    let landed = tip(&e.f.repo);
    assert_ne!(landed, start, "the branch moved");
    assert!(matches!(a.state(), AttemptState::Committed { .. }));
    drop(mb);

    let mb = merger(&e);
    assert!(mb.commit_is_on_branch(&commit).unwrap());
    let out = mb.merge(&mut a).unwrap();
    match out {
        MergeOutcome::Merged {
            merge_commit,
            integration_before,
        } => {
            assert_eq!(merge_commit, landed, "the merge already made");
            assert_eq!(integration_before, start);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(tip(&e.f.repo), landed, "no second merge commit");
    assert_eq!(merges_since(&e.f.repo, &start).len(), 1);
    assert!(matches!(a.state(), AttemptState::Merged { .. }));
}

/// Every catalogued point is passed once in the merge source and fired by a
/// test here.
#[test]
fn every_merge_failpoint_is_wired_once_and_fired_by_a_test() {
    let wiring = include_str!("../src/merge/mod.rs");
    let tests = include_str!("merge_failpoints.rs");
    for name in MERGE_FAILPOINTS {
        let call = format!("failpoint::check(\"{name}\"");
        assert_eq!(wiring.matches(&call).count(), 1, "{name} wired once");
        assert!(
            tests.contains(&format!("arm(\"{name}\"")),
            "{name} is fired by a test"
        );
    }
}
