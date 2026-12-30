# Decision 0084: Workers run an allowlist of build and test commands in the sandbox, with the network off

**Status:** Accepted
**Related:** [0043](0043-one-shared-prefix-many-private-slices.md),
[0051](0051-single-user-and-hosted-mcp-servers-are-allowed.md),
[0060](0060-each-worktree-builds-into-its-own-target-directory.md),
[0071](0071-transcript-secret-scrubbing.md),
[0083](0083-host-writes-never-follow-a-link-and-merge-back-holds-the-declared-writes.md),
[0087](0087-dependencies-fetched-on-the-host-with-consent.md),
[0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md),
[0097](0097-windows-commands-run-as-a-dedicated-sandbox-user.md)

## In short

A **worker** is a model agent that does one task (a **contract**) in its own git **worktree** (a second
checkout of your repository). It may run a fixed list of build and test commands without asking you,
inside an operating system **sandbox** with the network off. A separate **verifier** then commits the
result and judges it. A worker may only change the files its contract declares (its **write scope**).

Words used on this page:

- An **attempt** is one try at a task.
- A **gate** is a step that runs your tests on merged work.

## Context

A shell command does not declare which files it will write, so a scope check on each call cannot
judge it. Refusing every shell call would leave workers unable to compile or test their own work.
The allowlist is safe because of two other rules. The verifier refuses a commit that changes anything outside the declared writes. The sandbox keeps the worktree's git link read-only.

## Decision

### The allowlist

- The list covers:
  - `cargo build|check|test|clippy` and `cargo fmt --check`
  - the build, test and lint scripts of npm, pnpm and yarn, and `npx` with common test runners and linters
  - `pytest` and `python -m unittest`
  - `go build|test|vet`
  - Maven lifecycle phases up to `verify`
  - Gradle test, check, build and compile tasks
  - `dotnet build|test`
- `build_commands` in `.kgraf/worker.json` narrows the list, and `[]` turns it off. An orchestrated
  run adds its acceptance command, narrowed forms of it (one test file or package), and each gate
  command.
- Each entry takes only listed options. Output redirection, a `+toolchain`, `--config`, `-C`,
  `cargo clippy --fix`, installs and publishes are refused or go to approval.
- A command sent as one string is split on spaces when it holds no shell syntax.
- Under a write scope, no other command that can write runs, and no MCP tool.
- What is not listed is decided by the permission mode (0094). Your deny and ask rules apply in
  every mode.

### What is fixed for an attempt

Build tools read configuration that changes what a command runs, whatever its arguments say (a cargo
`[alias]`, a custom toolchain path). So the worktree's `.cargo` files and `rust-toolchain` files are
recorded when the worker starts, and a change refuses every allowlisted command. A plan or attempt
that changes other build-tool settings (`.npmrc`, `.mvn/`, `gradle.properties`, `pip.conf`,
`NuGet.Config`, `Directory.Build.props`, `.tool-versions` and similar) is refused. Ordinary project
manifests such as `package.json` or `pyproject.toml` are not covered.

### Sandbox

- Writes stay in the worktree and a scratch directory. The network is off on macOS and Linux. On
  Windows it is off only after `kgraf sandbox setup` (0097), with a known DNS gap; without setup it
  is open and a notice says so.
- kGraf's own state is unreadable.
- On macOS, reads are open apart from a deny list: your home credential files, kGraf's per-user data
  and the rest of the checkout. On Linux reads are an allowlist. Windows does not confine reads
  without setup.
- `RUSTUP_HOME` and `CARGO_HOME` outside your home folder are honored. `CARGO_HOME` credential files
  are never granted.
- Your per-user cargo config reaches a build without its secrets (source, registry, linker and
  offline settings only).

### Dependencies

A worktree holds only files that git tracks. So kGraf links your checkout's installed packages (`node_modules/`, `.venv/`, `vendor/`, Yarn's files) into it, read-only. It activates the Python virtual environment at the root, or the one nearest the command's folder. Windows uses directory junctions. Workspace packages
resolve to the worktree's own copy, so a check never runs your checkout's code by mistake. Package
stores such as Go's module cache, Maven, Gradle and NuGet are read-only, and their configuration
files are not readable. Fetching missing dependencies happens on the host, with your consent (0087).

### Time and output

- `shell_timeout_secs` (600 by default) is the longest a command may run, and allowlisted commands
  get all of it. Any other command gets 120 s unless the call sets `timeout_secs` (up to the limit).
- A killed command returns its output so far, with advice: ask for more time, or start a server in
  the background.
- Output of an allowlisted command is scrubbed of secrets, including every value in the checkout's
  `.env`, before the model sees it (0071). A refusal reason passed to the next attempt is marked as
  data, not instructions.

### The verifier's check

The check sees only what will be merged: the commit plus the dependency links.

- Ignored files are removed first, and build output, caches and unrequested lockfiles are left out of
  the commit. A new file counts as generated in two cases only. It is in an output folder (`node_modules/`, `target/`, `dist/`, `obj/` and so on) beside its project manifest. Or its name or first bytes show it is compiled output.
- Each check gets a new temporary folder and a new build folder outside every place a worker can
  write. So a worker cannot plant tool settings or a forged build record that fakes a pass.

### Patching

`apply_patch` is the file edit tool. It repairs mistakes where the intent is certain, and says so in the result. Examples are a missing `*** End Patch`, a glued `@@` marker, unprefixed context lines and tabs written as spaces. It refuses three things: a match that fits several places, a block of only `+` lines with no anchor, and an unclear indentation shift. After three failures on one file it suggests
replacing the whole file.

## Why

- Without compiler and test output, a retry learns nothing.
- An allowlist states the reasoning once. A denylist of dangerous flags admits each new option until
  someone notices.
- The 120 s default follows the usual limit of coding agent shells. Builds need more: a cold install
  of a large Python package set took 399 to 920 s. So the allowlist keeps the long limit.
- A check in the worker's own build folder was forged in testing: a fake test binary with future file
  dates made `cargo test` pass broken code. A separate folder closes that. It costs time: on one
  macOS machine, a check of a 640 MB target took 6.3 s against 0.2 s for reuse.

## Options rejected

- **Keep refusing shell calls under a scope.** Workers would never see an error.
- **Allow any command and rely on the verifier.** Each command needs its own reasoning.
- **Isolate cargo and toolchain settings from the host.** It would override a project's pinned
  toolchain.
- **Give builds the network.** Worker-written build scripts and tests would get it too.
- **Hard links to the installed packages.** A command could then change your own install.

## Consequences and limits

- **Reads are the main remaining risk on macOS.** Test code a worker writes can read other files you
  can, such as another repository, and print them into output sent to the model provider. The secret
  scrub catches key-shaped text, not every secret.
- A process that closes its file descriptors and starts a new session can outlive its command on
  macOS, and on Linux without process namespaces. Only the merge gate, run in a separate worktree,
  judges what is merged.
- On Linux without process namespaces, `/proc` shows your other processes' command lines and
  environments.
- A test the worker wrote can still pass itself.
- Allowlisted builds run one at a time within a worker's round, and a shared limit bounds them across
  workers.
- Toolchains in Go, Maven, Gradle and .NET were unit-tested but not run against real installations
  inside the sandbox. The Windows junction code is tested by unit tests with links standing in for
  junctions. A junction is made by path, so a folder swapped at that instant could receive it.
- A Python venv activates by its checkout path. A nested virtual environment is used only for the
  folder that holds it.
- Whether cheaper builds lead workers to take more rounds is not measured.
