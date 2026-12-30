# Decision 0049: Locking whole files makes about half of waits unnecessary; locking parts needs ids that stay put

**Status:** Accepted
**Related:** [0022](0022-stop-predicting-lock-at-runtime.md),
[0048](0048-deadlock-is-prevented-by-the-registry-and-arbitrated-by-the-orchestrator.md),
[0050](0050-sub-file-leases-are-keyed-on-hierarchical-node-ids.md)

## In short

A **lease** is the exclusive right to write a file. Two workers wanting the same file often change different parts of it. Leasing a single function would cut waiting, but only if the function has an id that stays put when the code around it changes.

## Context

Pairs of git commits close together in history were compared:

| Population | Pairs sharing a file that do not overlap | File-level wait rate | Region-level |
| --- | --- | --- | --- |
| Close in time (what live leases see) | 47.9% | 0.229 | 0.119 |
| Every pair | 79.1% | 0.112 | 0.023 |

Both are upper bounds. Comparing how often pairs wait with how often they really collide, the earlier test, cannot fail
for file leases because the two are equal by definition.

## Decision

1. Judge how finely to lease by the **needless-wait fraction**: of the pairs made to wait, the share whose
   declared ranges did not overlap.
2. Finer leases are worth building. The gain is about 1.9 times fewer waits at most.
3. A code element's id comes from its parent's id, its name and a short fingerprint of its signature. An edit
   inside a function body keeps its id. Siblings that cannot be told apart fall back to a position
   number and are marked unstable.
4. An unstable element cannot be leased alone; the whole file is leased.

## Why

A position-based id can silently move to different code when another same-named item is inserted
above it. A lease on it would then protect the wrong code.

## Options rejected

- **Line ranges or a hash of the whole element as the id.** They change on the edits they must survive.
- **Tracking ids across renames.** Needs history of snapshots; left for later.

## Consequences and limits

- A rename or signature change still breaks an id.
- Sub-file leases exist in the lease table (registry), but runs directed by the orchestrator (the planning agent) lease whole files.
