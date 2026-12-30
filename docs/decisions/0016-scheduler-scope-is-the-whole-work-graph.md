# Decision 0016: The scheduler works over the whole work graph

**Status:** Accepted

**Related:** [0012](0012-heterogeneous-specialization-primary.md), [0014](0014-work-node-hierarchy-and-execution-control.md), [0015](0015-dynamic-graph-and-local-perturbation.md), [0017](0017-concurrency-limits-and-settings.md)

## In short

The plan's headings only organize work. Any task whose dependencies are done can start, whichever plan item it belongs to. So more work runs at the same time.

## Context

Scheduling one item at a time would be simpler. But it wastes the chance to run work at the same time when an item has few or dependent parts. The plan's layout would then decide speed.

## Decision

- A task is **ready** when its dependencies are done, whatever its parent.
- It is **admitted** when it does not need the same files as a running **worker** (a model agent) ([0022](0022-stop-predicting-lock-at-runtime.md)).
- The two checks are separate, so the screen can show which one is stopping a task.
- Since very many tasks can be ready at once, the number running at once is an explicit limit ([0017](0017-concurrency-limits-and-settings.md)).

## Why

Work then runs at the same time both within an item and across items.

## Options rejected

- Scheduling within one plan item only.

## Consequences and limits

- Choosing what to start must be repeated as the plan changes.
- **Revisit if** that proves too slow or costly to run continuously.
