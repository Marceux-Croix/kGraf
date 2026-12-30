# Decision 0029: Workers may challenge an agreement between tasks; the orchestrator decides

**Status:** Accepted
**Related:** [0024](0024-the-orchestrator-is-the-hypothesis.md),
[0027](0027-contracts-are-amended-or-superseded.md),
[0030](0030-mechanical-classification-and-early-detection.md),
[0093](0093-a-worker-reports-a-shortfall-and-the-orchestrator-grants-within-the-operator-ceiling.md)

## In short

A **worker** (a model agent) may question, alone or with others, an **interface** (what one task must hand to another). It sends it back to the **orchestrator** (the agent that wrote it). The challenge is advice. The orchestrator keeps the interface, changes it or replaces it. This catches cases where code passes every test but still makes no sense.

## Context

If the orchestrator writes a wrong interface, both workers can follow it exactly. Code compiles,
tests pass, nobody fails alone. Only an agent noticing that a correct result makes no sense catches
that.

## Decision

- Any agent may challenge an interface.
- A challenge is advisory and the orchestrator decides. A rejected challenge is recorded with the
  reason, so it is not raised again without end.
- The same worker-to-orchestrator channel also carries `report_shortfall`
  ([0093](0093-a-worker-reports-a-shortfall-and-the-orchestrator-grants-within-the-operator-ceiling.md)).

## Why

- A binding challenge would let one agent stall the work.
- Agreement between agents on different vendors' models carries more weight than agreement between two
  copies of one model, which share their mistakes.

## Options rejected

- **Rely on gates (test runs on merged work).** Kept as a backstop, too late as the main path.
- **Binding challenges.**
- **Individual challenges only.** The failure aimed at is one where no single agent fails.
- **Require several agents to agree before a challenge is heard.** One good objection may be right.

## Consequences and limits

- The orchestrator that wrote the interface also judges the challenge. A systematically wrong
  orchestrator is only caught by a gate.
- Whether different vendors' models disagree usefully is untested.
