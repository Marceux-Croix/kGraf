# Decision 0085: A failed task is retried on a different model unless one was fixed

**Status:** Accepted
**Related:** [decision 0073](0073-merge-conflicts-get-a-resolver-worker.md), [decision 0075](0075-routing-by-coupling-and-measured-capability.md)

## In short

A **route** is one way to reach a model: a vendor, a request format and an address. If a task fails, kGraf retries it on another route, so a retry does not just repeat the same model's mistake. If you or the plan fixed ("pinned") the route, the retry keeps it.

Words used on this page:

- An **attempt** is one try at a task.
- To **dispatch** a task is to start a worker on it.

## Context

The route chosen at first dispatch was stored on the task, and a retry read it as a pin. So every retry went back to the route that had just failed.

## Decision

- The retry's place in the route order advances with the task's failure count, under both rotation and fitness.
- Only a real pin (a route named in the plan, or a conflict resolver's inherited route) is kept on retry. A route recorded for bookkeeping is not a pin.
- The orchestrator should leave `route` null, so kGraf spreads tasks over all routes. It sets one only when your instruction asks for that route for that work, using a configured name.

### Plan intake repairs

Three certain mistakes are fixed, each with a notice:
- A `route` that is really a task-kind word becomes the task kind. Any other unknown route name is refused.
- An absolute write path inside the repository becomes relative. One outside, or leaving it with `..`, is refused.
- A write to protected state (`.kgraf`, `.git`, Cargo or rustup configuration) is refused with a reason that names it.

## Options rejected

Offsetting every retry (replaces a real pin); clearing the route on failure (drops a pin); changing what attempt 0 means.

## Consequences and limits

Saved run records without the pin flag load as unpinned.
