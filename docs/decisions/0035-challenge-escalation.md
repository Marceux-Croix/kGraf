# Decision 0035: The orchestrator may overturn itself, and a challenge raised twice goes to you

**Status:** Accepted
**Related:** [0004](0004-single-orchestrator.md),
[0027](0027-contracts-are-amended-or-superseded.md),
[0029](0029-agents-may-challenge-a-contract.md),
[0033](0033-dependency-is-observed-not-predicted.md),
[0036](0036-what-counts-as-a-clear-error.md)

## In short

A **worker** (model agent) may challenge an agreement about what one task hands to another (an **interface**; see [0029](0029-agents-may-challenge-a-contract.md)). The **orchestrator**, the agent that wrote it, can reverse itself, keep it, or pass the dispute to you. So a mistake the orchestrator will not admit can still reach a person.

## Context

The orchestrator judges challenges to its own work, which invites it to defend itself. Some errors
can be checked against the record instead.

## Decision

- **Reverse.** Where the error is clear on review ([0036](0036-what-counts-as-a-clear-error.md)), the
  orchestrator changes or replaces its own interface, and records that it was a reversal.
- **Uphold.** Otherwise it keeps the interface and records why.
- **Escalate.** A challenger that raises the same objection again after reading the reasons sends it
  to you: the interface, the challenge, the reasons and the rebuttal.

## Why

- Raising it again after an explanation means a real dispute, and stops endless repetition.
- You were already above the orchestrator; this only names the point where it cannot check itself.
- How often things escalate is a measure of how well the orchestrator writes interfaces.

## Options rejected

- **Orchestrator always decides.** A systematically wrong one would be unreachable.
- **Escalate everything.** Costs your attention.
- **A quorum of agents can overrule it.** Agents on similar models are not independent.

## Consequences and limits

Review by a new conversation with no earlier history, or by a different model, would be more independent. It is not done. Whether you
should see challenges settled without escalation is open.
