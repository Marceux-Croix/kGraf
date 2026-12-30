# Decision 0087: Dependencies are fetched by kGraf, with your consent, never by a worker

**Status:** Accepted
**Related:** [0011](0011-sandboxing-per-platform.md),
[0051](0051-single-user-and-hosted-mcp-servers-are-allowed.md),
[0069](0069-local-diagnostics-clarifies-no-telemetry.md),
[0083](0083-host-writes-never-follow-a-link-and-merge-back-holds-the-declared-writes.md),
[0084](0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md)

## In short

**Workers** (the agents that build and test your code) run in a **sandbox** with the network off, so they cannot download packages. When your project is missing dependencies, kGraf itself can download or install them, but only after you say yes for that project.

Words used on this page:

- A **contract** is one task of the plan, with the files it may write and its check.
- A **worktree** is a separate checkout of your repository where a worker edits.
- An **attempt** is one try at a task.

## Context

A dependency that is not already downloaded fails every build inside a worker, where nothing can fix
it. Leaving the fetch to you made every project's first run fail the same way.

## Decision

### Consent

- Each answer has three states: unset (default), allowed, refused. It is stored under `.kgraf/`,
  which git ignores and workers can neither read nor write. A damaged file is an error.
- For cargo, run `kgraf deps allow` once per project (also `status`, `refuse`, `reset`, `fetch`).
- For other package managers, there is one answer per install command and folder:
  `kgraf deps allow npm` (or `python`, `go`, `maven`, `gradle`, `dotnet`, `composer`, `bundler`).
  The answer covers that exact command. A changed command asks again. A changed lockfile does not.
- `--fetch-deps` and `--no-fetch-deps` answer for one run and store nothing. In the desktop app,
  "Allow once" covers only the question it was asked about.
- An install answer is only honored with kGraf's keyed seal. A consent file committed in a
  repository or unpacked from an archive does not count. (A committed cargo answer does count,
  because `cargo fetch` runs no package code.)

### When kGraf checks

At every run start, before anything is built, kGraf checks offline whether dependencies are ready.

- Missing and allowed: it fetches, then checks again. Failure is loud.
- Missing and unset: the run stops with the exact instruction. A terminal or the app asks once.
  Unattended, it fails. Never a silent skip or a silent fetch. A schedule with no answer is
  disabled until you answer and run `kgraf schedule enable`.
- Refused: cargo stops the run with the instruction. Other managers let the run go on and name what is
  missing, since some tests need no install.

kGraf also names a missing install after a failed check, so it is not mistaken for a test failure.
Mid-run, a worker's build that fails for a missing crate can trigger one fetch per command, if you
allowed it. This is bounded: 8 fetches and 32 offline checks per run, 3,000 packages per fetch. A
refusal stored after the run started wins. Allowing a project means a worker that adds a crate sends
its name to the registry; the question says so.

Workers never download on their own. In every permission mode, a download command (`pip install`, `npm ci`, `cargo fetch`, `go get` and the like) is refused. The message names the setting that allows the download. The exceptions are a disposable remote environment and an unrestricted shell.

### Cargo: `cargo fetch` only, on a private copy

- The fetch runs on a mirror of your `Cargo.toml` files and root lockfile under `.kgraf/deps-mirror`,
  with empty source files. It never runs in your checkout or a worktree, and writes no lockfile into
  them. `cargo fetch` runs no build script.
- The mirror is under `.kgraf` and not the system temporary folder. Cargo reads settings from every parent folder, so files planted there would reach the host's cargo.
- Only crates.io. Any `git`, `registry` or `registry-index` dependency, or a path that leaves the
  project, refuses the fetch. `git` is blocked from every transport.
- Cargo never downloads a toolchain before consent.
- No attempt may change a `.cargo` folder or `rust-toolchain` file, since merged it would apply to
  the host's cargo.

### Other package managers: their own install, in the sandbox

Unlike `cargo fetch`, `npm`, `pip`, Gradle and the others run package code (install scripts, build
logic) while installing. So kGraf runs them inside a sandbox, in your checkout:

- **Files:** writes go to the checkout and per-project package stores under `.kgraf/package-stores/`
  (never your own Maven, Gradle, NuGet or Go stores). `.git` is read-only and `.kgraf` is hidden.
- **Network:** only kGraf's proxy on one loopback port, which allows the registry hosts of that
  ecosystem. Edit the list in `settings.toml` (`install_registries`) or in Settings. A blocked host is
  named in the error. Windows cannot limit the network, so the question and the report say the network
  and reads are not confined there.
- **Credentials:** the install gets an empty home folder and no package manager configuration from
  your environment. A private registry is therefore not supported: allow the host, and run the
  install yourself.
- **Limits:** 20 minutes. A process that leaves the install's process group is found while it runs,
  killed, and the install fails.

## Why

- A fetch with your consent keeps the workers' sandbox network off while making first runs work.
- A committed consent file is not your word, so it needs a seal.
- Detection by reading files only, and named commands, are cheap. A cargo check takes about a third
  of a second on an 800-package workspace.

## Options rejected

- **Give the worker sandbox the network.** Worker-written code would get it.
- **Widen the allowlist for install-only contracts.** A contract's shape does not make a download
  safe.
- **Refuse installs at plan time.** Reading prose instructions for commands refused correct plans.
- **Landlock port rules for the Linux proxy.** They limit ports, not hosts.

## Consequences and limits

- A registry accepts uploads too, so a script holding its own token could publish to an allowed host.
  A tunnel to an allowed host can carry another name in its TLS handshake.
- A company outgoing proxy is not chained, so an install behind one cannot reach the registry.
- On macOS a process that leaves the group and closes its file descriptors is not found
  (see [0084](0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md)).
- Project files can change during an install, as when you run it yourself. Nested `.git` directories
  are writable.
- Bundler installs into the Ruby installation are not detected. Some commands are not recognized as downloads: ones behind a global option (`npm --prefix web install`) or a runner such as `npx`. The sandbox's network block still applies to them on macOS and Linux.
- A project with no root `Cargo.toml` is not checked, and a path dependency outside it is not
  followed; both give a notice.
- More fetching may lead to more dependencies being added; `kgraf diag show` counts each fetch.
- The store behavior of Go, Maven, Gradle and .NET has not been run against real tools.
