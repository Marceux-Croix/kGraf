# Decision 0072: Rate limits are shared across processes through a file on disk, with no silent fallback

**Status:** Accepted
**Related:** [decision 0056](0056-long-running-tasks-resume-from-a-run-state-record.md)

## In short

A model provider limits how fast you can call it with one key. All kGraf programs running on your machine share one count, kept in a file, so together they stay under the limit. If the file cannot be opened, the run does not start.

Words used on this page:

- A **route** is one way to reach a model: a vendor, a request format and an address.
- The **ledger** is kGraf's local record of every model call and its cost.

## Context

A limiter held in memory covers one process. The desktop app, a command-line run and a scheduled run can all use the same key at once.

## Decision

- One SQLite file in your per-user data directory holds a counter per route and credential. The algorithm is GCRA (the generic cell rate algorithm), and each check runs in one `BEGIN IMMEDIATE` transaction.
- If the file cannot be opened, the run refuses to start. There is no fallback to a per-process limiter.
- Only a short one-way hash of a credential is stored.
- The most recently configured limit wins, not the stricter one, so a lowered limit can be raised again.
- Inside a process, each route keeps one persistent connection.

## Why

A crash may lose the last write, which makes the next few checks slightly more permissive. Speed is favored over durability here.

## Options rejected

- **A Redis-style server:** needs a separate running process.
- **A hand-written lock and memory map:** SQLite already gives this, and the ledger already uses the same pattern.
- **A library:** none found that offers a file- or SQLite-backed GCRA.
- **A new connection per check:** by itself it cost more than the whole time budget for one check.
- **Falling back silently:** reintroduces the problem.

## Consequences and limits

A network-mounted data directory is not supported and fails at startup.
