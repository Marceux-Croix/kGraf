//! A stop after merge-back moved the integration branch and before the run
//! recorded the merge, then a resume, with real git.
//!
//! The fault (`merge.ref_move.after`) leaves the branch holding the merge
//! commit while the attempt is still `Committed`, its worktree and attempt
//! ref in place, and the run record without `Integration::Merged`. A second
//! process then prepares the contract's worker again, as a resumed run does.
//! Reopen finds the worktree's commit on the branch, retires the worktree and
//! its ref, and answers `AlreadyMerged` with that commit; the orchestrator
//! counts that as verified with no new round
//! (`an_attempt_merged_before_the_kill_counts_as_verified`). So nothing is
//! verified or committed again, and no second merge commit is made.

use super::*;
use kgraf_core::failpoint::arm;
use kgraf_orchestrator::PrepareFailure;

fn merges_since(r: &Repo, start: &str) -> usize {
    git_out(
        &r.root,
        &["rev-list", "--merges", &format!("{start}..kgraf/r-1")],
    )
    .lines()
    .count()
}

/// `worker` names the attempt and scopes the fault point, so it is unique per
/// test: two parallel tests with one name would take each other's fault.
async fn stop_after_the_ref_move_then_resume(retention: WorktreeRetention, worker: &str) {
    let attempt_ref = format!("refs/kgraf/attempts/{worker}+1");
    let r = repo();
    let workspaces = Arc::new(
        GitWorkspaces::new(r.workspaces.manager.clone(), r.merge_back.clone())
            .with_retention(retention),
    );
    let mut c = named("a.txt", worker);
    let ws = workspaces.prepare(&c, &worker.into()).await.expect("ws");
    std::fs::write(ws.join("a.txt"), "done\n").expect("write");
    c.worktrees
        .insert(worker.into(), workspaces.handle(&ws).await.expect("handle"));
    c.verifications = 1;
    let v = CommandVerifier {
        workspaces: workspaces.clone(),
        ..verifier(&r, "true")
    };
    assert!(v.verify(&c, &ws, &result()).await.expect("ran").passed());
    let committed = git_out(&r.root, &["rev-parse", &attempt_ref]);
    let start = r.merge_back.integration_tip().expect("tip");

    let point = arm("merge.ref_move.after", worker);
    let err = workspaces
        .integrate(&c, &ws)
        .await
        .expect_err("stopped after the ref move");
    assert!(point.fired());
    assert!(err.contains("merge.ref_move.after"), "loud: {err}");
    drop(point);
    let landed = r.merge_back.integration_tip().expect("tip");
    assert_ne!(landed, start, "the branch moved");
    assert_eq!(merges_since(&r, &start), 1);
    assert!(ws.exists(), "the worktree was not retired");
    drop(v);
    drop(workspaces);

    // A second process resumes the run from its record.
    let again = restarted(&r);
    let resumed = again.prepare(&c, &worker.into()).await;
    match resumed {
        Err(PrepareFailure::AlreadyMerged { commit }) => assert_eq!(commit, committed),
        other => panic!("expected AlreadyMerged, got {other:?}"),
    }
    assert!(again.commit_landed(&committed).await.expect("checked"));
    assert_eq!(
        again.merge_back.integration_tip().expect("tip"),
        landed,
        "no second merge commit"
    );
    assert_eq!(merges_since(&r, &start), 1);
    assert!(!ws.exists(), "retired on resume");
    assert_eq!(
        git_out(&r.root, &["rev-parse", "--verify", "--quiet", &attempt_ref]),
        "",
        "its attempt ref is gone"
    );
}

#[tokio::test]
async fn a_stop_after_the_ref_move_resumes_without_a_second_merge() {
    stop_after_the_ref_move_then_resume(WorktreeRetention::Delete, "w-fp-delete").await;
}

/// Under `Keep` the merge would have kept the worktree; the resume still
/// retires it rather than verify it again.
#[tokio::test]
async fn under_keep_a_stop_after_the_ref_move_resumes_without_a_second_merge() {
    stop_after_the_ref_move_then_resume(WorktreeRetention::Keep, "w-fp-keep").await;
}
