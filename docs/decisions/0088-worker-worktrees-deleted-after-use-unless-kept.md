# Decision 0088: Worker worktrees and their builds are deleted after use unless you keep them

**Status:** Accepted
**Related:** [decision 0056](0056-long-running-tasks-resume-from-a-run-state-record.md), [decision 0060](0060-each-worktree-builds-into-its-own-target-directory.md), [decision 0067](0067-every-agent-is-an-addressable-session.md), [decision 0073](0073-merge-conflicts-get-a-resolver-worker.md)

## In short

Each **worker** (an agent doing one task) edits code in its own git worktree (a separate checkout). Each worktree has its own build folder, which can be several gigabytes. By default kGraf deletes a worktree once nothing needs it, and may keep a few build folders to save build time. You can choose to keep every worktree.

Words used on this page:

- A **gate** is a step that runs your tests on merged work.
- A **lease** is a lock that lets one worker at a time write a file.
- An **attempt** is one try at a task.
- A **held** task is paused until you act.
- A worker **hands back** when it returns the unfinished part of its task to be split.
- A **child** is the new task made from a handed-back part.
- The **shared prefix** is the identical text every worker's request starts with.
- A **subagent** is a helper that a worker starts.
- A **sandbox** is a set of operating system limits on what a command can do.

## Context

Worktrees left on disk fill it. Some users want to inspect every build, so the choice is yours.

## Decision

### The setting

- Two states: **delete** (default) or **keep**. Keep leaves every worktree and its build output; `kgraf clean <name>` removes one. There is no "keep the code, delete the build" mode. Which folders are build output differs by project, and a guess could delete tracked files.
- Set it with `--keep-worktrees` on `kgraf orchestrate` and `kgraf schedule run-now`, or in the desktop app under Settings, General. A `run.json` that sets `worktrees` fails to load and names the flag.

### What is removed

- Under delete: the worktree of every attempt, merged or not, once nothing needs it. A kept attempt's refs are deleted, so it cannot be reopened as live work.
- Under both settings: the earlier worktree of a reused subagent ID, a spawn that never started, conversation worktrees and kGraf's own check worktrees.
- Never: a worktree held for resume (stopped run, lost lease, voided pass), one a run record names, the winner until merged, or a live worker's.
- An open task may use an earlier worktree: a hand-back child continuing uncommitted work, or a resolver. That worktree is released only when no open task names it. A missing or damaged one is refused, never silently replaced.
- A removal that fails is reported once and does not undo a merge. A worktree a process still runs in is not removed; kGraf retries for about a second, then reports it. It does not kill the process. Stop it and run `kgraf clean`.

### Reuse and a warm pool (under delete)

- One released worktree with a build folder per run is kept for the next attempt. Before reuse it must pass checks: locked by this kGraf process, no program still running in it, git files intact. It is then reset and cleaned. Every tracked source file gets the current time, so your own crates rebuild; only third-party build output carries over. Any failed check makes a fresh tree and warns.
- A pool of at most 2 build folders per project keeps builds across runs, not grown with under 32 GiB free. A new attempt clones the newest matching one, where the filesystem supports copy-on-write. Only Cargo's build subfolders are kept, with links and special files removed. Outputs no Cargo record accounts for are dropped, and only the 3 newest variants of each build target are kept.
- Reuse and the pool are off where the sandbox cannot fully confine writes (Windows always; Linux without Landlock).
- A check sequence or a quality gate shares one build folder between its own checks.

### Other effects

- After a merge, the graph is re-indexed from one extra worktree per run that follows the run's branch. So deleting worktrees does not erase merged files from the graph. The indexer refuses a missing source folder rather than deleting files.
- `kgraf clean` finds both orchestrated worktrees (`.kgraf/worktrees`) and `kgraf worker` ones (`.kgraf/workspaces`). A name in both needs the prefix. A worktree a run record names needs `--force`.
- Hold files are removed with their workspace. A kept worktree is named in the run output.

## Options rejected

Deleting only build folders; keeping everything by default.

## Consequences and limits

A failed attempt is gone unless you keep worktrees. A worktree still needed by a daemon stays until you stop it. A build variant still in use but older than 3 newer ones is recompiled.
