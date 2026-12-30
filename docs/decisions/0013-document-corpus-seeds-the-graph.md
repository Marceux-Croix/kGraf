# Decision 0013: A project's documents seed the graph, and kGraf imposes no format

**Status:** Accepted

**Related:** [0004](0004-single-orchestrator.md), [0007](0007-persistence-and-event-spine.md), [0053](0053-instructions-and-skills-are-ingested-from-the-user-s-existing-agents.md)

## In short

kGraf reads the documents you already have, such as purpose, conventions, plan, design and decisions, in any format. It builds its plan from them and shows you its reading before it acts. You do not have to rewrite your documents for kGraf.

## Context

Requiring a particular roadmap format would limit kGraf to projects it created. Existing documents already say what matters. That includes the purpose and what to refuse, the coding conventions and check commands, the planned work, the planned parts of the design, decisions that must be followed and history.

## Decision

- kGraf reads the whole documentation set, not one chosen file. No filename, layout or format is required.
- Markdown headings become nodes (dots) on the graph and are read again as they change.
- The result is a stored plan model. The **orchestrator** (the planning agent) shows its reading and takes your correction first.
- With no usable documents, it writes the plan with you.
- **Checks are discovered, never invented.** If the documents name no validation command, kGraf says so and asks.
- The orchestrator and the **workers** (agents that do tasks) must follow rules found in the documents; they are not only advice.

## Why

A format rule would push work onto you and start an argument with every project. A rule-based reader that misreads a heading would fail without telling you.

## Options rejected

- A required roadmap schema.
- Parsing common layouts by rule.

## Consequences and limits

- A model reads prose and will sometimes read it wrong. Your correction is the safeguard.
- Some acceptance criteria written in prose cannot be checked by a machine. kGraf must say so and name what it would need.
- **Revisit if** correcting the reading takes more work than writing a structured file would. An optional format could then be added, never required.
