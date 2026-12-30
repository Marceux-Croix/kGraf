# Decision 0083: kGraf never writes through links, and merges stay within declared files

**Status:** Accepted
**Related:** [decision 0018](0018-continuous-merge-and-gate-nodes.md), [decision 0073](0073-merge-conflicts-get-a-resolver-worker.md)

## In short

When kGraf writes into your project, it refuses to follow symbolic links, so a link cannot send a write outside the project. Each task also states which files it will write. A merge is refused if the task changed anything else.

Words used on this page:

- A **worker** is an agent that carries out one task.
- An **attempt** is one try at a task.

## Context

A security review found that kGraf's own process would follow a symbolic link out of the working copy. A link could arrive from your repository or from an earlier worker's commit.

## Decision

- **One hardened write path** for every tree a worker or repository controls. Each step, including the final file, is opened without following links. A link found anywhere is refused and named, never replaced.
- **A merge refuses** any symbolic link an attempt adds, retargets or makes from a file. Deleting a link, or leaving an existing one, is allowed.
- **Declared writes are enforced.** A change outside them refuses the whole attempt. So does an attempt that declared no files, or two declared paths that a filesystem treats as one file.
- **Windows.** Each step is opened relative to the previous one without following reparse points (symbolic links, junctions). Files with several hard links are refused, as are names Windows programs cannot open by path and short (8.3) aliases of protected files. A removal deletes through its open handle, so only the link itself is removed.

## Options rejected

- Replacing a link with a file: a silent rewrite.
- Checking a link's target as text: it is wrong when links chain.
- Relying on the earlier verification step alone.

## Consequences and limits

- A repository with links works. A write that would cross one fails loudly.
- On Windows the guarantee is that no host write or removal lands outside what the worker can already write. A worker can move a folder the host holds open into a place the worker can write, and the write then lands there.
