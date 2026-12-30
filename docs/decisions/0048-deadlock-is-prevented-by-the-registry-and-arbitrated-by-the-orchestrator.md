# Decision 0048: Workers lock files all at once, so they cannot deadlock, and the orchestrator decides who waits

**Status:** Accepted. Lease size is extended by
[0049](0049-file-leases-over-serialize-and-sub-file-leases-need-stable-identity.md).
**Related:** [0022](0022-stop-predicting-lock-at-runtime.md),
[0039](0039-accounting-is-enforced-by-an-unforgeable-call-token.md)

## In short

A **lease** is the exclusive right to write a file. A **worker** (model agent) takes all the leases it needs at once, or none. So two workers can never each hold one file the other wants. When a lease is refused, the **orchestrator** (the agent that plans and directs) decides what happens.

## Context

A deadlock needs someone to hold one lock while waiting for another. Breaking it by taking a lease
from a worker mid-write would break both sides' plans.

## Decision

- One table of leases keyed by path. The files a worker wants are sorted and taken in one database transaction.
- A refusal lists every conflicting path, its holder and its expiry. The lease table (registry) decides nothing.
- The orchestrator defers, narrows or cancels and starts it again. A worker never retries on its own.
- The lease type has no public constructor, so a write that requires one cannot be written without it.

## Why

- Prevention by structure needs no policy. A worker cannot see the whole plan, so its retries would
  only loop.
- Returning all blockers at once avoids finding them one at a time.

## Options rejected

- **Timeouts and rollback as the main tool.** Preempts committed workers. Kept only for crashes.
- **One path at a time with retry.** Brings deadlock back.
- **A lock order workers are told to follow.** Unenforced.

## Consequences and limits

- An expired lease means stale, not a dead worker. A worker whose lease lapsed cannot overwrite the new
  holder.
- Every grant is recorded, so the cost of waiting can be measured.
