# Decision 0028: Conversation files are never pruned

**Status:** Accepted
**Related:** [0010](0010-galaxy-ui-stack.md), [0026](0026-agent-communication-is-durable-prose.md),
[0027](0027-contracts-are-amended-or-superseded.md)

## In short

The saved conversations between agents ([0026](0026-agent-communication-is-durable-prose.md)) are kept for good. Nothing is deleted, rotated or cut short. You can always see why an agent did what it did.

## Context

The interface promises that you can see every message an agent sent or received. A record that
spends your money should not be able to remove why it did.

## Decision

Conversation files only grow. The conversation about a replaced agreement is kept too.

## Why

- A conversation that was pruned is the one a returning agent needed.
- A rule that nothing is removed is stronger and easier to check than a retention policy.
- Prose is small: fifty messages of a few hundred words are tens of kilobytes.

## Options rejected

Any policy that keeps or deletes by age or size.

## Consequences and limits

- Repository size should be watched. If it becomes a problem, split or archive the files while keeping
  them addressable.
- Conversations take graph space alongside code, which very large graphs may need to handle
  separately.
