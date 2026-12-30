# Decision 0060: Each worktree builds into its own target directory, seeded by a clone

**Status:** Accepted
**Related:** [decision 0088](0088-worker-worktrees-deleted-after-use-unless-kept.md)

## In short

A worker (an agent doing one task) edits code in its own git worktree, a separate checkout of your repository. Each worktree also gets its own Rust build folder, so one worker never runs another's compiled code. kGraf fills the folder with a fast copy of one already built, so builds do not start from zero.

Words used on this page:

- A **contract** is one task of the plan, with the files it may write and its check.
- A **gate** is a step that runs your tests on merged work.
- The **run branch** (or integration branch) is the git branch where a run's finished work collects.

## Context

Cargo judges freshness by file modification time. With a shared build folder, a worktree built after another one compiled nothing and ran the other worktree's code. That is wrong output, not a slowdown.

Measured on a few hundred build units on a loaded machine (noisy figures):

| Case | Wall time |
|---|---|
| Own folder, cold | 27.6 s |
| Shared folder, later worktree | 9.0 s |
| Own folder, seeded by clone (1.7 s), then built | 5.3 s |
| Two concurrent builds, shared | 34.3 s (serialized on the build lock) |
| Two concurrent builds, own folders | 55.0 s |

## Decision

- A new worktree's build folder is seeded by a copy-on-write clone where the filesystem supports it, otherwise a plain copy. The method is reported.
- Seeds come from a kGraf build of the integration branch, or from a build folder a finished worker released. A released folder is reduced to Cargo's `deps`, `build`, `.fingerprint`, `incremental` and `.rustc_info.json`. Links and special files are removed and its compiler is checked. Tracked sources get the current time, so your crates rebuild.
- One build folder per live worktree, never shared.
- Checks (gates and contract checks) build in their own folder seeded from the checkout's build, never from a worker's.

## Options rejected

- **A shared folder:** silently wrong code.
- **A cold folder each time:** correct, but about 28 s per worktree.
- **A build cache tool:** not evaluated; worth measuring if cold builds dominate.

## Consequences and limits

A worker could forge a fingerprint in a released folder. That can mislead only a later worker's own build loop, not the checks. Copy-on-write keeps disk use low until builds diverge.
