# Decision 0079: A producer's delivery can get one review from a model of another vendor; off by default

**Status:** Accepted
**Related:** [decision 0029](0029-agents-may-challenge-a-contract.md), [decision 0035](0035-challenge-escalation.md)

## In short

This is an optional second opinion, off by default. After a task's work passes its checks, a model from a different vendor, one that will use that work, can review it once. The review is advice only and never fails the work by itself.

Words used on this page:

- A **contract** is one task of the plan, with the files it may write and its check.
- A **route** is one way to reach a model: a vendor, a request format and an address.
- The **ledger** is kGraf's local record of every model call and its cost.
- A **brief** is the written instructions a worker is given.

## Context

Formal interface checks cover only pairs with a written interface. Most dependencies have none.

## Decision

- **When:** the setting is on, the producer's work has passed, and at least one dependent contract runs on a different vendor. One call goes to a model on that dependent's route.
- **Input:** the dependent's brief, the declared symbols and only the producer's changed files inside its declared write scope.
- **A finding** names a symbol and the mismatch. It is recorded like a worker's own report that a contract is inadequate. An unparseable answer is shown, never taken as approval.
- **Off by default** (`--interface-review` turns it on). Its benefit is not measured.
- At most one extra call per verification, recorded in the ledger.

## Options rejected

Using the challenge mechanism only (needs a formal interface, the minority case); a fixed reviewer model (loses independence); failing the contract automatically.

## Consequences and limits

When all dependents share the producer's vendor, nothing happens.
