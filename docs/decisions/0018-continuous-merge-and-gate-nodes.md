# Decision 0018: Work merges as soon as it is verified, and quality gates are steps in the graph

**Status:** Accepted
**Related:** [0009](0009-disjoint-state-write-discipline.md),
[0012](0012-heterogeneous-specialization-primary.md),
[0013](0013-document-corpus-seeds-the-graph.md),
[0014](0014-work-node-hierarchy-and-execution-control.md),
[0016](0016-scheduler-scope-is-the-whole-work-graph.md),
[0017](0017-concurrency-limits-and-settings.md),
[0019](0019-gates-at-hierarchy-joins-and-tests-in-done.md) (when gates run),
[0030](0030-mechanical-classification-and-early-detection.md),
[0073](0073-merge-conflicts-get-a-resolver-worker.md) (merge conflicts)

## In short

Each worker (a model agent) finishes a **contract**: one task, with the files it may write. kGraf checks the work and, if it passes, merges it at once into the run's branch. A **gate** is a step that runs your project's own tests on a fixed commit of that branch. So breakage between tasks shows up early and can be traced.

## Context

Merging in one big batch produces one large conflict. Merging continuously produces small ones you
can trace to one worker. The risk is changes that merge cleanly and then break each other's tests,
which git cannot see. Cross-agent textual conflicts are common too: one study of real pull requests
measured 41.7 percent against 19.8 percent for same-agent pairs.

## Decision

### Merge and gates

- Each worker edits its own **worktree** (a separate checkout), which merges back as soon as the worker finishes.
- The **orchestrator** (the agent that plans and directs) and your screen treat gates as steps: they are nodes in the graph of work, with a done state, visible blocking edges and a place in the
  concurrency limit.
- A gate runs the project's declared validation commands against one fixed commit, so merging never
  freezes.
- A failed gate stops new tasks from starting and leaves running work alone. The fix becomes its own work node,
  which must pass the failing gate's commands. A fix that changes nothing counts as failed.
- The **root gate** is the final gate on the whole merged result. A gate below it that also fails on the run's starting commit is **inconclusive**: it blocks
  nothing. The root gate is never inconclusive, so a run completes only when it passes or you waive
  it.

### Which gates exist

Gates are discovered, never invented: cargo, npm, pytest, `make test`, `go test`, Maven, Gradle (including
a project's own wrapper) and `dotnet test`, each only when its tool and dependencies are already
installed. The `npm init` placeholder test script is not a gate. Every gate left out is named with
the reason. A project with no discoverable command gets no gate, and kGraf says so. Your
`--gate-command` adds one.

### What each contract is judged by

The **verifier** judges each contract before it merges. It uses the run's **acceptance check**, the command you pass with `--verify`. An **attempt** is one try by a worker at a contract.

- A contract is accepted on the tests that belong to the files it declares, when the command is one kGraf can limit to those files: pytest, unittest, `node --test`, jest, vitest, Cargo, Go, RSpec, Maven, Gradle
  and npm workspaces ("narrowing"). Otherwise the whole command runs. The whole command is also added as a root
  gate, so it judges the merged result.
- Sometimes a check can only pass once other open contracts merge. If it also fails at the commit the attempt started from, it is **deferred** to the root gate, with a notice. This covers a limited Cargo check that needs a manifest or source file another contract will write.
- A failure in a file the contract itself wrote, and that is new compared with the starting commit,
  is never deferred.
- If the run branch has moved since the attempt started, a failing check runs once more on the attempt merged onto the newest commit. Passing there passes the attempt.
- For Cargo, when a contract's own check passes, up to 2 packages that depend on it are also tested.
  A failure counts against the attempt only when it can be traced to it; otherwise it is a notice.
- A failing whole check also runs at the starting commit (and, if needed, the run's original base). The report then says whether the attempt, an earlier merge or nothing in this run broke it.

### What a retry is told

Every worker is told the exact command it is judged by. A retry carries what stopped the last attempt and the verifier's error lines, quoted as data. It also carries a summary of the commands it ran and what failed. That summary is at most about 1,500 tokens and is built without a model call. Cut output keeps its error lines. A
compile error that the worker caused in another contract's file is added once to the task instructions. If
the last retry was spent on a refusal no attempt ever saw, one more attempt is allowed.

### Plan intake

A plan that changes the shape of an existing public type, function or trait in Rust is noticed before the work starts. It is not refused, since you may have asked for that change.

## Why

- A gate catches exactly the breakage that merges cleanly with no git conflict. It does not make the split better, but it
  makes a bad split survivable.
- Limiting a check to a contract's own files avoids an impossible standard: a suite that needs every contract cannot pass any one
  contract alone.
- Deferral was needed for plans that write the manifests first and sources later.

## Options rejected

- **Batch merges at item boundaries.** One large conflict instead of small ones.
- **Gates as hidden background jobs.** A second system with its own state.
- **Gate the live branch.** Workers merge underneath it, so it cannot say what passed.
- **Freeze merging during a gate.** It serializes the run.
- **Cancel running workers on failure.** Their work may be unrelated.
- **Defer every failing check while contracts are open.** A contract's own **stubs** (placeholder code) normally fail at
  the starting commit.

## Consequences and limits

- Work merged since the last passing gate is unvalidated. Frequent gates shrink that window and cost
  more runs.
- For Cargo, the check can only be limited to a package, so two contracts in one crate still see each other's stubs fail.
- A defect in a deferred contract is blamed on the last contract checked whole, or on the root gate's
  fix. The deferred contract is not reopened.
- Go, Maven, Gradle and .NET gates have not been run against real installations in the sandbox.
- Whether kGraf should search a range of commits for the one that broke, or split that part of the plan again, is open.
