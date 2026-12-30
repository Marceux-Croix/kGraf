# Security policy

This page is for anyone who finds a security problem in kGraf. It says how to report it
privately and what happens next. kGraf is a local tool that runs AI coding workers on your
code. A **worker** runs its commands in a **sandbox** (a restricted environment) and edits a
separate git **worktree** (its own checked-out copy of the repository).

## Supported versions

kGraf is pre-release software. Security fixes go to the latest version on the `main`
branch only.

## Report a vulnerability

Do not open a public issue for a security problem.

Report it privately through
[GitHub private vulnerability reporting](https://github.com/Marceux-Croix/kGraf/security/advisories/new).
Include:

- the affected version or commit,
- the steps to reproduce the problem,
- what an attacker can do with it.

You will get a reply within 7 days. When the fix is released, you will be credited in the
advisory unless you ask not to be.

## Scope

These areas are in scope and of most interest:

- escape from a worker's sandbox or git worktree,
- provider keys or other secrets that leak into transcripts (saved conversations), the ledger, logs or
  diagnostics,
- network traffic to any destination outside the list in the
  [usage guide](docs/USAGE.md#privacy-and-what-lives-where),
- changes to the **ledger** (the local record of every model call, where each entry carries a
  hash of the one before) that `kgraf ledger verify` does not detect.

Problems in a model provider's own service are out of scope. Report those to the provider.
