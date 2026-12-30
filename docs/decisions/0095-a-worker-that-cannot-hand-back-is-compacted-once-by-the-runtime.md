# Decision 0095: A full worker that cannot split its task gets its conversation summarized

**Status:** Accepted
**Related:** [decision 0043](0043-one-shared-prefix-many-private-slices.md), [decision 0057](0057-compaction-never-rewrites-and-runs-re-ground-on-the-original-instruction.md), [decision 0067](0067-every-agent-is-an-addressable-session.md), [decision 0071](0071-transcript-secret-scrubbing.md), [decision 0096](0096-the-round-budget-is-a-progress-checkpoint.md)

## In short

A model can only hold so much text at once (its context window). A **worker** (an agent doing one task) that fills up normally passes the rest of its task back to be split into smaller tasks. When that is impossible, kGraf replaces the old conversation with a short summary so the worker can go on. The full history is kept, and the worker can search it.

Words used on this page:

- A **route** is one way to reach a model: a vendor, a request format and an address.
- A **slice** is a part of the code graph given to a task.
- The **ledger** is kGraf's local record of every model call and its cost.
- A **held** task is paused until you act.
- A **child** is the new task made from a handed-back part.
- The **trace** is the recorded log of what a run did.
- The **shared prefix** is the identical text every worker's request starts with.
- A **subagent** is a helper that a worker starts.
- The **effective window** is how much text kGraf lets one conversation hold.
- A **checkpoint** is the progress test between blocks of model turns.

## Context

A child can hand back again, but only so many times in a row. A worker with one piece of work that could not be split kept overflowing. It reached that limit, and its task was paused. A long run should carry on with less instead of stopping, and lose nothing.

## Decision

### When

- The **stop point** is the compaction point (80% of the effective window by default). There a worker hands back: it passes the rest of its task to a new "child" task. Sometimes kGraf cannot make that child. This happens when there were already too many hand-backs in a row, when the child's task text is too long, or when its ID is already used. It also happens when the child would not fit in the size a worker is planned for (the plan target, 40,000 tokens by default). Then the worker compacts instead.
- A worker that has written nothing compacts rather than handing back, since a child would get the same whole task. After that it continues while under the window.
- A user's `/compact <worker>` uses the same mechanism at the worker's next boundary, before any other compaction. `/compact` with no target is refused.
- The model never triggers a compaction and its cooperation is not needed.

### Compacting again

A worker that compacted because it could not hand back may compact again. All of these must hold, checked in order:

1. The context right after the last compaction is below the stop point.
2. The rounds since then show measured progress ([decision 0096](0096-the-round-budget-is-a-progress-checkpoint.md)).
3. It has compacted fewer times than the limit on round blocks (default 10).

Otherwise it hands back and the reason is stated.

### The summary

- One call on the worker's own route, recorded in the ledger, asks for `goal`, `decisions`, `files_touched`, `open_items`, `constraints`. A constraint is kept only if the instruction states it word for word.
- If the call fails or the reply is malformed, kGraf builds the summary from what it observed, and says so. kGraf always fills gaps in a model summary (goal, changed files, unwritten paths) from its own state.
- Later summaries keep earlier decisions and constraints word for word, so no summary of a summary replaces them.
- The next request is the original instruction and slices, verbatim, then a notice and the summary. The shared prefix is unchanged.
- The notice is built by the loop alone; model text cannot create, change or suppress it. It is recorded in the result, the run record and the trace.
- Compaction clears state about the replaced context (repeat counts, one-time notices) and keeps state about the work (writes, changed files, budgets, refusals).

### Nothing is lost

The transcript file is append-only, so everything before the compaction stays. Every worker has `recall_history`, which searches and reads that worker's own earlier entries (secrets scrubbed, at most 8,000 characters per result).

### Related limits

- A child task is sized to fit under the stop point. It gets the original instruction once, plus as many parts of the graph as fit. If even the instruction cannot fit, no child is made.
- The context measure counts what the next request will carry. Reasoning counts only on routes that send it back.

## Options rejected

- Compacting every worker instead of handing back: a fresh worker with a full window is better when the task can split.
- Letting the model decide: it could skip the notice.
- Only hiding old tool output: that has already happened by then.
- Leaving the recall tool out until needed: the start of the prompt would differ. No existing open-source summarizer quotes the instruction word for word, keeps the history searchable and records its calls in the ledger.

## Consequences and limits

- Summaries can lose facts that recall may not recover.
- Recorded runs will show whether compacted workers finish less often than handed-back ones. Their context sizes are left out of the compaction recommendation.
- Subagents hand back to their parent, and `kgraf worker` keeps hand-back only.
