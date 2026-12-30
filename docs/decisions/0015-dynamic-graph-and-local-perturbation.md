# Decision 0015: The graph changes during work, and only the changed part moves

**Status:** Accepted

**Amends:** [0010](0010-galaxy-ui-stack.md), [0014](0014-work-node-hierarchy-and-execution-control.md)

**Amended by:** [0058](0058-the-galaxy-layout-stays-solver-free.md)

**Related:** [0007](0007-persistence-and-event-spine.md), [0012](0012-heterogeneous-specialization-primary.md), [0100](0100-the-plan-is-a-living-work-graph.md)

## In short

Work nodes (pieces of work on the graph) appear, finish and get replaced while you watch. A change moves only the dots it concerns, so the rest of the picture holds still. Finished work folds into its parent.

## Context

The need was never a frozen picture. It was that unrelated nodes do not move. Each position comes from the node's own identity, so adding a node does not move its neighbors.

## Decision

- The graph changes continuously as work proceeds.
- Adding or removing a node must not move unrelated nodes. A few cases do move a node: its directory cluster growing past a size step, or its call depth changing ([0058](0058-the-galaxy-layout-stays-solver-free.md)).
- Finished work collapses into its parent and can be expanded again.
- Appearing and disappearing are animated, so a change does not look like a drawing fault.
- New sub-tasks can appear while workers run, so collisions are handled as they arise, not once at the start ([0022](0022-stop-predicting-lock-at-runtime.md)).

## Why

Motion caused by the work is information. Motion caused by unrelated work is noise.

## Options rejected

- Recomputing the whole layout on each change: everything jumps.
- Freezing the layout after the first pass: new nodes have nowhere to go.
- Deleting finished work: its history could not be reviewed.
- Keeping all finished children visible: too much clutter.

## Consequences and limits

- A new node's position is computed from its identity and its parent's, without recomputing the whole layout.
- A new task may need the same files as a running **worker** (a model agent). Making it wait, narrowing it or restarting the worker all run work one at a time, and that must be counted.
