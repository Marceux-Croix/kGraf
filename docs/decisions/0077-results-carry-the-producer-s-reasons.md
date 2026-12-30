# Decision 0077: A worker's result carries its own written reasons, for a dependent worker to read

**Status:** Accepted
**Related:** [decision 0005](0005-internal-envelope-and-protocols.md), [decision 0026](0026-agent-communication-is-durable-prose.md), [decision 0043](0043-one-shared-prefix-many-private-slices.md)

## In short

A **worker** (an agent doing one task) can add a short note to its answer saying what it decided and why. A later task that builds on its work receives that note, so it does not have to guess.

Words used on this page:

- A **contract** is one task of the plan, with the files it may write and its check.
- The **trace** is the recorded log of what a run did.
- The **shared prefix** is the identical text every worker's request starts with.
- A **brief** is the written instructions a worker is given.

## Context

A dependent worker sees only the finished code, not which design was chosen or what was assumed. On a different model or vendor, it cannot ask.

## Decision

- The worker may write, in a form its instructions ask for, what it decided, what it rejected and what it assumed about related contracts. Length is limited; a cut is marked.
- The dependent's brief includes the note, labeled as another model's own words and quoted as reference, not as an instruction.
- It is the model's composed prose, unlike a private reasoning trace, which never crosses models.
- No note means none is recorded. kGraf never invents one.

## Options rejected

- A separate model call to fill a fixed field: every worker would pay for it.
- Inventing a reason from the diff: nobody could tell it from a real one.
- Unlimited length: the note is repeated in every dependent's request.

## Consequences and limits

The note goes into the dependent's private part of the prompt, so it does not disturb the cached shared prefix.
