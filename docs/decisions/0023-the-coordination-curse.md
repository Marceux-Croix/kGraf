# Decision 0023: Preventing collisions does not by itself make concurrent agents work

**Status:** Accepted
**Related:** [0009](0009-disjoint-state-write-discipline.md),
[0012](0012-heterogeneous-specialization-primary.md),
[0022](0022-stop-predicting-lock-at-runtime.md),
[0024](0024-the-orchestrator-is-the-hypothesis.md) (the test design)

## In short

Stopping two agents (model workers) from overwriting each other does not make them succeed together. Published tests show pairs of agents doing worse than one agent. So kGraf keeps running agents side by side only if it can measure a benefit on real tasks.

## Context

A benchmark of over 600 two-feature coding tasks across 12 libraries and 4 languages reported:

| Result | Value |
| --- | --- |
| Two cooperating agents, frontier models | 25% success |
| One agent doing both features | about 50% |
| Success at 2 / 3 / 4 agents | 68.6% / 46.5% / 30.0% |
| Failure causes | expectation 42%, commitment 32%, communication 26% |
| Adding a communication channel | fewer merge conflicts, no significant change in success |

"Expectation" means misjudging what a peer will deliver; "commitment" means not delivering what was
promised.

A related correction: in one study of 1,694 merges, a change that merged without textual conflict
failed to build or test 9.3 percent of the time (133 of 1,428). That is one third of all conflicts.
The often-quoted "one in three clean merges" is wrong.

## Decision

- Concurrency must earn its place by measured task success, against a single agent doing the same
  work ([0024](0024-the-orchestrator-is-the-hypothesis.md)). If the single agent wins, run
  specialists one after another.
- The main design target is expectation and commitment. These are about the task instructions and agreements between workers, not locking.
- The number of agents is not raised by default. Limits sit at the low end.

## Why

The collision mechanisms of [0022](0022-stop-predicting-lock-at-runtime.md) still do what they were
measured to do, but collisions turned out not to be the main obstacle.

## Consequences and limits

- This rests on one paper from one team that was not peer reviewed. Its tasks were also built to conflict (77.3 percent
  of task pools had conflicting reference solutions). Other measurements point the same way. No study
  found shows that concurrent multi-agent coding works.
- kGraf does not claim that running more agents helps.
