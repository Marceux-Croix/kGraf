# Decision 0032: Search is a way to navigate, and its results are a selection on the graph

**Status:** Accepted. How results are shown is refined by
[0034](0034-one-text-surface.md).
**Related:** [0007](0007-persistence-and-event-spine.md), [0010](0010-galaxy-ui-stack.md),
[0026](0026-agent-communication-is-durable-prose.md), [0028](0028-no-pruning.md)

## In short

kGraf's main view is a graph (an on-screen map) of your code and work. With thousands of items you cannot find one by looking. A search field beside the input box finds it: matches light up on the graph, and there is no separate results page.

## Context

The field works like a mail search box: plain text, operators typed inline, everything searched by
default, results while you type.

## Decision

- The search field is separate from the box that talks to the **orchestrator** (the agent that plans and directs the work). "Where is the config
  parser" could be either a question for a model or a lookup, and merging them would guess.
- Every term must match; quoted words are one phrase.
- Operators:

| Operator | Matches |
| --- | --- |
| `agent:` | agents by id, and their conversations |
| `symbol:` | code by name or qualified name |
| `file:` | code by path |
| `task:`, `contract:` | work items by id, label or task instructions (a contract is one task of the plan) |
| `touched:` | agents and work that held or touched a path |
| `status:` | work by state, such as `done`, `blocked` or `held` (waiting to start) |
| `vendor:`, `model:` | work by the model and provider that ran it (its route) |
| `before:`, `after:` | conversation turns by date (`YYYY-MM-DD`) |

- A bad operator value is shown as an error. The query is never silently narrowed.
- Ranking prefers exact and prefix name matches, then functions, methods and types, then what you are
  looking at. Conversations rank by recency.
- Completed and collapsed work stays searchable.

## Why

- A results page would be a second rendering of objects the graph already shows, and the two would
  drift.
- Labels or saved views would add a second organizing structure.

## Options rejected

- **One merged box for search and instructions.**
- **Labels, folders or a scope picker.**

## Consequences and limits

- Search is a linear scan, measured well under a frame at 10,000 code nodes in a release build.
- There is no full-text index, semantic search or regex mode.
- Ranking will get noisier as conversations accumulate.
- Saved queries and searching across projects are undecided.
