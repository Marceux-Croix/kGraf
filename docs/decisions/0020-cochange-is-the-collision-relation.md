# Decision 0020: kGraf records which files change together, keeps every pair, and does not use a call graph to predict collisions

**Status:** Accepted

**Related:** [0007](0007-persistence-and-event-spine.md), [0009](0009-disjoint-state-write-discipline.md), [0012](0012-heterogeneous-specialization-primary.md), [0016](0016-scheduler-scope-is-the-whole-work-graph.md), [0022](0022-stop-predicting-lock-at-runtime.md), [0023](0023-the-coordination-curse.md), [0075](0075-routing-by-coupling-and-measured-capability.md)

## In short

**Co-change** means files that changed together in the past. kGraf computes it from your Git history and from what its own workers (model agents) write, and keeps every pair with a count. It does not use the call graph (which function calls which) to guess which tasks will interfere.

## Context

A call graph's answer about whether two changes collide (touch the same things) was close to unrelated to the truth: 36 to 82 percent of the files in a missed collision could not be reached from the starting file within four steps. A call graph says what the code is; collision risk depends on what changes together.

Another tool's filtered co-change data discards most of the signal. On a repository of 2,402 files and 2,076 commits:

| Filter | Pairs | Files covered |
|---|---|---|
| Every pair seen | 19,341 | 99% |
| seen 2 or more times | 3,350 | 45% |
| seen 3 or more times | 1,422 | 26% |
| 3 or more, and changed together in at least 0.3 of cases | 202 | 14% |

Those filters suit hints ("you may have forgotten this file"), where a false hint annoys. Collision risk wants the opposite. The full set is still 3.5 times smaller than the call graph.

Git history cannot show a collision, because a person resolved it before committing. Watching kGraf's own workers can.

## Decision

- The code graph supplies context and the picture. It is not the collision predictor.
- kGraf computes co-change itself. **Every pair is kept with its count; nothing is filtered when stored.** Each reader picks its own threshold.
- Sources are Git commits by anyone and the paths each worker attempt changed, merged or not. A merge conflict between two tasks of a run is recorded as a collision. `kgraf cochange` shows the relation.
- Co-change is not accurate enough to gate parallel work ([0022](0022-stop-predicting-lock-at-runtime.md)). It is used when choosing model routes ([0075](0075-routing-by-coupling-and-measured-capability.md)) and for grouping tasks, with a threshold of 3. A route is a model at a particular provider.

## Why

A value discarded when stored cannot be recovered by a reader that wants another threshold.

## Options rejected

- Using another tool's filtered results, or loosening its filters.
- kGraf filtering at storage time.

## Consequences and limits

- Computing it over 2,076 commits took about two seconds.
- Not done: weighting recent changes more, ignoring very large commits (they create false pairs), and tracking below file level.
- Changes made outside kGraf are in Git but carry no record of which task made them or which tasks collided.
