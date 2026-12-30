# Decision 0019: Every parent node has a check, and done includes tests

**Status:** Accepted

**Amends:** [0018](0018-continuous-merge-and-gate-nodes.md) (when checks run)

**Related:** [0007](0007-persistence-and-event-spine.md), [0013](0013-document-corpus-seeds-the-graph.md), [0014](0014-work-node-hierarchy-and-execution-control.md), [0018](0018-continuous-merge-and-gate-nodes.md)

## In short

A **gate** is a test command that must pass. A gate runs wherever child tasks join into their parent in the plan. Work counts as done only when the code exists and has passing tests. So "done" on screen means tested.

## Context

A timed gate is hard to predict and invisible in the plan. Gates tied to the plan's shape are visible before the run. Writing tests is normal practice, but it must fit the rule that kGraf never invents a check ([0013](0013-document-corpus-seeds-the-graph.md)).

## Decision

- Every node with children carries a gate, which runs when the children are done. Tasks with no children rely on their parent's gate. A timed gate can be added for long work.
- A **worker** (the model agent doing the task) writes tests for what it built, as part of its task.
- **The test runner is discovered; the test content is produced.** For a project with no test setup, building one is a visible work node.
- Done is computed: code with passing tests is complete; code without tests is partial. A worker that cannot test its work says so and reports it as partial.

## Why

Deferred tests do not get written, and calling untested work done makes computed progress false.

## Options rejected

- Timed gates as the main mechanism.
- A full gate on every task with no children: too costly.
- Tests as a later phase.

## Consequences and limits

- Gates share the concurrency limit, so a plan with many parents spends more on validation.
- On an existing project, untested code documented as complete is reported as a discrepancy.
- A gate must actually run and block.
- A deep plan carries many levels of gates. Whether that is too much is open.
