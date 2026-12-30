# Decision 0027: A bad agreement between tasks is marked, then changed or replaced, never silently edited

**Status:** Accepted
**Related:** [0018](0018-continuous-merge-and-gate-nodes.md),
[0026](0026-agent-communication-is-durable-prose.md),
[0030](0030-mechanical-classification-and-early-detection.md),
[0093](0093-a-worker-reports-a-shortfall-and-the-orchestrator-grants-within-the-operator-ceiling.md)

## In short

If an agreed **interface** (what one task hands to another) turns out wrong while workers build against it, kGraf records that. A compatible fix **amends** it. A breaking fix **replaces** it, and the old record stays. Every worker holding it is told, so no one keeps building on the wrong version without knowing.

## Context

A silent correction erases the fact that work was done against a different understanding, and the **worker** (model agent) whose result is now wrong never learns why.

## Decision

- A worker that finds an interface inadequate reports it. This report is delivered at once to every
  agent holding the interface and to the **orchestrator** (the planning agent).
- **Amend** (the recorded status) when the change only adds and earlier work still holds. **Supersede** (replace) when it breaks.
  Which one applies is decided by running the old tests
  ([0030](0030-mechanical-classification-and-early-detection.md)), not by the cost.
- A replaced interface blocks every step built on it until the orchestrator resolves each.
- A worker whose instructions are missing something or wrong reports that with `report_shortfall`.
  The orchestrator adds the fix to the instructions once and quotes the report to the next attempt; a second report is held
  for you ([0093](0093-a-worker-reports-a-shortfall-and-the-orchestrator-grants-within-the-operator-ceiling.md)).

## Why

Making failure visible beats absorbing it. The same rule applies to these decision records.

## Options rejected

- **Fix the text and start the task again.** Destroys the record.
- **Treat every change as breaking.** Throws away valid work.
- **Treat it as a worker asking for help.** It affects every holder, not one worker.
- **Let the gate (a test run on merged work) catch it.** Kept as a backstop; it is the latest possible moment.

## Consequences and limits

- Some delivered work may still be good after a replacement; each blocked step is judged separately.
- Whether holders should also be told about a compatible change is open.
