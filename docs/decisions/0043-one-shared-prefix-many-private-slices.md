# Decision 0043: Workers' requests start with the same text, and their own material comes after

**Status:** Accepted
**Related:** [0006](0006-provider-layer-shape.md), [0008](0008-cost-position.md),
[0012](0012-heterogeneous-specialization-primary.md)

## In short

A model **provider** can reuse (cache) the start of a request when it is byte for byte the same as an earlier one. So every **worker** (model agent) starts its request with the same **shared prefix**, and only what follows is its own.

## Context

With a different start for each worker, N workers pay N cache writes. With one shared start, one
write serves all of them.

## Decision

1. **Shared prefix:** system prompt, tool definitions and a pool of broadly useful code slices. It is identical for every worker on the same vendor, model and protocol (request format), ending at a cache marker where
   the protocol has one.
2. **Private part:** the worker's brief (task instructions), its own slices (selected pieces of code) and its transcript.

Nothing worker-specific (id, time, brief, ordering) comes before the marker; kGraf refuses it. (The **cache marker** tells the provider where the reusable part ends.) If the
shared content really changes during a run, the prefix is replaced. This happens, for example, when a code map (graph) appears and adds a tool. Then the **trace** (the run's log) records it.

A worker's slices are read from its own **worktree** (its separate checkout of the repository). A slice that cannot be read, or a worker with no
graph, leaves the slice out and lists it; the worker starts and reads files itself. Slice names may be
written as `path::Name`, `Type::method`, `Trait::method`, a file stem or a crate prefix; an ambiguous
name matches nothing and lists the candidates.

## Why

A cache read is billed at a discount. The pool is charged to every worker, so it holds only what most
of them need.

## Options rejected

- **Per-worker prefixes.**
- **One long-lived worker instead of many.** Whether it does better is a separate open question.
- **A shared conversation that workers append to.** Workers would be changing the same data.
- **Every slice in the pool.** Each would be charged to every worker.

## Consequences and limits

- This does not reduce tokens processed, and any price effect depends on the provider and is not
  guaranteed until measured. kGraf does not claim savings.
- A cache belongs to one vendor's endpoint and model and expires in minutes.
- It never overrides choosing the right model for a task.
