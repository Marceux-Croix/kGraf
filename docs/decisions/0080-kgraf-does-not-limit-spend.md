# Decision 0080: kGraf does not limit spend

**Status:** Accepted
**Related:** [decision 0017](0017-concurrency-limits-and-settings.md) (its spend caps are removed; its other limits stand), [decision 0067](0067-every-agent-is-an-addressable-session.md)

## In short

kGraf never stops or refuses work because of cost. It does record the cost of every call. If you need a hard spending limit, set it in your model provider's own console.

Words used on this page:

- A **worker** is an agent that carries out one task.
- To **dispatch** a task is to start a worker on it.

## Context

Per-task, per-run and per-hour caps, and a per-worker ceiling, ended or paused runs when a configured amount was passed. A spend limit is a different question from how much runs at once.

## Decision

- No dispatch, reservation or round is refused for lack of budget. There are no cap flags.
- Every token and cost is still attributed. Estimates are still held and compared with actual cost.
- An old configuration file that sets a cap loads, with a one-time notice that it is ignored.
- Limits on how many agents run, how many rounds a worker may take and how large a request may be are unchanged. They are not spend limits.

## Options rejected

Very high default caps (a hidden limit is still a limit); keeping the refusal machinery but always succeeding (dead code).

## Consequences and limits

A run that exceeds any amount runs to completion. Scripts that pass the old cap flags must drop them. Removing a cap says nothing about whether spend goes up or down.
