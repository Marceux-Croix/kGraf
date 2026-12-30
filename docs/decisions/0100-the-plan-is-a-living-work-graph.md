# Decision 0100: The plan stays open, and you can change it while work goes on

**Status:** Built. The design may still change.
**Related:** [decision 0014](0014-work-node-hierarchy-and-execution-control.md), [decision 0027](0027-contracts-are-amended-or-superseded.md), [decision 0043](0043-one-shared-prefix-many-private-slices.md), [decision 0056](0056-long-running-tasks-resume-from-a-run-state-record.md), [decision 0067](0067-every-agent-is-an-addressable-session.md), [decision 0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md)

## In short

A run stays open after its planned work is done. You change your request, and kGraf plans only the difference, on top of work already checked. Checked work collects on a separate git branch, `kgraf/<run>`. It reaches your branch only when you **land** it (merge it into your branch). The plan is shown on the graph as a list of tasks, each called a **contract**.

Words used on this page:

- The **orchestrator** is the agent that plans your request and directs the others.
- A **worker** is an agent that carries out one task.
- A **route** is one way to reach a model: a vendor, a request format and an address.
- A **gate** is a step that runs your tests on merged work.
- A **held** task is paused until you act.
- **Triage** is the quick sorting of a request: one task, or a full plan.
- An **interface** is the agreement on code that one task builds and another uses.
- A **stub** is placeholder code that declares a function without implementing it.
- To **dispatch** a task is to start a worker on it.

## Context

When a run was a batch job, any change paid for full planning again. A note could not alter the plan. New runs did not build on the last run's work. In recorded runs a full plan took a median of 13 s on a hosted model. On a local 35B model the median was 110 s (90th percentile 244 s).

## Decision

### The session

One run record holds the plan, branch, cost and resume state. There is no separate session object. Every run's contracts are mirrored as work nodes in the graph, with their history and no stored status.

### Speed

kGraf cannot make a model faster. It keeps its own overhead small and never puts a model call in front of work that does not need it. Targets for kGraf's own overhead (50th and 90th percentile):

| Step | p50 / p90 |
|---|---|
| A typed line is acknowledged | 50 ms / 150 ms |
| A change becomes the applied plan | 0.5 s / 1 s |
| A small request reaches its worker | 1.5 s / 3 s |
| A landing | 1 s / 3 s |

These are targets, not guarantees. Each interaction records where its time went, and `/status` shows it. Model time depends on your routes. Calls you are waiting on get a reserved place in the shared rate limiter. A local server with several slots can favor them over new worker rounds.

### Changes

- You type a change, or use `--change` or `--edit` with `kgraf orchestrate`. Your input is saved and acknowledged at once, even while other work runs. A model answer you paid for is saved before it is applied, so a crash does not repeat the call.
- One small call to the orchestrator answers with contracts to add, change or remove, or "no change", or "plan everything again" (only if you confirm).
- kGraf, not the model, decides whether a contract is **amended** (text only added to it) or **superseded** (replaced, for any other change). A change to verified work becomes a follow-up. Removing verified work is refused.
- A change applies whole or not at all. If it conflicts with what happened meanwhile, kGraf asks once more.
- A queued contract is rewritten. A running one is redirected (amended) or restarted (superseded). A removed one is canceled.
- Whether a change asks first follows the permission mode: 
  - Manual always asks.
  - Accept edits asks when unstarted work is reshaped or work is thrown away.
  - Auto asks only when work is thrown away.
  - Orchestrator decides applies the change, but refuses to drop verified work with no replacement.
  - Bypass applies the change.
- Lines that are unclear (both question and change cues, very short, and so on) are confirmed with one click.

### Small requests

A rule with no model call sorts a request as small, large or unclear (`--plan auto`). A small one becomes a single contract, with the whole test suite run in the background. An unclear one gets one short sorting call (called triage). Its worker may start while that call runs (early start), and merges only after the answer. A fresh plan can also start its first independent contract while still being written.

### Talking to a node

Select a node, or use `/to <contract> <text>`. A running worker gets it at its next boundary or at once; a queued contract gets the text added; a verified one gets a follow-up. A change that reaches outside the contract's files is settled by one background re-plan, and a conflicting one is refused.

`/edit` reopens an earlier instruction and applies your edit as one change; `/edit --new` does it in a new copy.

### Landing

- `/land`, the plan's top node on the graph, or `kgraf land`. By default the newest commit that passed the final gate (the tests for the whole plan) lands. A commit holding a placeholder whose implementation is not verified never lands.
- Every landing is one merge commit under your name. Your checkout only fast-forwards to it, so you are never left mid-merge; git refuses to overwrite a dirty file. No `pre-commit` or `commit-msg` hook runs; `post-merge` does.
- An ungated commit lands only after a loud warning and your yes, labeled `UNTESTED`, never unattended. kGraf never rebases, forces or pushes.
- kGraf never lands without a yes. It suggests landing at a stopping point, when your branch moved, or when you close. It also does so when a new change would add to the unlanded work. After "Not now" it waits for new verified work and 15 minutes.

### Other rules

- Some steps form a straight chain. They stay separate tasks when each is large enough and the interface checks can use the first step's placeholder. Otherwise kGraf combines them, and records that once.
- Calls to the orchestrator begin with identical text, so providers can cache the plan.

## Why

Asking the plan to change costs one small call. The plan stays where you look: the graph.

## Options rejected

- A separate session object.
- Batch runs that only plan faster.
- Plan edits as agent tool calls.
- A plan document to edit.
- Fixed time budgets.
- Pausing all workers while re-planning.
- Letting the model say whether a task is amended or superseded.
- Automatic or fast-forward landing.

## Consequences and limits

- Cheap changes may invite more of them, so changes per session, early-start waste and interrupted rounds are reported.
- Closed contracts from older records have no recorded dependencies, so staleness shows as unknown.
- A small request with no independent check for its work is reported unverified.
