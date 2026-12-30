# Decision 0017: Limited autonomy, a concurrency setting, and a settings screen

**Status:** Accepted

**Amends:** [0003](0003-graph-is-the-only-surface.md) (settings holds configuration only)

**Superseded by:** [0067](0067-every-agent-is-an-addressable-session.md) (in part: the concurrency numbers), [0080](0080-kgraf-does-not-limit-spend.md) (in part: spending caps)

**Related:** [0008](0008-cost-position.md), [0014](0014-work-node-hierarchy-and-execution-control.md), [0016](0016-scheduler-scope-is-the-whole-work-graph.md), [0096](0096-the-round-budget-is-a-progress-checkpoint.md)

## In short

Once you press play, kGraf works on its own, within limits that it checks before starting anything. You set how much runs at once, and a few other run limits, in Settings.

## Context

Very many tasks can be ready at once ([0016](0016-scheduler-scope-is-the-whole-work-graph.md)) and agents can start agents, so without a limit the number of agents could explode. Too many at once is hard to watch and burns tokens; too few gets little done. The right number is yours to judge. A limit enforced after the cost is spent is no limit.

## Decision

**Concurrency.** One parallelism setting with a maximum computed from your machine and your providers ([0067](0067-every-agent-is-an-addressable-session.md)). Subagents count against it. A start that would exceed it is **refused before it starts**, and shown as a distinct waiting state. Lowering it never kills a running agent.

**No spending limit.** kGraf tracks cost but does not stop on it ([0080](0080-kgraf-does-not-limit-spend.md)).

**Settings** holds configuration only, never work state.

**Run limits** are user settings, shown under Settings > Runs and shared with the command line. They live in your `settings.toml`, which a worker cannot write.

| Key | Range | Default |
|---|---|---|
| `rounds_per_worker` | 4 to 200 | 30 orchestrated, 12 for `kgraf worker` |
| `max_checkpoints` | 1 to 50 | 10 |
| `worker_max_tokens` | 1,024 to 131,072 | 16,384 |
| `planner_max_tokens` | 4,096 to 131,072 | 32,768 |
| `context_window` | 8,192 to 1,000,000 | 128,000 |
| `answer_wait_secs` | 30 to 1,800 | computed from the model's recent latency |

- A **worker** is a model agent that does one task. The **orchestrator** is the agent that plans; `planner_max_tokens` limits its answers.
- A **round** is one model turn. `rounds_per_worker` is the size of one block of rounds; a worker making measured progress may be given up to `max_checkpoints` blocks ([0096](0096-the-round-budget-is-a-progress-checkpoint.md)). 1 means a fixed limit.
- Order: command flag (or `.kgraf/run.json`), then your setting, then the default. A value out of range is an error.
- An output limit above what a model supports is lowered for the run and reported.
- A change applies to runs started afterward.
- `warn_rule_conflicts` (off by default) is one on or off setting here ([0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md)).

**Holding when workers are full.** A new task sometimes waits (is held). This happens while at least one worker is running and all running workers are nearly full. Full means 90 percent or more of the conversation size at which a worker must stop. A full worker hands its remaining work back to the orchestrator (a **handback**), and that needs a free slot. The hold lasts at most 30 seconds, then stays open until the condition clears. Work already waiting on held work (split remainders, merge-conflict and check fixes) is never held. The **trace** (the run's log) records it.

## Why

A check before starting is the only kind that is a limit. A user setting beats a fixed constant, since the right value depends on the project, models and your tolerance.

## Options rejected

- Approving each split: constant interruptions.
- No limit on autonomy.
- A fixed built-in number.

## Consequences and limits

- The limits are tested by trying to exceed them, not by reading the setting back.
- Settings must never grow a status view or history.
