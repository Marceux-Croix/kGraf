# Decision 0036: An error is clear when it can be checked against a record

**Status:** Accepted
**Related:** [0033](0033-dependency-is-observed-not-predicted.md),
[0035](0035-challenge-escalation.md)

## In short

A **worker** (model agent) can challenge a decision of the **orchestrator** (the agent that plans). The orchestrator reverses itself if the challenge can be checked against something written down. If nothing written settles it, it is a matter of judgment.

## Context

A vague idea of a "clear" error moves with whoever judges it, which would make escalation rates
meaningless.

## Decision

| Error | Checked against |
| --- | --- |
| It did not consult something relevant | the files it actually read |
| Contradicts a decision record or standing rule | those documents |
| Contradicts project conventions, plan or the command that accepts work | the project's documents and plan |
| Contradicts its own earlier statement | the saved conversation |
| Acted on a stale version | change history |
| Interface (agreement between tasks) inconsistent with itself | function signature against test |
| Arithmetic or factual error | recomputation |

The list is not complete; the test is. A challenge that cites nothing is not thereby wrong. It is
judgment, and a second raise escalates it.

## Why

Being shown a discrepancy is easier to accept than being told you reasoned badly.

## Consequences and limits

Review starts with a lookup. Whether an upheld challenge must name what was checked is open.
