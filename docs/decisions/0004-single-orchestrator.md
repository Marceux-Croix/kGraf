# Decision 0004: A single orchestrator holds full directional control

**Status:** Accepted

**Related:** [0001](0001-native-agent-loop.md), [0003](0003-graph-is-the-only-surface.md), [0026](0026-agent-communication-is-durable-prose.md), [0067](0067-every-agent-is-an-addressable-session.md)

## In short

One **orchestrator** agent plans and directs the work, and hands tasks to **workers**, the agents that carry them out. Workers may message each other, but they follow the orchestrator's instructions. You get one point of contact that is responsible for the result.

## Context

A set of equal agents that negotiate with each other is slow, costs many tokens, talks past itself and produces work nobody chose. It also gives you nobody to talk to. kGraf offers one point of contact that remembers each decision and its reason, and is accountable for the result.

## Decision

- The orchestrator splits the plan into **briefs** (the instructions for one task). It picks a provider (a company or local server that runs models) and a model for each, unless you pinned one. It starts workers and retires them.
- The orchestrator does not start building before there is an agreed plan. If there is none, its first job is to make one with you.
- Workers may message each other directly, without passing through the orchestrator. Every message is recorded and shown.
- The orchestrator can stop any worker.
- The orchestrator is your normal route. You can also act on a single agent directly (a note, a redirect, a stop); see [0067](0067-every-agent-is-an-addressable-session.md).
- Fixing (pinning) the model or agent type for a task is a limit on the orchestrator's choice, not a separate system.

## Why

Direct worker messages are allowed because they are cheaper: passing a question through the orchestrator pays for the same information three times and adds a turn of delay. It does not make workers independent.

## Options rejected

- **Equal agents negotiating.** For the reasons above.
- **All messages through the orchestrator.** Easier to reason about, but triples the cost of routine questions. Recording every message gives the same audit trail.

## Consequences and limits

- The orchestrator is a single point of failure. Its context (the text the model reads on each request) grows over a long session ([0057](0057-compaction-never-rewrites-and-runs-re-ground-on-the-original-instruction.md)).
- Clicking an agent must show every message it sent or received.
