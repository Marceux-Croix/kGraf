# Decision 0081: Placeholder code for shared interfaces is committed before work starts

**Status:** Accepted
**Related:** [decision 0018](0018-continuous-merge-and-gate-nodes.md), [decision 0030](0030-mechanical-classification-and-early-detection.md), [decision 0086](0086-empty-attempts-checked-against-a-placeholder.md)

## In short

Sometimes one task builds code that another will use. kGraf first writes a **stub**: placeholder code that declares each function without implementing it. Once checks on the stub pass, kGraf commits it to the run's branch. Every **worker** (agent doing one task) then starts from code that already compiles against it.

Words used on this page:

- A **worker** is an agent that carries out one task.
- A **held** task is paused until you act.
- To **dispatch** a task is to start a worker on it.
- A **brief** is the written instructions a worker is given.
- The **run branch** (or integration branch) is the git branch where a run's finished work collects.

## Context

The checks prove the interface is sound. But a worker started afterward had only the written brief, on a branch that had never seen the stubs.

## Decision

- One commit per interface version, before either party is dispatched.
- It goes through the normal merge path, so it gets the same safety checks. Only trusted git attributes apply, no git hooks or filesystem watchers run, and protected paths are refused.
- A failure to commit holds the run, like any check failure.
- A producer that leaves a stub unchanged is caught by byte comparison and the file is named.

## Options rejected

- Writing the files into git without a checkout: it would repeat every safety check.
- Marker comments instead of byte comparison: they need comment rules per language and would change the file after it was checked.

## Consequences and limits

Stub commits are ordinary commits in the run's history.
