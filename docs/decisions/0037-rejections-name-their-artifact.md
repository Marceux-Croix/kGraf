# Decision 0037: A rejected challenge names what it was checked against, or says it is judgment

**Status:** Accepted
**Related:** [0029](0029-agents-may-challenge-a-contract.md),
[0035](0035-challenge-escalation.md), [0036](0036-what-counts-as-a-clear-error.md)

## In short

A **worker** (model agent) can challenge an agreement about what one task hands to another (an **interface**). If the **orchestrator** (the agent that wrote it) keeps the agreement, it names the written record that settles the matter. Otherwise it says plainly that it is a judgment call. Saying the same thing again does not reach you. New evidence that the record cannot settle does.

## Context

Always demanding a citation invites a made-up one, which looks like evidence and is not. And if any
repeat reached you, a worker could get there by repeating itself.

## Decision

- If a written record (a file, a test, the saved conversation) settles the challenge, the rejection names it. If none does, it says
  "judgment" and cites nothing.
- A repeat challenge (from the workers on the same **contract**, one task of the plan, including a retry) escalates only with new evidence that differs from the first. Examples are something not consulted, something to recompute or a quote. The record is checked first.
- A quote from a project file escalates only if three things hold. The quote really exists, one bounded check finds a contradiction with the interface, and the interface's own text does not settle it. A
  contradiction found in the interface's text makes the orchestrator reverse itself.
- Each worker has a bounded number of challenges, and one open challenge per interface.

## Why

"Rejected on this record" tells a worker where to look. "Rejected on judgment" tells it that raising
the matter again can reach you.

## Options rejected

- **Any repeat escalates.** A worker could force your attention by repeating.
- **Any verified quote escalates.** A worker could quote any line of any file.

## Consequences and limits

A way to dispute the citation itself, saying the record does not say what the rejection claims, does
not exist.
