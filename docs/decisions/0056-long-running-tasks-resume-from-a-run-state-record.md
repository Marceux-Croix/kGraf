# Decision 0056: A long run saves its state and can resume; the graph is its memory

**Status:** Accepted
**Related:** [decision 0028](0028-no-pruning.md), [decision 0043](0043-one-shared-prefix-many-private-slices.md), [decision 0057](0057-compaction-never-rewrites-and-runs-re-ground-on-the-original-instruction.md), [decision 0067](0067-every-agent-is-an-addressable-session.md)

## In short

A run (your request and all the work done for it) can last hours or days. kGraf saves what is still open and what has been checked. A run that crashed or was stopped then continues instead of planning again. There is no separate memory system. The record of the project is the graph: a picture, stored on your machine, of your code, tasks and conversations.

Words used on this page:

- The **orchestrator** is the agent that plans your request and directs the others.
- A **worker** is an agent that carries out one task.
- A **contract** is one task of the plan, with the files it may write and its check.
- A **gate** is a step that runs your tests on merged work.
- A **lease** is a lock that lets one worker at a time write a file.
- A **worktree** is a separate checkout of your repository where a worker edits.
- An **attempt** is one try at a task.
- A **held** task is paused until you act.
- The **run branch** (or integration branch) is the git branch where a run's finished work collects.
- To **dispatch** a task is to start a worker on it.
- A **subagent** is a helper that a worker starts.

## Context

A long run has to survive a crash or a stop. Model quality falls well below a model's nominal context limit. A model can also repeat the same call forever.

## Decision

1. **Run-state record.** The graph store holds open contracts, admitted write leases (the right to edit named files), the last verified commit and the next dispatch. On restart it is read before anything is re-planned.
2. **Capped private context.** A worker's own context is capped and reset by compaction ([decision 0057](0057-compaction-never-rewrites-and-runs-re-ground-on-the-original-instruction.md)).
3. **Stall detection.** The agent loop detects repeated identical tool calls within a worker's budget.
4. **The graph is the memory.** No vector store and no summary memory. Conversations and decisions are durable graph nodes that are never pruned, and retrieval follows the graph's structure.

### Stopping a run

- The first Ctrl-C or SIGTERM sends the same stop the app's stop button sends: no new dispatch, every worker cancelled, the orchestrator's call ended. A dropped call is recorded as unreconciled, meaning it may have been billed. A canceled worker call is recorded as canceled. None stays in flight.
- The report shows status `Stopped`, one line per worktree left, and the exit code is 128 plus the signal number. `schedule run-now` records the run as failed.
- The stop is bounded at 30 seconds. At the bound, or on a second interrupt, the process prints `cut short` and exits; startup cleanup handles what is left. Windows uses Ctrl-C.
- Every subagent of a stopped parent stays resumable and paused, and `--resume` continues it when its parent is dispatched again ([decision 0067](0067-every-agent-is-an-addressable-session.md)).

### What a run that did not complete reports

One `unfinished <id>: <state>` line appears for each open contract (task) that is not held (paused for you). One also appears for each unfinished gate (a check over several tasks): not passed, waived or held. It says whether the work never started, was waiting, was cut off mid-attempt with nothing merged, or failed.

### Paid rounds are stored before the next request

Before each model request, including a compaction summary request, the worker waits until every earlier event is written to its transcript. A killed process therefore repeats at most the one request in flight. The cost is one channel round trip per request plus the write time.

### Failure injection

Every step that saves state is a named failpoint, a place where a test can force a crash. These include the run record, the resume marker, each landing step and the merge that moves the run branch. Tests arm one, reopen what is on disk and resume, and check that nothing saved is lost and nothing lands twice. Release builds compile the failpoints out. Fixed-action tests also pin how many provider calls and graph reads three actions make.

## Why

A published pattern for long-running agents pairs a progress record with a git checkpoint. A separate memory system would duplicate what the graph already holds, and the reported gains of such systems are mostly single-paper, self-reported results.

## Options rejected

- **A separate memory system.**
- **A workflow engine with a server.** It needs a standalone server process, and one candidate has a source-available license that does not qualify.
- **Resume from a worker's transcript alone.** It covers one worker, not the plan; it remains the mechanism for an individual worker.

## Consequences and limits

kGraf makes no claim that any of this saves tokens. If structural retrieval is shown to miss information in long runs that a semantic memory would find, the memory choice is reopened.
