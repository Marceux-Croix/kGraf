# Decision 0014: Work is a tree of nodes, with progress and blocking computed, and two ways to run it

**Status:** Accepted

**Related:** [0003](0003-graph-is-the-only-surface.md), [0004](0004-single-orchestrator.md), [0007](0007-persistence-and-event-spine.md), [0010](0010-galaxy-ui-stack.md), [0012](0012-heterogeneous-specialization-primary.md), [0013](0013-document-corpus-seeds-the-graph.md), [0015](0015-dynamic-graph-and-local-perturbation.md), [0025](0025-scoping-depth-and-chunk-size.md), [0068](0068-large-graphs-fold-children-into-parents.md), [0081](0081-stubs-land-on-the-integration-branch-first.md), [0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md), [0100](0100-the-plan-is-a-living-work-graph.md)

## In short

A plan is a tree. It breaks into **work nodes** (pieces of work shown on the graph), which break into smaller ones until one fits a single worker (a model agent). That smallest task is a **contract**: its instruction, the files it may write and how it is checked. The graph shows progress and what blocks each piece. kGraf can choose the order, or you can.

## Context

Without a task board ([0003](0003-graph-is-the-only-surface.md)), hierarchy, progress and blocking must appear on the graph itself.

## Decision

- Work is a tree. Work nodes are distinct from code nodes and agent nodes, and link to the code they are expected to touch.
- Splitting stops when a part fits one worker's brief (its task instructions); [0025](0025-scoping-depth-and-chunk-size.md) says what sets that size.
- Clicking a work node expands its children in place. Positions are computed once, so expanding does not rearrange the graph.
- **Progress** is computed from children. A node with no children takes it from its worker's report. **Blocked** is computed from an unfinished dependency, a refused write, or a worker that is stuck or needs input. Neither is stored.
- **Play** lets the **orchestrator** (the planning agent) schedule everything. You can instead select nodes and an order, or fix some and let it fill around them. Your order never overrides the rule that workers do not write the same files.

### Straight chains are merged

A chain is a run of contracts where each waits only on the one before and nothing else waits on the middle ones. Splitting it gains no parallelism but costs time: agreeing on what each hands to the next, merging, and starting a fresh worker. So kGraf merges a chain into one contract:

- only when every step will run on one known **route** (a model at a particular provider), so a mixed-model plan still mixes;
- not if the merged task is too big for one worker and splitting could make a step fit;
- not when you review the plan ([0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md)), chose an order, or set `collapse_chains = false`.

A link is kept split when the first step can offer its function signatures first, and both steps are large. Large means each is at least a quarter of the task size planned for that route. Then the second can start at once against a **stub** (placeholder code with those signatures) ([0081](0081-stubs-land-on-the-integration-branch-first.md)). Each merge and each kept link is written to the run's **trace** (its log).

## Why

Visible splitting is how you can trust and correct it. Computed progress and blocking cannot drift, and blocking appears the moment its cause does.

Chains were worth merging because in 22 local runs the orchestrator's time was 51 to 93 percent of each run, mostly spent on these handoffs. The quarter-size threshold rests on recorded times for asking the model to write these signatures (75 to 186 seconds each on a local model). The time saved by splitting a large link was not measured.

## Options rejected

- A flat list of work items.
- A side panel or tree view: a second place to look.
- Laying out again on each expansion: nodes would jump.
- Stored progress and blocked flags.
- Your order overriding the write rule.

## Consequences and limits

- Three kinds of node react to clicks in three ways, which must be visually clear.
- A merged chain gives one worker more steps in one context.
- How deep splitting should go is not fully settled.
