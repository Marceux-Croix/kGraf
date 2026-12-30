# Decision 0074: Trial merges report conflicts early and never delay a merge

**Status:** Accepted
**Related:** [decision 0009](0009-disjoint-state-write-discipline.md), [decision 0014](0014-work-node-hierarchy-and-execution-control.md), [decision 0018](0018-continuous-merge-and-gate-nodes.md), [decision 0073](0073-merge-conflicts-get-a-resolver-worker.md)

## In short

While tasks are still running, kGraf tries merging their unfinished work on a throwaway copy to find clashes early. The result is only recorded. It never blocks, delays or cancels your work.

Words used on this page:

- An **attempt** is one try at a task.

## Context

Git finds textual conflicts. A harder case is two changes that merge cleanly but break tests or the build together.

## Decision

- Periodically, pairs of running attempts are trial-merged on a private copy, never on the real branch. A pair that fails to merge has a textual conflict. A pair has a semantic conflict when each passes the project's checks alone, but the merged result fails them.
- Findings go into the run's history. Real merges proceed as usual.
- Among ready tasks, the scheduler prefers the one least related to what is already running. It never holds a task back for this.

## Why

A trial is made from work still being written, so it may be stale. Acting on it would act on a guess.

## Options rejected

- **Holding a merge until a finding is resolved:** freezes merging on stale data; [decision 0073](0073-merge-conflicts-get-a-resolver-worker.md) handles real conflicts.
- **A merge queue that re-checks every merge:** serializes all merging behind one check run.

## Consequences and limits

Each round costs one build-and-test run per changed, mergeable pair, and is skipped with a note when there is no capacity. A trial merge that would touch a path able to change git's own behavior is refused.
