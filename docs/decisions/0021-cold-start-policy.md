# Decision 0021: A new project has no history, so kGraf starts by guessing which tasks may clash

**Status:** Accepted
**Related:** [0017](0017-concurrency-limits-and-settings.md),
[0018](0018-continuous-merge-and-gate-nodes.md),
[0019](0019-gates-at-hierarchy-joins-and-tests-in-done.md),
[0020](0020-cochange-is-the-collision-relation.md),
[0082](0082-at-most-two-coupled-contracts-in-flight.md)

## In short

A new repository has no record of which files change together, so kGraf cannot tell which tasks will interfere. The plan is to guess from folder layout, run tasks in parallel anyway and rely on **gates** (test runs on the merged work) to catch mistakes. This folder guess and the slow raising of the limit are not built yet.

## Context

A **collision** is two workers' changes interfering; a **worker** is a model agent doing one task. **Co-change** (files that changed together in git history) is the best hint about which files collide.

A repository with history is fine even if kGraf was never used on it, since git records changes
whoever made them. The real cold start is the first commit. Starting tasks without proof that they will not collide is affordable only
because gates exist for other reasons: a collision that slips through is caught at the next one.

## Decision

With no usable co-change history:

- **Directory proximity is the first guess.** Files that share a path prefix are assumed more likely
  to collide.
- **Tasks start optimistically.** Work runs in parallel within the cap; collisions are observed and
  recorded, and gates absorb the damage.
- **The cap on how many run at once rises with evidence.** It starts low. Your own setting always wins.

kGraf should show when it is acting on a guess rather than on evidence.

## Why

- The call graph (which function calls which) was measured as nearly useless for predicting collisions: a random file set of the
  same size came within 0.062. Folders are crude but follow how people group work.
- Each observed collision is a labeled example that history cannot provide.

## Options rejected

- **Run everything one at a time until data exists.** Gives up parallelism when collisions are cheapest.
- **No cap and no first guess.** A new project is where kGraf knows least.
- **The call graph as the first guess.** Rejected on the measurement above.

## Consequences and limits

- The folder guess and the gradual raise described here are not built. Two things limit dependent work today. First, at most two **contracts** (tasks of the plan) from one group of dependent tasks run at once ([0082](0082-at-most-two-coupled-contracts-in-flight.md)). Second, **write leases** (exclusive rights to write files) apply
  ([0022](0022-stop-predicting-lock-at-runtime.md)).
- Whether the folder guess beats no guess has not been measured. How fast to raise the limit is open.
