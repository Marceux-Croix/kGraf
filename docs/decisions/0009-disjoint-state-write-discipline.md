# Decision 0009: Workers read widely, write separately, and are checked by a verifier

**Status:** Accepted. Its rule for choosing between repeated attempts is superseded by [0012](0012-heterogeneous-specialization-primary.md). The separate-writes rule stands.

**Superseded by:** [0012](0012-heterogeneous-specialization-primary.md) (in part)

**Related:** [0004](0004-single-orchestrator.md), [0022](0022-stop-predicting-lock-at-runtime.md)

## In short

Two workers (model agents) never edit the same files at the same time. Each worker that writes gets its own Git **worktree**, a separate checkout of your repository. Tests, the compiler or the type checker decide whether its work is accepted, not a model's opinion. Your files are not overwritten by two agents at once, and bad work is rejected by a real check.

## Context

The evidence splits between agents sharing state and agents with separate state. Positive results come from read-mostly work (review, search) or work split into separate files.

| Study | Finding |
|---|---|
| 33,596 pull requests, 2,807 repositories | Textual conflict 19.8% within one agent, 41.7% across different agents |
| 108 constructed tasks | Unaware interference in 97% |
| 360 runs on fixed feature pairs | Uncoordinated pair success 23.3%. Holding back a task until it was safe to start raised it to 50.0% and integration success to 96.7%, but ran 96.7% of work one at a time |
| A 16-agent compiler build | Every agent fixed the same bug and overwrote the others until the work was split |

Repeated independent attempts, by contrast, raised success on a benchmark from 15.9% (1 attempt) to 56% (250), but only where an automatic check picks the winner. In the interference study, a coordination message of about 130 tokens recovered 82 to 98% of the lost ground.

## Decision

- Concurrent workers never edit the same working tree. Each writing worker gets an isolated worktree.
- Work is accepted by a **verifier**: the tests, compiler or type checker.
- The **orchestrator** (the agent that plans and directs) does not wait for a worker. It keeps working and collects the result later.
- Worker reports are delivered by kind:

| Kind | Delivery |
|---|---|
| informational | batched, up to an hour |
| needs input | at once, without interrupting |
| stuck | at once, plus an interrupt, rate limited |
| done | is held for a short time before it is final |

- Handing work to another agent is checked for loops, excess depth, oversized messages and unlisted agent pairs.
- Each worktree is created locked, with a reason that names kGraf, and leftovers are removed at startup, so a crash leaves a recoverable entry. Git's command line manages them.
- Workers that only explore get their own separate conversation.
- A worker stopped as stalled or out of rounds (model turns) still has its changed files verified, after the same scope check. A pass accepts the work with a notice. It does not pass when the check is empty (`true`) and no **gate** command (a project test run on merged work) exists. Failed, handed-back and canceled workers are not verified this way.
- Sandbox strength differs by platform and the interface says so ([0011](0011-sandboxing-per-platform.md)).

## Why

Separate worktrees with verification are the one arrangement with strong published support. Verifying stopped work matters because a worker's claim is not progress and its silence is not failure: only the check decides.

## Options rejected

- **Several agents editing one tree.** 23.3% pair success, 41.7% cross-agent conflicts.
- **One tree, with each task held until safe to start.** Works, but runs nearly everything one at a time.
- **One writer, many readers.** Safe, and the fallback if worktrees cost too much, but gives up the strongest evidence.

## Consequences and limits

- A new worktree has no build output or installed dependencies, so a first build is cold unless kGraf reuses a cache ([0060](0060-each-worktree-builds-into-its-own-target-directory.md)).
- Stopping a worker costs one extra verify run.
