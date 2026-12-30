# Decision 0076: A task that uses another's code first writes a test of what it expects

**Status:** Accepted
**Related:** [decision 0023](0023-the-coordination-curse.md), [decision 0030](0030-mechanical-classification-and-early-detection.md), [decision 0031](0031-closing-the-vacuity-and-handshake-holes.md)

## In short

Sometimes one task builds code that another task will use. The task that will use it (the **consumer**) first writes a test of what it expects. The task that builds it (the **producer**) must pass that test. This catches misunderstandings between two agents early.

Words used on this page:

- The **orchestrator** is the agent that plans your request and directs the others.
- A **gate** is a step that runs your tests on merged work.
- To **dispatch** a task is to start a worker on it.

## Context

A common failure in concurrent work is one agent misjudging what another will deliver. Comparing what each side says in prose cannot catch a paraphrase or an unstated assumption.

## Decision

- Before the producer is dispatched, each consumer writes one test, using only the declared symbols, without seeing the placeholder or real implementation.
- The test is accepted only if it compiles against a placeholder, fails against it, and passes against a correct reference. Otherwise it is dropped.
- A producer that fails an accepted test is challenged by name, with the expectation it failed.
- The test is written on the route that will build the consumer's own side, so it reflects that model's reading.
- At most one accepted test per consumer-producer pair and interface version.

## Options rejected

- The orchestrator writing the test: the same author's wrong assumption goes unchecked.
- Not starting the producer until a test exists.
- A general "tests failed" gate that does not say whose expectation failed.

## Consequences and limits

This complements the prose comparison. It does not block: a consumer that cannot write a useful test does not stop the run.
