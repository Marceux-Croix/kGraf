//! A fault at each persistence step of a land, over a real repository, then
//! a restart: a fresh lander and the run record as it was last saved. The
//! land then completes exactly once: one merge commit on the target, the
//! journal closed, the land recorded once, and the run branch folded. At the
//! fault the saved record and the repository agree (no ref moved without a
//! journal), and the fault reaches the caller as an error naming its point.

use super::*;
use kgraf_core::failpoint::arm;

/// What the saved record and the repository hold right after the fault.
#[derive(Debug, PartialEq, Eq)]
struct AtFault {
    journal: bool,
    journal_says_moved: bool,
    target_moved: bool,
    run_branch_folded: bool,
}

/// Lands a commit on a run branch of its own with `point` armed, restarts,
/// lands again, and checks the end state. Returns the state at the fault.
fn fault_then_resume(point: &'static str) -> AtFault {
    let fx = fixture();
    // A run branch per point: points are scoped by run branch, so tests in
    // parallel never fire each other's.
    let run = format!("kgraf/fp-{}", point.replace('.', "-"));
    git(&fx.repo, &["branch", &run]);
    let candidate = fx.commit(&run, &[("a.txt", "a\n")], "work");
    let before = fx.tip("main");
    let lander = GitLander::open(&fx.repo, &run, &fx.worktrees).expect("open the land");
    let mut ctx = fx.passed_on(&candidate);
    let initial = ctx.book.clone();

    let armed = arm(point, &run);
    let err = block_on(land(&lander, &mut ctx, &attended())).expect_err("the fault stops it");
    assert!(armed.fired(), "{point} was reached");
    assert!(err.to_string().contains(point), "loud: {err}");
    drop(armed);

    // The record as a new process reads it: the last save, not memory.
    let saved = ctx.saves.last().cloned().unwrap_or(initial);
    let at_fault = AtFault {
        journal: saved.landing.is_some(),
        journal_says_moved: saved.landing.as_ref().is_some_and(|j| j.target_moved),
        target_moved: fx.tip("main") != before,
        run_branch_folded: fx.tip(&run) != candidate,
    };
    assert!(
        at_fault.journal || !at_fault.target_moved,
        "no ref moves without a saved journal: {at_fault:?}"
    );
    assert!(saved.landed.is_empty(), "not recorded as landed yet");

    let lander = GitLander::open(&fx.repo, &run, &fx.worktrees).expect("reopen");
    let mut resumed = MemLand {
        book: saved,
        ..fx.ctx()
    };
    let (entry, _) = landed(block_on(land(&lander, &mut resumed, &attended())).expect("resumed"));
    assert_eq!(fx.tip("main"), entry.merge_commit);
    let merges = git(
        &fx.repo,
        &["rev-list", "--merges", &format!("{before}..main")],
    );
    assert_eq!(merges.lines().count(), 1, "landed once: {merges}");
    assert_eq!(
        git(
            &fx.repo,
            &["rev-parse", &format!("{}^2", entry.merge_commit)]
        ),
        candidate
    );
    assert!(resumed.book.landing.is_none(), "the journal is closed");
    assert_eq!(resumed.book.landed.len(), 1);
    assert_eq!(fx.tip(&run), entry.merge_commit, "the run branch is folded");
    at_fault
}

#[test]
fn a_fault_before_the_journal_is_saved_moves_nothing() {
    assert_eq!(
        fault_then_resume("land.journal.before_write"),
        AtFault {
            journal: false,
            journal_says_moved: false,
            target_moved: false,
            run_branch_folded: false,
        }
    );
}

#[test]
fn a_fault_after_the_journal_is_saved_resumes_from_it() {
    assert_eq!(
        fault_then_resume("land.journal.after_write"),
        AtFault {
            journal: true,
            journal_says_moved: false,
            target_moved: false,
            run_branch_folded: false,
        }
    );
}

#[test]
fn a_fault_before_the_target_moves_resumes_from_the_journal() {
    assert_eq!(
        fault_then_resume("land.move.before"),
        AtFault {
            journal: true,
            journal_says_moved: false,
            target_moved: false,
            run_branch_folded: false,
        }
    );
}

/// The target moved and nothing recorded it: the resume finds the merge
/// commit on the target and does not merge again.
#[test]
fn a_fault_after_the_target_moves_does_not_land_twice() {
    assert_eq!(
        fault_then_resume("land.move.after"),
        AtFault {
            journal: true,
            journal_says_moved: false,
            target_moved: true,
            run_branch_folded: false,
        }
    );
}

#[test]
fn a_fault_before_the_move_is_recorded_does_not_land_twice() {
    assert_eq!(
        fault_then_resume("land.target_moved.before_write"),
        AtFault {
            journal: true,
            journal_says_moved: false,
            target_moved: true,
            run_branch_folded: false,
        }
    );
}

#[test]
fn a_fault_before_the_fold_folds_on_resume() {
    assert_eq!(
        fault_then_resume("land.fold.before"),
        AtFault {
            journal: true,
            journal_says_moved: true,
            target_moved: true,
            run_branch_folded: false,
        }
    );
}

/// Folded, not closed: the resume folds nothing new and records the land
/// once.
#[test]
fn a_fault_before_the_journal_closes_records_the_land_once() {
    assert_eq!(
        fault_then_resume("land.close.before_write"),
        AtFault {
            journal: true,
            journal_says_moved: true,
            target_moved: true,
            run_branch_folded: true,
        }
    );
}
