# Decision 0057: A full conversation is trimmed, not rewritten, and runs re-read your instruction

**Status:** Accepted
**Related:** [decision 0043](0043-one-shared-prefix-many-private-slices.md), [decision 0056](0056-long-running-tasks-resume-from-a-run-state-record.md), [decision 0095](0095-a-worker-that-cannot-hand-back-is-compacted-once-by-the-runtime.md)

## In short

A model can only hold so much text at once (its context window). When a conversation grows too long, kGraf hides or drops old tool output. It does not ask a model to summarize it, because summaries lose facts. Runs also re-read your original instruction, word for word, at intervals. A worker (an agent doing one task) that fills up passes the rest of its task back to be split.

Words used on this page:

- A **worker** is an agent that carries out one task.
- **Compaction** shrinks a conversation so it fits in the model's memory.
- The **trace** is the recorded log of what a run did.
- To **dispatch** a task is to start a worker on it.
- The **verifier** is the part of kGraf that checks a worker's result before merging it.
- The **effective window** is how much text kGraf lets one conversation hold.

## Context

Repeated summaries lose information, and a summary of a summary compounds errors. A long run also drifts from what you asked for.

## Decision

### Method

- Old tool outputs are masked and content is truncated or dropped. A model never paraphrases it. Every pass works from the original content.
- Diffs, test results and file paths are re-read from the graph or from git when needed, not carried as prose.
- The original instruction is pinned verbatim for the whole run.
- A worker masks old tool outputs as it goes, keeping only the most recent few.

### The one exception

Sometimes a worker cannot hand back, for example at the limit on how deep tasks can be split. kGraf then replaces its old conversation with a model-written summary. The full history stays searchable ([decision 0095](0095-a-worker-that-cannot-hand-back-is-compacted-once-by-the-runtime.md)). This also applies when you ask for `/compact` on a worker.

### Re-grounding

On every resume, and at fixed intervals during a run, the orchestrator re-reads your instruction word for word. It records whether the next task it plans to start still serves that instruction. The run-state record's claims of progress are checked by an independent verifier.

### Thresholds

The **effective window** is the smaller of the model's window and a ceiling (100,000 tokens by default). The other values are percentages of it.

| Setting | Value |
|---|---|
| Compaction point | 80% by default; accepted range 5% to 95% |
| Compact down to | half the compaction point (40% by default) |
| Worker plan target | half the compaction point (40,000 tokens by default) |
| Worker stop point | the compaction point; the worker hands back what remains |

- A worker that reaches its stop point was sized wrong. It stops at the next clean point and returns what is done, what remains and which files are affected. The orchestrator splits the rest, and the miss is recorded.
- A split is made only when a child task could fit the plan target. If the fixed part of a task alone is too large, the task is dispatched unsplit and the trace says why.
- The pinned floor (system prompt, tool definitions, shared context, instruction) must be below the compact-down-to size. Otherwise compaction cannot free room, and kGraf reports an error.
- A task may be given parts of the graph. kGraf finds them again by name when the task starts, because an earlier task may have changed them.

### Your control

A setting moves the compaction point. Values out of range are errors, including in a config file; they are never clamped. The default is labeled unmeasured until there is data. The desktop app computes a recommended value from stored runs, once a model has at least 20 finished workers. It takes the highest point, in steps of 5%, up to which 90% or more of workers completed. At least 10 workers must count toward it. A setting you have not moved follows the recommendation; a moved one stays, with a control to return. `/compact` also compacts on demand, the orchestrator or a selected worker.

## Why

- Masking matched model summarization on a standard coding benchmark at about half the processing cost ([arXiv:2508.21433](https://arxiv.org/abs/2508.21433)).
- Never rephrasing or re-compacting keeps context faithful to the source ([arXiv:2609.26779](https://arxiv.org/abs/2609.26779)). The same work kept task performance with bounded contexts of 16,000 to 32,000 tokens for two models, so a single-issue task fits in 40,000.
- Quality falls with the absolute number of tokens, not the fraction of the window, which is why there is a ceiling. One benchmark found that 2024 frontier models stayed usable up to 64,000 tokens or less, against 128,000 to 200,000 claimed. Another found 11 of 13 models at half their short-context score by 32,000.
- Drift is inherited from earlier steps more than caused by pressure ([arXiv:2603.03258](https://arxiv.org/abs/2603.03258)), so resume is the moment to re-ground. Repeating the instruction reduces drift ([arXiv:2402.10962](https://arxiv.org/abs/2402.10962)), and verifier-backed state tracking lifts long-task success ([arXiv:2605.23574](https://arxiv.org/abs/2605.23574)).

## Options rejected

- **Model summarization as the method:** more cost and compounding loss.
- **A separate monitor model for drift:** proposed in the literature, not measured here.
- **A learned compaction policy:** needs training, with no baseline showing an advantage.

## Consequences and limits

The right ceiling for current frontier models, and how much information masking loses per cycle, are not known. They are to be measured from real use.
