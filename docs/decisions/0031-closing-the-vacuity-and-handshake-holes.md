# Decision 0031: An agreement's test must be able to fail and to pass, and each worker writes what it expects of the other

**Status:** Accepted
**Related:** [0023](0023-the-coordination-curse.md),
[0026](0026-agent-communication-is-durable-prose.md),
[0029](0029-agents-may-challenge-a-contract.md),
[0030](0030-mechanical-classification-and-early-detection.md),
[0078](0078-handshake-mismatch-diagnosis-and-the-checks-default.md)

## In short

Two of the checks in [0030](0030-mechanical-classification-and-early-detection.md) need care. One asks whether the test for an agreement between two tasks can tell a wrong implementation from a right one. The other asks each **worker** (model agent) to write down what it expects of the other, then compares the two. Together they catch mismatched expectations before any work starts.

## Context

An **interface** is the written agreement between two tasks: what one gives and the other uses. The first check is called the **vacuity check** (can the test fail at all?), and the second the **handshake**. The **orchestrator** is the agent that plans the work and writes the interfaces. A **contract** is one task of the plan.

A test that fails only because nothing compiles proves nothing, and a test nothing can satisfy makes
two workers look bad when the interface is at fault. And the most common multi-agent failure is one
worker assuming the other will deliver something it does not, which is never written down.

## Decision

### Vacuity check

- It runs against the **stub** (placeholder code that compiles), not against nothing, so a failure is
  a test failure.
- It is two-sided: the test must fail against the stub and pass against a correct **reference**.
- Python checks run with the tree root first on `PYTHONPATH`, so a test can import a package at the
  root.

### Handshake

Each party states, in prose that names the interface's symbols:

1. what it will provide;
2. what it assumes the other will provide;
3. what it assumes will not change;
4. which paths it will write.

A party restates in its own words instead of confirming, and the orchestrator compares the two
statements. Agents do not check their own agreement.

### When a check fails

- A failing mechanical check (compile, vacuity) goes back to the orchestrator before any work starts. A **held** plan (one kept from starting) is planned again once, with ids of its own. Each re-planned contract's instructions carry only the failures that concern it.
- A check may still hold contracts after that re-plan. Or no re-plan may be possible (the planning time budget, work already started). Then its checks are dropped with a notice and the contracts run. The
  edges are counted as not run.
- A failed handshake is dropped at once, without planning again. A mismatch is usually wording, and
  re-planning costs minutes with no reason to expect agreement.
- A plan you approved, or interfaces you supplied, are never re-planned or dropped.

## Why

- Running the test against the stub closes the compile-error hole at no cost.
- A check run before work starts judges the plan, not the work. Ending a run on it gave runs with no work done
  after many minutes of planning.
- Restating, not confirming, avoids an agent agreeing to whatever it is shown.

## Options rejected

- **Vacuity check against nothing.** A test that fails only because nothing compiles would pass the check.
- **One-sided check.** An unsatisfiable test gets through.
- **Handshake that restates your own instructions.** The orchestrator already wrote it.
- **A structured handshake format, or parties confirming each other.** Prose with named symbols can
  be compared and read; confirmation is an echo.

## Consequences and limits

- A reference implementation is needed, which costs more for large interfaces.
- A handshake may be unable to answer item 3: knowing what you depend on is hard.
- A handshake mismatch is detected, but whether handshakes recover much of the lost performance is
  not established.
- The orchestrator compares named symbols and paths. A behavior assumption with no symbol is missed.
