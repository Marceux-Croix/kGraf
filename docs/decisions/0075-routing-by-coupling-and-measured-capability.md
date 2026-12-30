# Decision 0075: Optional choice of model by past results for each kind of task

**Status:** Accepted
**Related:** [decision 0012](0012-heterogeneous-specialization-primary.md), [decision 0023](0023-the-coordination-curse.md), [decision 0043](0043-one-shared-prefix-many-private-slices.md), [decision 0080](0080-kgraf-does-not-limit-spend.md), [decision 0085](0085-retry-route-diversity.md)

## In short

A **route** is one way to reach a model: a vendor, a request format and an address. By default kGraf gives each new task the next route in turn. You can instead turn on a "fitness" policy that picks the route with the best record on that kind of task. It keeps related tasks on one vendor, because agents from different vendors clash more often.

Words used on this page:

- A **contract** is one task of the plan, with the files it may write and its check.
- An **attempt** is one try at a task.
- A **held** task is paused until you act.
- An **interface** is the agreement on code that one task builds and another uses.
- To **dispatch** a task is to start a worker on it.

## Context

Plain rotation ignores that cross-vendor work conflicts more, and nothing told kGraf which model is good at which kind of task.

## Decision

- **Fitness is opt-in.** Rotation stays the default. Outcomes of verified attempts are recorded under both, so switching later does not start from nothing.
- **Kinds of task:** interface, implementation, test, refactor, script, documentation. A route is judged per kind.
- **Capability comes from kGraf's own recorded outcomes.** An offline benchmark is the starting estimate until a route has enough live results for a kind; the live record then replaces it. The two are never blended.
- **The goal** is lowest expected cost per successfully completed task, not lowest price.
- **Unpriced routes are never excluded or refused.** A local model is ranked at zero cost, an unpriced hosted route on success rate. Unpriced spend is reported as unpriced, never zero. A call above an input size where the vendor bills a different rate, on a model priced only at its base rate, is unpriced.
- **Coupled contracts stay on one vendor** (same files, depend on each other, or tend to change together), though the model may differ per kind.
- **Interface work has a quality floor.** A route measured below it gets no interface work. An unmeasured route stays eligible.
- **Retries** escalate to a better-measured route, same vendor first. Crossing vendors is recorded as breaking the coupling.
- **A small, repeatable share** of dispatches goes to unmeasured routes.
- Every routing choice is recorded with its reason.

### Routes that are down or not ready

- A route that is not ready is passed over. A contract waiting on one is held after 20 minutes from its first failed check, with a notice to fix the route and run `kgraf orchestrate --resume <run>`.
- A call that fails to connect or breaks in transit takes the route out of use for 30 seconds. The time doubles with each fault in a row, up to 10 minutes. The attempt does not count against the contract. With no other route, the contract waits and probes; after three faults in a row it is held, naming the route. The run report lists every faulted route. An HTTP error status or a refusal is an answer from a running server and does not count. A dropped call may have been billed and stays unreconciled.

## Options rejected

- One model per coupled group.
- Ranking by price.
- Fitness as the default before it is measured.
- Counting a connection fault against the contract.
- Retrying inside the worker loop: a dropped call would be paid for twice.

## Consequences and limits

Fitness routing has not been measured in live use. It makes no claim to reduce spend.
