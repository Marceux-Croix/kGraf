# Decision 0011: A sandbox per platform, with its real strength shown

**Status:** Accepted. The Windows design is superseded in part by
[0097](0097-windows-commands-run-as-a-dedicated-sandbox-user.md).
**Related:** [0002](0002-rust-tauri-local-desktop.md),
[0009](0009-disjoint-state-write-discipline.md),
[0084](0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md),
[0087](0087-dependencies-fetched-on-the-host-with-consent.md)

## In short

kGraf runs the commands that a worker (a model agent) asks for inside a **sandbox**: limits that the operating system enforces on a program. Each platform uses its own mechanism, and none needs an installer. How much protection you get differs a lot between platforms, and kGraf tells you which you have.

## Context

Workers run code written by a model against your files. Windows is the hard case: no single
unprivileged mechanism gives both file and network containment. Other coding agents split the same
way, between a set-up-once Windows backend and a weaker one that needs no administrator.

## Decision

### Mechanisms

| Platform | Mechanism | Network |
| --- | --- | --- |
| Linux | Landlock, seccomp and namespaces | Denied |
| macOS | Seatbelt | Denied |
| Windows, no setup | Restricted token, access-list grants, job object, private desktop | Open, with a notice |
| Windows, after `kgraf sandbox setup` | Dedicated local user, see [0097](0097-windows-commands-run-as-a-dedicated-sandbox-user.md) | Blocked, with a DNS gap |

Administrator rights are needed only for the optional Windows setup. AppContainer is an opt-in
stricter tier on Windows, off by default.

Where the backend cannot deny the network, checks, **gates** (your project's tests, run on merged work) and the worker shell run with it open. They say so in the tool description, the first result, the **trace** (the run's log) and the run's notices. A check that
passes there proves less than one that passes with the network denied.

### Network limited to a proxy

For a dependency install you approved ([0087](0087-dependencies-fetched-on-the-host-with-consent.md)),
a command can reach only one port on your own machine, where kGraf's proxy admits named hosts. macOS allows
only that port in Seatbelt. Linux gives the command its own network namespace. Windows refuses this
option, so its install runs with the network open and says so. A folder can also be hidden from a
command even inside a writable root (used to keep `.kgraf` private).

### What reaches a command

- The host's git configuration variables (`GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_*`,
  `GIT_CONFIG_PARAMETERS`) never reach a sandboxed command, since they can carry credentials. Your
  git config files are unaffected.
- On Linux with Ubuntu's user namespace restriction, the `.deb` package installs an AppArmor profile
  that grants only `userns` to `kgraf` and `kgraf-app`. The tarball ships the profile with manual
  steps in the usage guide.

### Windows details

- On Windows, `sh` and `bash` commands run with Git Bash, never the WSL launcher. Without Git for
  Windows the command fails and says to install it or set `KGRAF_GIT_BASH_PATH`.
- The token sandbox cannot start MSYS2 programs such as Git Bash reliably. Windows' own TLS
  stack (Schannel, used by System32 `curl.exe`, PowerShell and .NET) fails with
  `SEC_E_NO_CREDENTIALS` under it. The cause is the token's restricting identifiers, which are also
  its write boundary. kGraf points git and curl at OpenSSL instead. Running
  `kgraf sandbox setup` ([0097](0097-windows-commands-run-as-a-dedicated-sandbox-user.md)) removes
  both limits.

## What the token sandbox on Windows stops, and what it does not

It stops:

- writes outside the worktree (the worker's own checkout) and granted caches;
- reads of your profile, keys, browser data and other repositories;
- privilege escalation through token privileges;
- runaway resource use and orphaned process trees;
- window message attacks.

It does not stop:

- network egress;
- reads of anything any user may read, including machine-wide settings;
- kernel exploits (there is no virtual machine boundary);
- a malicious build script, because kGraf runs your own build and test commands by design;
- anything on a FAT volume, which has no access control.

## Why

- A restricted token needs no administrator and limits reads. A low integrity level limits only
  writes, so a worker would still read your SSH keys.
- A private desktop blocks window message attacks on unrestricted programs. Job objects cap
  resources and kill the process tree, but do not confine files or network.

## Options rejected

- **A GPL sandboxing library.** Incompatible with Apache-2.0, archived, no Windows support.
- **A Node sandbox runtime that elevates itself.** Wrong for a Rust application.
- **Windows Sandbox, WSL2, lightweight virtual machines, WASI.** They need elevation, cannot run
  parallel workers, share your host files by default, or cannot start processes at all.
- **AppContainer by default.** Shell, Node, MSBuild and git are known to break inside it.
- **One cross-platform sandbox crate.** None was confirmed production-ready on all three.
- **No sandbox, only a warning.** File containment is achievable on all three platforms.

## Consequences and limits

- macOS and Linux are much stronger than Windows without setup. Linux reads are an allowlist; macOS
  reads are a deny list of credential files.
- Windows grants are reference counted and recovered after a crash, so a crash cannot silently leave
  a folder open to the sandbox.
- Cargo build and link under the chosen restricting identifiers, and AppContainer with cargo and
  rustc, have not been established on real Windows machines.
