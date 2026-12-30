# Decision 0063: One small list of recent events, each linked to the graph

**Status:** Accepted
**Related:** [decision 0004](0004-single-orchestrator.md), [decision 0015](0015-dynamic-graph-and-local-perturbation.md), [decision 0028](0028-no-pruning.md), [decision 0032](0032-search-is-primary-navigation.md), [decision 0034](0034-one-text-surface.md)

## In short

You follow work on the graph (a picture of your code and tasks) and in one text panel. kGraf adds only one more thing: a small card that lists recent events in time order. It shows what you missed. Clicking a row takes you to the thing on the graph it is about. The card has no buttons and keeps no state of its own.

Words used on this page:

- The **orchestrator** is the agent that plans your request and directs the others.

## Context

The graph draws state at one instant. It cannot show the order in which things happened, and an animation you did not see leaves nothing behind. The card shows order and missed events, without repeating what the graph or text panel draws.

## Decision

1. **One card**, beside the graph, below the text panel, newest first.
2. **Rows are change-log events only:** a time, who (the agent or the indexer) and one line. It stores no state and derives nothing: no counts, status table, progress summary or grouping.
3. **Every row routes to the graph.** Selecting it selects the node and uses the graph's highlight and camera. A row whose event names no drawn node has no link.
4. **No actions.** No approve, retry, reorder or dismiss, and no status filters. Approvals and questions stay with the orchestrator.
5. **No second card, history page or activity panel.** A change that adds counts, filters, actions or a second instance contradicts this decision.

## Why

Summaries of work state would make it a dashboard, and actions would make it a second work surface.

## Options rejected

- **Only transient animation on the graph:** missed events and their order are lost.
- **A third feed in the text panel:** it would displace the transcript you are reading.
- **Asking the orchestrator what happened:** each answer costs a model call.
- **A run-history view with filters:** a second rendering of the graph; search already reaches old events.

## Consequences and limits

The card reads the same change log that drives the live graph. An event that never reaches the log cannot appear.

A time slider that shows the graph as it was at a past moment is not built. The log does not hold enough to rebuild every status. The app's scrubber bar stays at the live edge.
