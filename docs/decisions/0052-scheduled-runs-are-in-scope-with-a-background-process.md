# Decision 0052: Scheduled runs are in scope, and the app may run in the background

**Status:** Accepted
**Related:** [decision 0014](0014-work-node-hierarchy-and-execution-control.md), [decision 0017](0017-concurrency-limits-and-settings.md), [decision 0080](0080-kgraf-does-not-limit-spend.md)

## In short

A scheduled run is a run of kGraf's **orchestrator** (the agent that plans and directs) that the clock starts instead of you. It is attached to a piece of work on the graph. So that schedules can fire, the desktop app can stay in the system tray after you close its window.

## Context

Some work should recur, or run at a set time. That needs a process that is still running at that time, and it needs a place to show schedule state that is not a second job list.

## Decision

1. **Two kinds of schedule.** Recurring, on a standard calendar recurrence rule, and one-shot, at a stated instant. From a terminal: `kgraf schedule add|list|remove|enable|run-now`.
2. **Background running.** The app may keep a visible background process with a tray icon. A setting turns background running off, which suspends every schedule.
3. **A schedule belongs to a work node.** It is not a separate list of jobs. The settings screen holds only the global switch and default limits.
4. **A due run is marked as taken** in local storage, in one step, before it starts. So a crash between claim and run does not fire the same occurrence twice.
5. **Readiness before capacity.** A due run first checks credentials, MCP servers and tool discovery. Only then does it take write leases (the right to edit named files) or a concurrency slot.
6. **Failures are handled by kind.** A missing credential, missing configuration or revoked permission disables the schedule and says why. A temporary outage counts toward a consecutive-failure threshold. An unreachable credential store is never taken as proof that the credential is missing.
7. **Unknown time zones are refused** when the schedule is created. kGraf does not fall back to local time.
8. **Working out the next run time has a time limit**, because a badly formed rule can be expensive to expand.
9. **Every run is recorded** with its outcome on the work node. `schedule list` shows run counts and total spend.
10. **`run-now` counts as a run of the schedule.** It is listed and its spend is included. A run with no recorded outcome is counted separately, never as done. Its outcome does not move the consecutive-failure count, because you started it and saw the result. `schedule remove` clears these records, so a schedule added again under the same ID starts empty.
11. **No spend cap.** A scheduled run has no budget limit, like any other run ([decision 0080](0080-kgraf-does-not-limit-spend.md)).

## Consequences and limits

- The desktop app has a tray icon and a background mode.
- A schedule makes starting a run free of effort, which tends to increase how often it happens. That is why run counts and total spend are reported, not only single outcomes.
