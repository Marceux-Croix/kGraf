# Decision 0039: A call to a model provider does not compile unless it is recorded first

**Status:** Accepted. Its claim that this cannot be tested is corrected in
[0040](0040-type-level-invariants-get-compile-fail-tests.md).
**Related:** [0006](0006-provider-layer-shape.md), [0007](0007-persistence-and-event-spine.md),
[0008](0008-cost-position.md)

## In short

Every call to a model **provider** (the company or server that runs the model) must appear in the **ledger**, kGraf's record of calls and their token use. Code that calls a provider must first get a token from the ledger. So code that skips the record does not build, and your cost figures cannot quietly miss calls.

## Context

A rule that depends on a reviewer noticing is easy to break by accident with a
reasonable-looking shortcut, and an uncounted call still works, so nobody notices. An interrupted
stream may also never deliver usage, and counting it as zero cost would hide spend.

## Decision

- The method that calls a provider takes `&CallToken`, which has no public constructor. Only the ledger's
  `begin` creates it, after writing the call's row.
- Dropping a token without settling it marks the call **unreconciled** (cost not settled). It is listed to you, not
  removed.
- Cost is computed at read time from a price table. A model with no price is excluded from the
  total and labeled, never counted as zero. The raw usage response is kept verbatim.
- A model's own malformed tool call (a server error saying so, or a bare `EOF`) is retried at most
  twice in the same attempt (one try at a task). A local server can drop a tool call silently, seen as counted output that the reply does not contain. It is also resent at most twice (Chat Completions only). Each try is
  its own ledger call.
- Every call by the **orchestrator** (the planning agent) that expects JSON retries a malformed answer at most twice. An answer cut at
  the output limit is not retried.

## Why

The strongest rule is one that cannot be written the wrong way. Deriving cost lets it be recomputed
after a price or format change.

## Options rejected

- **A documented convention, or a wrapper client callers are told to use.** The inner client stays
  callable.
- **A runtime panic with no open row.** Catches it in production, after the spend.
- **A test that searches the source.** Tests text, not the mechanism.

## Consequences and limits

- Every **adapter** (the code for one provider's request format) must settle every way a call can end: an HTTP error as failed, a substituted model or
  unreadable response as unreconciled.
- The ledger is one locked connection. A panic while writing does not stop later calls from being
  counted.
- A provider that cannot report usage is refused rather than estimated.
