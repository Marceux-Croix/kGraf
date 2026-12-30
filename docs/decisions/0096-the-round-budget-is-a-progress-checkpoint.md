# Decision 0096: A worker gets more model turns only while it makes progress

**Status:** Accepted
**Related:** [decision 0056](0056-long-running-tasks-resume-from-a-run-state-record.md), [decision 0057](0057-compaction-never-rewrites-and-runs-re-ground-on-the-original-instruction.md), [decision 0095](0095-a-worker-that-cannot-hand-back-is-compacted-once-by-the-runtime.md), [decision 0098](0098-one-reasoning-level-setting-covers-every-model-call.md)

## In short

A **round** is one model turn. A **worker** (an agent doing one task) gets rounds in blocks: 30 in a planned run, 12 with `kgraf worker`. Near the end of a block, kGraf checks files and test results for real progress before it grants another. A stuck worker is stopped early.

Words used on this page:

- A **route** is one way to reach a model: a vendor, a request format and an address.
- A **worktree** is a separate checkout of your repository where a worker edits.
- An **attempt** is one try at a task.
- A **held** task is paused until you act.
- A worker **hands back** when it returns the unfinished part of its task to be split.
- **Compaction** shrinks a conversation so it fits in the model's memory.

## Context

A fixed limit failed long tasks that were going well and treated them like workers stuck on the same failing patch.

## Decision

### The checkpoint

It happens three rounds before the block ends (and every block after). Progress is measured from the worktree and command output, never from what the model says:

- **Net file change** (content hashes; a file written and put back is no change), or
- **Checks improving.** Test or build output is scored:
  - pass and fail counts for Cargo, pytest, unittest, Node, jest, vitest, Go, Maven, Gradle, `dotnet test`, RSpec, Minitest and PHPUnit
  - error counts for Cargo, `tsc`, gcc, clang, javac, Go and MSBuild
  - otherwise, the exit status
- **And no sign of flailing.** Any one of these stops the progress from counting. The same non-command tool error 3 times. Mostly failed writes (a failure fixed by a later write does not count). Writes all reverted. One identical call with an identical result 3 times.

Generated files from builds and installs are not counted. In the first block, a changed file counts only if it still differs from its content at the midpoint. If every test or build command ended failing and none improved, file changes alone do not count.

| Measured | Verdict |
|---|---|
| progress, below the ceiling | another block |
| progress, at the ceiling | warning, then a final answer round |
| no progress, never productive before | warning, then a final answer round |
| no progress, after a productive block | one grace block and a notice |
| no progress twice after being productive | stopped as stuck, no answer round |

- The same worker continues with the same conversation. A full context still hands back or compacts first.
- **The ceiling** is `max_checkpoints`, default 10 blocks (1 to 50). Set it with `--max-checkpoints`, `.kgraf/run.json` or Settings, General. 1 means a plain fixed limit.
- **Early probe.** This applies to a first block of 9 rounds or more. One third of the way in, a worker with no progress gets one notice: start writing, or report what blocks you. It ends nothing. Check-only tasks are not probed.
- Extended workers are counted as a sizing miss, so later plans can use smaller tasks.

### How a turn can end without finishing

- A turn with no tool call and no text gets one "continue" notice; a second in a row fails the attempt.
- On a task that writes files, a worker may say "done" with no file changed. It then gets up to 2 notices. Each quotes what it said, names the tool to use and, where the route supports it, requires a tool call. A third such end fails.
- A model may paste a complete `*** Begin Patch` block as text, with no tool call. If it applies cleanly, kGraf applies it as an `apply_patch` call and says so. Normal approvals and write scope apply.
- A task whose fixed context already reaches the stop point is held at once, with the sizes and the fix, unless another route may fit.

## Why

A model's claim of progress is the signal least worth trusting. Raising the limit only lets sloppy work run longer. No existing agent project was found that extends a budget from measured worktree and test progress.

## Options rejected

Letting the model ask for rounds; a new worker per block (resets context); grace at the first checkpoint; an answer round for a stuck worker.

## Consequences and limits

- A checkpoint hashes the touched files and runs one `git status`, once per block.
- Longer workers are cheaper than retries, so kGraf counts extended workers to see whether there are more of them.
