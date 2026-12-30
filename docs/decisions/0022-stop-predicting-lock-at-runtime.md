# Decision 0022: Do not predict collisions; lock files, and test merged work

**Status:** Accepted. Its rule for judging lease waits is replaced by
[0049](0049-file-leases-over-serialize-and-sub-file-leases-need-stable-identity.md), and one figure is
corrected in [0023](0023-the-coordination-curse.md).
**Related:** [0009](0009-disjoint-state-write-discipline.md),
[0012](0012-heterogeneous-specialization-primary.md),
[0018](0018-continuous-merge-and-gate-nodes.md),
[0048](0048-deadlock-is-prevented-by-the-registry-and-arbitrated-by-the-orchestrator.md),
[0074](0074-speculative-merge-reports-and-never-delays.md)

## In short

kGraf does not guess which files a task will change. Instead, a worker (a model agent) takes a **lease**, an exclusive right to write a file or part of one. Others that need it wait. Merged work is then built and tested to catch problems that leases cannot see.

## Context

Predicting which files a change will touch does not work well enough to decide which tasks may start:

- A predictor based on the call graph (which function calls which) of files that change together barely beat a random file set (lift 0.73 to
  1.16, best F1 0.127). An independent study (Hassan and Holt, 2004) found call and use edges miss 58
  percent of needed co-changes.
- Co-change history scores F1 0.112 alone. The best filtered mix of methods reaches about 0.50, too low to control work that runs with no one watching. It is also sparse: for one project's 1.78 million class pairs it had information on
  about 180.
- Leasing only busy files is worse than leasing every file: it prevented less for each pair made to run one at a time,
  and one repository's busy set went stale within five days.

Leasing every file measured 0.000 textual collisions while 68 to 76 percent of task pairs still ran
together.

## Decision

1. **Write leases at runtime.** Exact, not a guess. The **orchestrator** is the planning agent, and a **contract** is one task of its plan. Each contract takes leases for its declared writes before it starts, all at once. A contract that cannot waits.
2. **Task similarity as a scheduling hint.** Tasks whose descriptions share vocabulary should run
   together less. Sibling subtasks are the worst pairs to run at once, not the best.
3. **Speculative (trial) merging.** Trial merges of work in flight are built and tested in the background
   ([0074](0074-speculative-merge-reports-and-never-delays.md): they report and never delay).
4. **Gates** ([0018](0018-continuous-merge-and-gate-nodes.md)) (your project's tests on merged work) stop the run when they fail.

## Why

- Leases block only where contention is real.
- Commit pairs that shared a significant subject word collided about 2.25 times as often, in both a
  Python and a Rust codebase. A path-based hint was the weakest signal measured. Similarity is a
  preference, not a safety mechanism: it was too often wrong for that.
- Trial merging observes real breakage. It can also see conflicts that merged history hides: one study
  found 19 percent of potential merges would have conflicted textually without it showing in history.

## Options rejected

- **A co-change predictor.** Weaker than the call graph already rejected.
- **Locking busy files only.** Worse than leasing every file.
- **One global lock.** Everything would run one at a time.
- **Trial merging without leases.** Workers would still corrupt each other and only hear about it after.
- **A conflict-minimizing scheduler.** It needs the file sets in advance, which is the hard part.

## Consequences and limits

- A quarter to a third of candidate pairs may wait on a lease. Waits are shown separately from other
  holds. The run report lists paths held one after another, and how many of those handoffs did not
  overlap in line range.
- Gates are the only guard against two changes to different files that merge cleanly and then fail
  each other's tests.
- Every collision figure above is textual overlap from merged history. Dependence between files in what the code means is not measured.
- The similarity hint only reorders contracts that could already start. It never holds one back.
