# Decision 0059: The spend records are chained so that tampering shows

**Status:** Accepted
**Related:** [decision 0039](0039-accounting-is-enforced-by-an-unforgeable-call-token.md), [decision 0040](0040-type-level-invariants-get-compile-fail-tests.md), [decision 0051](0051-single-user-and-hosted-mcp-servers-are-allowed.md)

## In short

kGraf keeps a local record of every model call, called the ledger. Each change to it is also added to a hash chain: each entry carries a fingerprint of the one before. The latest fingerprint is copied to a separate file. Together they reveal edited, deleted or cut-off records. This is not a blockchain, and it cannot catch someone who rewrites both files.

## Context

Spend records should show tampering, in a single-user app with no second party to agree with.

## Decision

- **Events are chained, not rows.** Every change (begin, settle, reconcile, redact) is an event that is never edited. Each event stores a fingerprint of its exact bytes and a hash that includes the previous hash. Verification checks that each accounting row equals the fold of its events.
- **Redaction** removes only a row's raw payload. A stored hash keeps the row checkable, and each redacted row needs a matching redact event.
- **External tip.** A background writer puts the latest sequence number and chain hash in a separate anchor file, by write-then-rename with a forced disk flush. Verification accepts a slightly lagging anchor and reports a shorter chain (tail truncation) or a different one at that position (a rewrite).
- **Failed calls stay visible.** A call that fails partway is recorded with its request ID and the least it can have used. It is left out of totals until it is reconciled (its real cost is confirmed).
- **One writer.** A single writer thread batches operations into one committed transaction and acknowledges each caller after the commit. Measured: about 9,300 settled calls per second at 16 concurrent tasks on disk, against about 1,600 without batching. The database uses write-ahead logging with synchronous commits.

## Why

- A blockchain adds latency and network traffic for no benefit with one user.
- A synchronous anchor write per settlement cost about 5 ms on disk, too slow for the agent loop. The background writer costs about 600 microseconds (about 80 in memory).
- Chaining only at settlement would break on reconciliation and could hide an edit behind the redacted flag.

## Consequences and limits

- It detects edited, deleted or forged rows, gaps in the numbering and rows added outside the chain. It detects a redaction with no event. It detects a cut-off or rebuilt chain up to the last anchor write.
- It does not detect a coordinated rewrite of both database and anchor, and events after the last anchor write are not covered by it.
- An acknowledged row survives a process or operating-system crash. On macOS it is not guaranteed to survive power loss, because the default flush does not force the drive cache. After a power loss the anchor can be ahead of the chain and report a truncation that did not happen. A full flush on every commit stalled the agent loop.
