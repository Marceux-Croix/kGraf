# Decision 0082: At most two closely related tasks run at once

**Status:** Accepted
**Related:** [decision 0017](0017-concurrency-limits-and-settings.md), [decision 0075](0075-routing-by-coupling-and-measured-capability.md)

## In short

Some tasks are closely related: they write the same files, depend on each other, or their files tend to change together. kGraf runs at most two of one such group at once, because related tasks running together clash most. Unrelated tasks are not slowed.

Words used on this page:

- A **contract** is one task of the plan, with the files it may write and its check.
- A **held** task is paused until you act.

## Context

Success falls as concurrency rises, and the risk concentrates in coupled work. Lowering the overall limit would slow the independent majority.

## Decision

- The default is 2 per group, using the same grouping as routing.
- A held-back contract is deferred, not refused, and retried when a group member finishes, however it finishes. The reason is recorded.
- It only tightens the work-item and agent limits.
- A configured 0 is treated as 1, since 0 would stall silently. 1 serializes a group.
- A deferral is recorded once per contract, reason and cause, so the record shows which limit holds it.

## Options rejected

A lower global limit; refusing 0 at startup.

## Consequences and limits

A plan of independent contracts is unaffected.
