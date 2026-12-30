# Decision 0099: `replace_in_file` is an edit tool that needs no patch format

**Status:** Accepted
**Related:** [decision 0043](0043-one-shared-prefix-many-private-slices.md), [decision 0084](0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md), [decision 0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md)

## In short

Agents normally edit files with `apply_patch`, which needs a strict patch format that models often get wrong. A second tool, `replace_in_file(path, old, new)`, simply replaces one exact piece of text.

Words used on this page:

- A **worker** is an agent that carries out one task.
- The **shared prefix** is the identical text every worker's request starts with.
- A **sandbox** is a set of operating system limits on what a command can do.

## Context

In recorded test runs, 1,970 of 3,677 real-model `apply_patch` calls failed (54%). The rate did not move over many rounds of fixes. Every stalled worker had ended in a loop of failed patches.

## Decision

- `old` must occur exactly once. Zero or several matches is an error that gives the count, line numbers, or the nearest candidate.
- An empty `old` creates a new file.
- It writes through the same code as `apply_patch`, so the sandbox confinement, protected names and write scope apply. Protected paths (`.git`, kGraf state, git attribute and hook files) are refused; use `apply_patch`.
- The syntax check runs on every edit (Python, YAML): it refuses only when the file parsed before and does not after.
- A rule on `apply_patch` (including `Edit` and `Write`) also covers `replace_in_file`, so a deny cannot be sidestepped. A skill's `allowed-tools` treats it as its own tool.
- Failure hints point at it.

## Why

The model only has to copy text correctly from the file it read. A failure says exactly what was wrong.

## Options rejected

- Longer hints only.
- More repairs in the patch reader: each removes only one kind of failure.
- Telling the model to rewrite whole files: it resends large files and can drop lines.
- Line-number edits: the numbers go stale.

## Consequences and limits

- The shared prompt prefix changed once, so older worker transcripts cannot be resumed.
- The syntax check can refuse an edit that passes through an unparseable state; make the whole change in one edit.
- Whether it lowers the failure rate is not yet measured.
