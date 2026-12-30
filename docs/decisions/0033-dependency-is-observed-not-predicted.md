# Decision 0033: kGraf watches what an agent reads, instead of asking it to predict what it depends on

**Status:** Accepted
**Related:** [0007](0007-persistence-and-event-spine.md),
[0031](0031-closing-the-vacuity-and-handshake-holes.md),
[0067](0067-every-agent-is-an-addressable-session.md)

## In short

kGraf watches which files and code each **worker** (model agent) actually reads. If one of them changes, the worker is told. The worker is not asked to guess in advance what must stay the same.

## Context

A worker's **read set** is the files and code it actually read.

Predicting what a change will break was measured and found not to work. What an agent *relied on* is
different: it is visible, since kGraf sees every read.

## Decision

- An agent is subscribed to what it reads and notified when it changes. A change notice can arrive
  while the agent is running ([0067](0067-every-agent-is-an-addressable-session.md)).
- A message about a path reaches a **contract** (one task of the plan) if it depends on the sender or has read that path.
- Each worker is asked what it expects of others (the handshake). That question is limited to the interface (the agreement) the agent uses, which is already listed.

## Why

- Telling an agent when something it read changes avoids guessing. kGraf's single change log already supports it.
- A notice about an irrelevant change costs a message. A missed one costs silent staleness.

## Options rejected

- **Ask the agent to predict its dependencies.** The failed problem, asked of a model.
- **Drop the question about stability.** Undeclared dependency is a real failure.
- **Observation only.** At the start nothing has been read yet.

## Consequences and limits

Reading a file is not the same as depending on it, so some notices are not needed. An assumption the
agent never read, such as "running the parser twice changes nothing", is invisible. Only **gates** (test runs on merged work) can catch those.
