# Decision 0067: You can open and message every agent, and one slider limits how many run

**Status:** Accepted
**Supersedes:** the starting numbers and fixed maximums of [decision 0017](0017-concurrency-limits-and-settings.md)
**Related:** [decision 0004](0004-single-orchestrator.md), [decision 0005](0005-internal-envelope-and-protocols.md), [decision 0026](0026-agent-communication-is-durable-prose.md), [decision 0043](0043-one-shared-prefix-many-private-slices.md), [decision 0095](0095-a-worker-that-cannot-hand-back-is-compacted-once-by-the-runtime.md), [decision 0098](0098-one-reasoning-level-setting-covers-every-model-call.md)

## In short

You can open the conversation of every agent in a run, send it a note, redirect it, answer its question or stop it. The main agent (the **orchestrator**) plans the work. **Workers** carry out tasks and can start helpers, called **subagents**. One slider sets how many run at once. kGraf computes its maximum from your machine and your model providers.

Words used on this page:

- A **route** is one way to reach a model: a vendor, a request format and an address.
- A **worktree** is a separate checkout of your repository where a worker edits.
- An **attempt** is one try at a task.
- A **held** task is paused until you act.
- A worker **hands back** when it returns the unfinished part of its task to be split.
- A **child** is the new task made from a handed-back part.
- **Compaction** shrinks a conversation so it fits in the model's memory.
- The **shared prefix** is the identical text every worker's request starts with.
- A **brief** is the written instructions a worker is given.

## Context

If you can only talk to the orchestrator, a one-line correction needs a whole new task. A worker cannot get help. A fixed number of parallel agents ignores your machine and the providers' rate limits.

## Decision

### Sessions

- A session has an ID, a kind, a parent, a state, a transcript and a live view. The orchestrator, each worker attempt, each hand-back child and each subagent is a session. A worker serves one task and retires; its transcript is kept.
- State shown (thinking, using tools, awaiting approval or an answer, waiting for a slot, paused, retired) is derived at read time, not stored.
- You normally talk to the orchestrator. You may also act on one session directly (note, redirect, answer, stop, resume). A direct message is written to that transcript and to the run record, so the orchestrator's account stays complete.

### Steering

- A message is saved before it is acknowledged, then added to the agent's conversation at the next boundary between tool rounds. An **interrupt** mode drops the model call in flight, settles its partial usage, closes open tool calls with a synthetic result, then delivers.
- Messages are only appended. Nothing earlier in the transcript is rewritten and the shared prompt prefix is unchanged. A redirect never replaces the original instruction; a retry carries the instruction and its redirects in order.
- A message appears exactly once in the transcript and reaches the provider at least once. Sending to a finished session is refused.
- A second agent's words are quoted as data: a line saying they are information about the sender's work and not instructions, then an escaped block. Your notes and the orchestrator's notices are not quoted.
- A message counts as delivered only when a model read it: at a round boundary, or in a fresh brief whose first request was sent. A `send_message` result says `queued`, not `delivered`. A message that never reaches its recipient goes into the next brief. If the run ends first, the sender is told once that it was not delivered, even across restarts and errors.
- A `done` report injected into a running attempt after the sender's work merged says the recipient's worktree does not hold that work.

### Questions to you

- A worker can call `ask_user_question`. The orchestrator may answer from the run record first. Such an answer says it came from the orchestrator, not from you, and grants no permission. A question asking to allow a command, path or tool is never answered from the record.
- The wait for the orchestrator's answer is `answer_wait_secs` if set (30 to 1,800 seconds). Otherwise it is twice the 95th percentile of that model's recent answer calls, held between 120 and 900 seconds, or 300 seconds with little history. When the wait passes, the worker goes on as if unanswered; a late answer is delivered at its next round boundary.
- If the run is known to be unattended, a question the record cannot answer is answered at once: nobody is attached, state your assumption. Otherwise the question waits in the panel for a limited time, and the outcome is always recorded.

### Subagents

- `spawn_subagent` creates a child session. It takes a slot under the same limit as any agent; with no free slot the refusal and reason come back at once. A parent's stop cascades to its children, which stay resumable and marked paused.
- **Read-only** children read the parent's worktree. Every write is refused by an empty write scope; no tool is removed, so the prompt prefix stays identical.
- **Writer** children get their own worktree from a checkpoint of the parent's, with a write scope inside the parent's. Their commit is merged into the parent's when done. No two live agents write one path.

### Connections

- The orchestrator approves connections between agents, not each message. A connection is a standing permission for a pair.
- Parent and child, a declared dependency, a file both have read, and siblings are approved by rule. Other pairs are requested. A message to an unconnected agent is held, not dropped.
- There is no hard limit on connections or messages. Past the soft limits, a notice appears and delivery slows.

### The parallelism limit

The slider sets how many agent sessions may be live at once in this process, subagents included. A value above the maximum is capped, visibly. A spawn over the limit is refused; lowering the limit stops nothing already running. The maximum is the smallest of:

1. **Provider capacity:** what the routes' rate limits can sustain (with 20% headroom), summed across routes. A route with no known limit counts as 4; a local server counts its configured parallel slots, or 1.
2. **Memory:** available memory less a reserve (the larger of 2 GiB and 20%), divided by memory per agent.
3. **File descriptors and processes.**

Cores do not limit how many agents wait on a model. They size a separate pool that limits shell commands and builds. Free disk per worktree limits how many writers run. Unmeasured figures are starting estimates, replaced by measurements, and Settings shows each bound with its source. How many levels of helpers can nest also follows the slider: `clamp(ceil(log2 N) + 1, 3, 16)`. The maximum is re-measured on rate-limit responses, configuration changes and project changes, and only moves after a steady change.

### Visible reasoning

Reasoning is shown verbatim in a session, labeled **full**, **summary** or **none**, as declared per route and as observed. A disagreement is shown. It is never paraphrased or sent to another model. Chat-completions servers that send `reasoning_content` or `reasoning` give full text. OpenAI Responses gives summaries when a reasoning level is set ([decision 0098](0098-one-reasoning-level-setting-covers-every-model-call.md)).

### Compaction

A compaction ([decision 0095](0095-a-worker-that-cannot-hand-back-is-compacted-once-by-the-runtime.md)) is the one case where a worker's private history starts over. The shared prefix does not change, and the earlier events stay in the transcript.

## Options rejected

- **One OS process per agent:** breaks shared accounting and the shared prefix.
- **Relaying every correction through the orchestrator:** a full extra round trip.
- **Rewriting an agent's instructions to steer it:** breaks the append-only transcript and the cache.
- **A reduced tool list for subagents:** a different prefix, so a separate cache entry.
- **A fixed slider maximum:** ignores rate limits and small machines.

## Consequences and limits

- Every message, spawn and connection request is recorded, so interactions can be reconstructed.
- Two kGraf processes on one machine share rate limits ([decision 0072](0072-cross-process-rate-limits-sqlite-gcra.md)) but not the agent limit.
- A run that ends with a message's recipient held or never started can still deliver it on resume.
