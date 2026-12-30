# Decision 0024: Supervision by one orchestrator is a hypothesis to be tested with three setups

**Status:** Accepted
**Related:** [0004](0004-single-orchestrator.md),
[0022](0022-stop-predicting-lock-at-runtime.md),
[0023](0023-the-coordination-curse.md)

## In short

kGraf has one **orchestrator**: the agent that writes each worker's instructions and checks every result. This might fix the ways cooperating agents fail, but that is untested. The test compares one agent, two agents that talk to each other, and two agents under a supervisor.

## Context

The benchmark in [0023](0023-the-coordination-curse.md) tested peers only. No agent wrote the
interface between the two features or checked delivery. A single director would change each failure:

| Failure | Share | What one director changes |
| --- | --- | --- |
| Expectation | 42% | It writes both briefs (task instructions), so it owns the interface. |
| Commitment | 32% | Delivery is checked against the brief. |
| Communication | 26% | The director is the shared context. |

It might still fail: the director is also a model and can write two briefs on one wrong assumption. The closest published large multi-agent build recorded agents repeatedly undoing each other's work. And writing tight interfaces costs effort and latency.

## Decision

- Test three arms: solo, peer-coordinated, and supervised.
- The orchestrator owns the interface between concurrent briefs, not just each brief: each says what
  it will deliver to the other.
- A worker's delivery is checked against its brief. A result that does not meet it is reported as a
  failure.

## Why

If supervised beats solo, concurrency is justified and the orchestrator is why. If it beats peers but
loses to solo, run specialists one after another. If it only matches peers, a single director rests only on what it gives you: you have one thing to talk to.

## Options rejected

- **Two arms only (solo against peers).** That repeats the published measurement.
- **Assume supervision works.**

## Consequences and limits

- Brief quality matters more than model choice or context handling.
- Whether the orchestrator can notice its own bad split before workers fail is partly answered by the checks run before workers start, described in [0030](0030-mechanical-classification-and-early-detection.md). Those only
  catch what they can compile or test.
