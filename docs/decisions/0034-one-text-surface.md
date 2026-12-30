# Decision 0034: One text panel, fed by selection or search

**Status:** Accepted
**Related:** [0004](0004-single-orchestrator.md), [0032](0032-search-is-primary-navigation.md),
[0063](0063-one-live-activity-card-routing-back-to-the-graph.md),
[0067](0067-every-agent-is-an-addressable-session.md)

## In short

The graph shows how things connect but cannot show text. So there is one panel beside it. Click an agent and the panel shows everything that agent said and did (its transcript). Search and it shows the matching passages.

## Context

An agent's transcript must be readable in full, and search results need context. Two panels would be
two places for the same content.

## Decision

- One text surface, used by both.
- Choosing a snippet selects its node on the graph and expands the surrounding conversation in place.
- The panel shows content. You act on the graph or through the orchestrator.

## Why

Text is the thing the graph cannot draw, so a text panel duplicates nothing. A status readout or
activity list would. A snippet that leads back to the graph keeps the graph the main surface.

## Options rejected

- **Separate search and transcript panels.** They would drift apart.
- **Highlighting without snippets.** You could not see why something matched.
- **Text on the graph as labels.** Unreadable at scale.
- **A full-screen reader.** It becomes a destination instead of a route.

## Consequences and limits

- Retired agents stay searchable, since conversations are kept for good.
- Whether the panel is always shown or dismissible is open.
