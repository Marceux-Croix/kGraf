# Decision 0058: The graph layout uses no physics simulation

**Status:** Accepted
**Related:** [decision 0007](0007-persistence-and-event-spine.md), [decision 0010](0010-galaxy-ui-stack.md), [decision 0015](0015-dynamic-graph-and-local-perturbation.md), [decision 0054](0054-a-native-rust-shell-that-runs-without-a-gpu.md)

## In short

The galaxy is the graph view, where code is drawn as clusters of stars. Each star's position is computed once from facts about it and then saved. No physics simulation moves the stars around, so adding code does not shake the whole picture.

## Context

The target look is clearly separated clusters, which a reference code-visualization tool gets from force-directed refinement (a physics simulation). Measured here, that refinement hits its own iteration limit and moves every node on any insertion.

## Decision

- Position is a pure function, cached. No force refinement runs globally, per cluster or on the GPU.
- The reference tool's layout rules are ported: ring seeding by directory hash, a vertical axis by call depth, and its color, size and density rules.
- A cluster's disc grows with its size in power-of-two buckets.
- An existing node moves in two cases only. In the first, its cluster passes a size step above a threshold, and that cluster alone grows around its center. In the second, the node's own call depth changes. Both reach the view through the normal change log and can be animated.

## Why

Size-bucketed discs match the reference tool's spread with low overlap, stay fast at large node counts, and most insertions move nothing.

## Options rejected

- **Global force refinement:** best separation, but every insertion moves every node, and it is slow.
- **Per-cluster refinement:** still moves a whole cluster per insertion, at much higher cost.
- **A fixed-size disc:** stable and cheap, but more than half of the stars overlap.

## Consequences and limits

At very large node counts, several hundred clusters would crowd one ring and overlap badly. A larger or multi-ring layout is needed and not yet measured.
