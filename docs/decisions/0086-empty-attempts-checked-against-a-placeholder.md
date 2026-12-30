# Decision 0086: Work that changed nothing or left a placeholder is not accepted blindly

**Status:** Accepted
**Related:** [decision 0009](0009-disjoint-state-write-discipline.md), [decision 0081](0081-stubs-land-on-the-integration-branch-first.md), [decision 0018](0018-continuous-merge-and-gate-nodes.md)

## In short

A check such as "the project builds" can pass even when the work was never done. So kGraf also looks at the files a task said it would write. It refuses work that changed none of them, unless an earlier task already did the job. It also refuses work that left one of them as an unfinished placeholder.

Words used on this page:

- An **attempt** is one try at a task.
- A worker **hands back** when it returns the unfinished part of its task to be split.
- A **child** is the new task made from a handed-back part.
- A **worktree** is a separate checkout of your repository where a worker edits.
- A **brief** is the written instructions a worker is given.

## Context

A task that changes nothing still runs its check. That is right for a check-only task and wrong for one that had to replace a placeholder.

## Decision

- **Changed nothing.** An attempt that differs in no file from its starting point, on a task that declared files to write, fails, whatever its check said. The reason goes into the retry's brief. A task with no declared write, and a hand-back child adopting its parent's worktree, are exempt.
- **Work already delivered.** If an earlier merge of the same run changed those files, kGraf runs the check once on the run's original base. If it fails there and passes now, the attempt is accepted as empty, with an `unverified:` notice naming the earlier task. Otherwise it is refused.
- **Placeholders.** An attempt is refused if a declared file it left as it was held only a placeholder when it started. A placeholder is a file whose every function body is a single "not implemented" statement:
  - Rust: `todo!` or `unimplemented!` (not `unreachable!`). A file of plain structs, `use`, `mod`, `type` and placeholder trait impls also counts. Enums, constants, inherent impls, traits, `cfg` items and unusual derives mark a file as finished.
  - Other languages with a grammar (Python, TypeScript, Go, Java, C#, Ruby, PHP, C family): `raise NotImplementedError`, `throw new NotImplementedException()` and raised "not implemented" messages. A body of only `pass`, `...` or nothing, and abstract methods, do not count.
- **Every accepted empty attempt is reported** by name.

## Options rejected

Refusing every empty attempt (breaks real no-ops); parsing test output for "no tests ran" (needs a parser per runner, and nothing for projects without tests).

## Consequences and limits

A placeholder in a language without a grammar is not detected.
