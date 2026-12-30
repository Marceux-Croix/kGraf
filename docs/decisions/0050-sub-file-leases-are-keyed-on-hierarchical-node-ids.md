# Decision 0050: A lock on part of a file uses an id built from the code's structure, and a vanished id is refused

**Status:** Accepted
**Related:** [0048](0048-deadlock-is-prevented-by-the-registry-and-arbitrated-by-the-orchestrator.md),
[0049](0049-file-leases-over-serialize-and-sub-file-leases-need-stable-identity.md)

## In short

A **lease** is the exclusive right to write. A lease on part of a file names that code by an id built from its parent, name and signature (see [0049](0049-file-leases-over-serialize-and-sub-file-leases-need-stable-identity.md)), never by line numbers. If the id disappears, the lease is invalid and the **worker** (model agent) must take it again.

## Context

Run over 449 git commits of an external project (nearly 200,000 unchanged elements):

| Scheme | Unchanged elements kept | Silently moved to other code | Lost |
| --- | --- | --- | --- |
| Hierarchical id | 99.96% | 0 | 74 |
| Position number | 99.97% | 12 | 49 |
| Line range | 45.8% | 1,977 | 104,437 |

A moved id cannot be detected afterward; a lost one can.

## Decision

1. The lease key is the hierarchical id. Line ranges are only for measuring needless waits.
2. A lease whose id no longer exists after a write is invalid. The registry never moves it to a
   "nearest" element.
3. An unstable element is leased as the whole file.
4. A lease on an element conflicts with leases on its parents and children, and with a whole-file
   lease, not with its siblings.

## Why

A refused lease costs one extra acquisition. A silent move costs an undetected collision.

## Options rejected

- **Line range or position number.** They move to other code.
- **Match by name under any parent when an id vanishes.** Guessing; in one measured case it would have
  picked the wrong element.

## Consequences and limits

- About 1.71 percent of elements in the sample would fall back to whole-file leases.
- Runs directed by the orchestrator (the planning agent) do not yet take sub-file leases.
