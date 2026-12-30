# Decision 0026: An agreement between two tasks is a signature and a test; agents talk in plain English saved in the repository

**Status:** Accepted
**Related:** [0004](0004-single-orchestrator.md),
[0012](0012-heterogeneous-specialization-primary.md),
[0024](0024-the-orchestrator-is-the-hypothesis.md),
[0027](0027-contracts-are-amended-or-superseded.md),
[0028](0028-no-pruning.md)

## In short

When two workers (model agents) depend on each other, their agreement is a function **signature** and a **test**, with a short explanation. Messages between agents are ordinary English, saved as Markdown files in your repository and shown on the graph. So you can read what they said, and the test can prove whether they kept the agreement.

## Context

Plain prose alone is what failing agent pairs already had. A file in the repository reads the same to every provider's model. It turns a structural mismatch into a compile error and a behavioral one into a test failure. It also shows up in a diff.

## Decision

- An **interface** (the agreement) is a signature and a test, wrapped in a short written explanation. Contract checks, which write and verify these, are off unless you turn them on ([0030](0030-mechanical-classification-and-early-detection.md)).
- Messages between agents are plain English. Only the sender, recipient and similar header fields have a fixed format.
- Messages are appended to files under `docs/agent-comms/`, one file per pair, never rewritten. In a run with an **orchestrator** (the planning agent) they are committed on the run branch.
- kGraf's message system is the only writer of those files. Agents never write them.
- The files are indexed into the code graph, so later agents can search past discussions.
- An agent's identity (its role and scope) persists; the process running it does not.

## Why

- A person can read what happened without a special tool. Prose costs more tokens; that is accepted.
- One writer per file avoids the very write collisions kGraf exists to prevent.
- A pair that works together again finds what was settled before.

## Options rejected

- **Prose alone as the agreement.** Nothing verifies it.
- **A typed declaration block or an interface language.** Needs a renderer for people, support varies
  by provider, and is too heavy for one repository.
- **One log per session, or storage outside the repository.** Loses continuity and versioning.
- **Agents writing their own files.** Invites collisions.

## Consequences and limits

- What an agent writes (which files it may change) and what it delivers (the interface) are two
  separate statements.
- The orchestrator must write a correct interface before the code exists. That is the likeliest point
  of failure.
- The repository grows with conversation. Volume is limited by sending messages in batches, not by deleting them.
