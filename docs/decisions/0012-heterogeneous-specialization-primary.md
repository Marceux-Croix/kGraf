# Decision 0012: Different specialists on different parts is the primary mode

**Status:** Accepted

**Supersedes:** [0009](0009-disjoint-state-write-discipline.md) (in part: choosing between repeated attempts)

**Related:** [0004](0004-single-orchestrator.md), [0008](0008-cost-position.md), [0009](0009-disjoint-state-write-discipline.md), [0022](0022-stop-predicting-lock-at-runtime.md)

## In short

The orchestrator (the planning agent) splits a problem into parts. It gives each part to a worker (a model agent) chosen for it, possibly from a different company, and the workers run at the same time. You get specialists cooperating on your problem. For a hard or important part, several workers can try it and a check picks the winner.

## Context

The goal is several vendors cooperating on one problem, not competing attempts. That choice gives up the best evidence (repeated sampling helps only when a check picks among redundant attempts) and puts kGraf in the worst-measured case: uncoordinated workers on one repository (pair success 23.3%), with different vendors, where conflicts run at 41.7% ([0009](0009-disjoint-state-write-discipline.md)).

The fix is known and cheap. Declaring which files will be written before writing raised pair success to 50.0% and integration success to 96.7%. A short coordination message recovered most of the lost ground.

## Decision

- Division of labor is the primary mode.
- Each concurrent worker declares the files it will write before it writes them ([0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md) covers widening that list).
- Repeated attempts, where a check picks the winner, remain a secondary mode.
- kGraf measures and reports how much of the work ran one at a time.

Predicting which files will collide was dropped in favor of locking files while they are written ([0022](0022-stop-predicting-lock-at-runtime.md)).

## Why

This is the product: cooperation between specialists. Choosing the other mode because its evidence is better would build the wrong thing.

## Options rejected

- **Redundant attempts as the main mode.** Not what kGraf is for.
- **Division of labor where workers do not declare their files.** The arrangement the evidence condemns most directly.

## Consequences and limits

- How well the orchestrator splits work decides whether kGraf is useful. Anthropic's caution that coding has few parallel subtasks applies directly.
- The verifier checks that the parts work together.
- The permissive alternative measured worse: when the split between workers changed during work, pair success fell to 22.2%.
- **Revisit if** so much work runs one at a time that parallelism gives no speed or quality benefit. Then specialists would run in sequence.
