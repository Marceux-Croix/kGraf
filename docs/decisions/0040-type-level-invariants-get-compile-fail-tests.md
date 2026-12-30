# Decision 0040: A rule the compiler enforces gets a test that the forbidden code fails to build

**Status:** Accepted
**Related:** [0006](0006-provider-layer-shape.md),
[0039](0039-accounting-is-enforced-by-an-unforgeable-call-token.md)

## In short

When the compiler is what enforces a rule, kGraf tests that the compiler still rejects the forbidden code. A **compile-fail test** is a small program that should not build, with the expected error saved next to it. This stops a small code change from quietly removing a guarantee, such as that every paid call is recorded.

## Context

[0039](0039-accounting-is-enforced-by-an-unforgeable-call-token.md) said the accounting rule cannot
be tested because the bad program cannot be written. But whether something compiles is itself
observable. And the whole guarantee rests on one signature and four private fields: a public
constructor, a `Default` derive or a public field, each a natural small change, would undo it with
every test still passing.

## Decision

Each such rule has a fixture that tries the forbidden thing and passes only when the compiler rejects
it, for the saved reason. For the ledger token (which every provider call needs) the fixtures cover a struct literal, a constructor call
and a default value.

## Why

A guarantee that can be removed by one convenience line needs something watching it.

## Options rejected

- **Leave the gap.**
- **Search the source for a public constructor.** Tests text and misses other spellings.
- **Add a runtime check too.** Catches it after money is spent.

## Consequences and limits

A new compiler may reword errors and break these tests. A false alarm costs a minute; a silent loss
of accounting would cost a wrong bill.
