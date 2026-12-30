# Decision 0073: When two changes conflict, one worker tries to combine them first

**Status:** Accepted
**Related:** [decision 0018](0018-continuous-merge-and-gate-nodes.md), [decision 0067](0067-every-agent-is-an-addressable-session.md), [decision 0074](0074-speculative-merge-reports-and-never-delays.md)

## In short

Several **workers** (agents that each do one task) work at once, and their finished changes are merged into one branch. When two changes conflict, kGraf sends one more worker, the "resolver", to combine them. Only if that fails is the original task done again from scratch.

Words used on this page:

- A **lease** is a lock that lets one worker at a time write a file.
- A **worktree** is a separate checkout of your repository where a worker edits.
- An **attempt** is one try at a task.
- To **dispatch** a task is to start a worker on it.
- A **brief** is the written instructions a worker is given.

## Context

Throwing away a conflicting attempt loses real work, just because two tasks touched the same lines. Attempts from different model vendors are more likely to conflict.

## Decision

- The resolver is an ordinary task on the graph. It may write only the conflicted paths. Its brief carries the conflicting change, the current branch tip and the conflict detail, quoted as reference.
- Its worktree starts at the current tip, and the conflicting commit stays reachable so it can bring the change in by hand.
- It shares the original task's lease (the right to edit those files). The graph marks it as a resolver, and you cannot message it directly.
- It gets exactly one attempt. Success closes the original task. Any failure re-dispatches the original task from the new tip.
- Its merge goes through the normal merge and checks.

## Options rejected

- **Only note the discard:** recovers nothing.
- **A new lease for the resolver:** deadlocked, because the original task still holds it.
- **Resolving inside the conflicted worktree:** its uncommitted intent would bias the result.
- **Letting a resolver retry:** falling back is the honest outcome.

## Consequences and limits

A resolver is judged only on resolving the conflict and merging; correctness is covered by the next quality check, as for any task.
