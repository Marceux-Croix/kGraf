# Decision 0003: The graph is the only work surface; no kanban

**Status:** Accepted

**Related:** [0014](0014-work-node-hierarchy-and-execution-control.md), [0017](0017-concurrency-limits-and-settings.md), [0063](0063-one-live-activity-card-routing-back-to-the-graph.md)

## In short

You direct all work in two places: the code graph (an on-screen map of your code and work) and one text box. You type into that box to the **orchestrator**, the agent that plans and directs the other agents. There is no task board. A settings screen holds configuration only, and one small activity card lists recent events. So you have one place to watch.

## Context

A kanban board helps a team of people see whose task is what and what is blocked. You are not one of the workers, and the agents do not need a visual queue. A board would pull you from directing the design into moving cards, which is the work kGraf exists to remove.

## Decision

- No board, columns, cards, backlog view or drag-to-prioritize.
- A new panel must first show why its information cannot live on the graph or be asked of the orchestrator.
- **Settings** is allowed, for configuration only. It never shows work state ([0017](0017-concurrency-limits-and-settings.md)).
- **One activity card** of recent change events, each row leading to its node on the graph, is allowed ([0063](0063-one-live-activity-card-routing-back-to-the-graph.md)).
- The orchestrator orders the work by default. You can select nodes and choose an order ([0014](0014-work-node-hierarchy-and-execution-control.md)).

## Why

A second surface must be watched, drifts from the graph, and repeats what the graph already shows: work in progress appears as agents attached to nodes, planned work as nodes not yet filled in, and blocked work as a mark on the node.

## Options rejected

- **A board beside the graph.** Familiar, but a second place to look that can drift.
- **A board instead of the graph.** The graph is the product.

## Consequences and limits

- Every state a board would show must be drawn on the graph (a node is one dot on it) or answered by the orchestrator. Some states are harder to show this way.
- Requests for a board, task list or sprint view are refused by default.
- **Revisit if** real use shows an important state that cannot be drawn on the graph. That argues for drawing that one state, not for a board.
