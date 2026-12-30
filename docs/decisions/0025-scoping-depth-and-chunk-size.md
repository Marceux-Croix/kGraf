# Decision 0025: Specify interfaces deeply, and treat piece size as a setting to tune

**Status:** Accepted
**Related:** [0014](0014-work-node-hierarchy-and-execution-control.md),
[0015](0015-dynamic-graph-and-local-perturbation.md),
[0019](0019-gates-at-hierarchy-joins-and-tests-in-done.md),
[0024](0024-the-orchestrator-is-the-hypothesis.md)

## In short

The **orchestrator** (the agent that plans the work) spells out what each piece of work must deliver to the others. It says little about how to build it. Smaller pieces are not automatically better: there is a best size.

## Context

Most multi-agent failures come from one worker assuming another will deliver something it does not.
Plans also change as work goes on, so implementation cannot be specified in advance. Interfaces can.

## Decision

- Planning is **detailed about interfaces** (what one piece gives another) and **brief about implementation** (how to build it).
- Piece size is tuned against measured results, including how much text the provider can reuse from its prompt cache, not chosen by intuition.
  It also sets where splitting stops.

## Why

Smaller pieces help: fewer collisions, briefs that can be fully written, results that can be checked.

Smaller pieces also cost: each one needs written instructions, a start and a result check. A **worker** (a model agent) that lives briefly reuses the provider's prompt cache less. A worker with 4 turns pays about 3.3 times more per turn for the same prefix than one with 60. And deeper splits add levels of test **gates** (test runs that must pass). The number of pairs
running at once does not grow with piece count, because the concurrency cap bounds it.

## Options rejected

- **Specify everything up front.** Impossible for implementation, and a waterfall process.
- **As small as possible.** Ignores cache cost and gate count.
- **As large as one worker can manage.** Large pieces are where wrong expectations start.

## Consequences and limits

- The interface is a separate part of the instructions from the task text.
- The best size is unknown and probably differs by project.
