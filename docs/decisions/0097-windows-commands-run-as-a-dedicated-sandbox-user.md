# Decision 0097: On Windows, sandboxed commands run as a dedicated local sandbox user

**Status:** Accepted

**Supersedes:** [0011](0011-sandboxing-per-platform.md) (in part: the Windows token design)

**Related:** [0011](0011-sandboxing-per-platform.md) (sandboxing per platform), [0083](0083-host-writes-never-follow-a-link-and-merge-back-holds-the-declared-writes.md) (host writes never follow a link), [0084](0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md) (build and test commands), [0087](0087-dependencies-fetched-on-the-host-with-consent.md) (dependency installs and the egress proxy)

## In short

**Workers** (the agents that edit code) run commands in a **sandbox**, which limits what a command can read, write and reach on the network. On Windows you can run `kgraf sandbox setup` once, with administrator rights. Each command then runs as a separate local Windows user made for this purpose. Name lookups (DNS) are not blocked on the one Windows version tested.

Words used on this page:

- A **held** task is paused until you act.
- A **brief** is the written instructions a worker is given.

## Context

kGraf's first Windows sandbox used a **restricted token**. The command ran as you, but with a cut-down identity that had to pass a second permission check on each access. That design is still the fallback without setup. It breaks two things that workers need:

- **HTTPS.** Windows' own TLS library (Schannel) cannot get credentials under a restricted token. System `curl`, PowerShell, .NET and many installers then fail ([openai/codex#17459](https://github.com/openai/codex/issues/17459)).
- **Git Bash.** Its runtime creates internal pipes that the restricted token is not allowed to open, so shell commands fail to start ([openai/codex#7031](https://github.com/openai/codex/issues/7031)).

It also cannot block the network. A firewall rule matches by user, and the command is the same user as you.

A separate user with its own ordinary token fixes all three. The price is an administrator step.

## Decision

### Setup

- `kgraf sandbox setup` asks for administrator rights once, through the Windows UAC prompt. It creates the users, a local group that holds them, the firewall rules and the network filters, and a launcher service. It denies the users interactive remote, network, batch and service logon, and hides them from the sign-in screen.
- `kgraf sandbox status` shows what exists and needs no administrator rights. `kgraf sandbox remove` undoes it. `kgraf sandbox selfcheck` tests the effect: what a command can actually do.
- Running setup again is safe. It resets the passwords and refreshes the rules.
- Each user name includes a hash of your Windows account ID, so two people on one machine do not share users. Setup refuses an account with one of these names that it did not create.
- Passwords are 40 random characters. They are encrypted for your account (Windows DPAPI) and stored in kGraf's configuration folder.
- Setup writes an **undo record** under `ProgramData` after every step, so an interrupted setup can still be removed. The folder must be writable by administrators only, or setup refuses it.
- Removal continues past a step that fails and reports every failure at the end. It deletes only names derived for your account.

Without setup, the restricted-token sandbox of [0011](0011-sandboxing-per-platform.md) runs. It does not block the network, and kGraf says so. If setup exists but is broken, sandboxed commands fail with an error. They do not fall back.

### One user per worker

A **slot** is a place for one worker. Each slot has two users: one without the network, for ordinary commands, and one with it, for commands allowed to use it. Two more fixed users cover other cases. There are 4 slots by default, set with `--slots N`, at most 99.

- A command takes a slot for the folder it writes and holds it while it runs. A worker holds one slot for its worktree (its private checkout).
- Two different folders never share a user at the same time. When every slot is held, a worker is refused and a one-off command waits up to 60 seconds. The message names `--slots`.
- When a slot moves to another folder, it first loses its access to the old one.

This keeps one worker's commands from writing another worker's files.

### Files

Access-control entries (Windows file permissions) confine both reads and writes.

- **Write:** the folders the command may write. A top-level `.git` and hidden folders are denied.
- **Read and run:** the toolchain (Cargo's `bin`, `registry` and `git`, never `credentials.toml`; the rustup home), dependency folders, and `PATH` folders inside your profile. The rest of your profile is not readable.
- **Shared folders:** setup adds a deny entry on folders that every local user can normally write, such as drive roots, `ProgramData` and `Public`.
- **Lifetime:** a grant stays on a folder until the slot moves or you run `kgraf sandbox remove`. Rewriting permissions on a large build folder after every command would take seconds to minutes.

Windows can spread a permission change through a folder tree in ways that reach outside it. kGraf therefore writes each file's permissions itself, with these rules:

- It never enters or writes through a junction or symbolic link. Before the first grant on a tree, it refuses the grant if a link leads outside what the command is allowed to see.
- It never changes a file that has more than one hard link, because all names of that file share one permission list. It reports each such file.
- It refuses a tree that it cannot check within 2,000,000 entries or 60 seconds.
- A file you create can normally have its permissions rewritten by its creator. A grant on a worktree removes that right from the sandbox user, so losing a slot really ends its access.

A tool that writes to a hard-linked file in place (pnpm and uv link package files from a shared store) gets an access error. Replacing the file works.

### Network

- Commands without the network are blocked by four firewall rules and by Windows Filtering Platform (WFP) filters, the lower-level filtering engine of Windows.
- Such a command can connect only to kGraf's own **egress proxy**, on a loopback port from 47100 to 47131. The proxy asks for a secret made for that run.
- The firewall rules do not filter loopback (same-machine) traffic, so WFP filters do. A command therefore cannot connect to a test server that it started itself on another loopback port.
- Dependency installs go through the proxy. Java (Maven, Gradle) installs through the proxy are not supported on Windows, and fail with a message.
- DNS filters are also added. See the gap below.

If Windows refuses a filter, setup continues, names the gap at the end, and `status` shows the filter as `FAILED`.

### How a command starts

A small program, `kgraf-sandbox-runner`, starts first as the sandbox user. It protects itself against the command, then starts the command with:

- your sign-in session's identifier switched to deny-only, or a new one that nothing of yours admits, so the command cannot open your programs' objects;
- its own window station and desktop, so it cannot send input to your windows;
- a Windows job object that ends the whole process tree when kGraf closes it. Waits are bounded, at 2 hours at most;
- no console input, and only the handles meant for it.

kGraf also sets `safe.directory` for Git, because the files belong to you and the command runs as someone else, and provides Cargo's build job server.

### Why a launcher service exists

`cargo` and `rustc` need to create **named objects** (system-wide locks and counters identified by name). In your sign-in session, Windows refuses that to the sandbox user.

So setup installs a small service, `kgraf-launcher-<hash>`, which starts commands in **session 0**, the session Windows reserves for services. There the sandbox user can create named objects, with no extra rights.

- The service accepts requests from your account only, and starts only the runner it was installed with. Commands do not run as the system account.
- Setup refuses to install it if anyone but administrators can change the kGraf program files.

This path has a cost. A command can create a name in a directory that system services also use, so it could take a name before a service does.

If the service cannot be installed or does not work, setup instead lets the sandbox users create names in your session. This is weaker, since a command can then plant an object that your own programs read. `status`, `selfcheck` and setup all say which path is active and what it costs. Setup picks the path by testing it.

## Why

- **A separate user** is the only option that keeps write confinement and still lets HTTPS and Git Bash work. It also makes read confinement and network blocking possible.
- **No restricted token on that user.** OpenAI's Codex sandbox runs as dedicated users but keeps token restrictions, and Schannel still fails there.
- **File permissions, not token tricks,** are a boundary that Windows enforces for every program.
- **The effect is tested, not the setting.** A firewall or filter rule can exist and do nothing. `selfcheck` tries the connection and the lookup.

The design follows [openai/codex](https://github.com/openai/codex)'s Windows sandbox (Apache-2.0). kGraf draws passwords from the system random source. Your own process encrypts them, not the administrator process.

## Options rejected

| Option | Why not |
|---|---|
| Add your own account to the restricted token | Sandboxes could write each other's folders. |
| A low-integrity token only | Same problem, and Git Bash may still fail. |
| Replace Git Bash with busybox | Git's own scripts and hooks still fail, and so does HTTPS. |
| Keep the restricted token | No shell scripts and no HTTPS for many tools. |
| Give the command your sign-in identifier | It could open your programs' objects. |
| A scheduled task instead of a service | It cannot pass input, output and exit status through. |
| An AppContainer (Windows app sandbox) | It did refuse DNS lookups in a test, but Git and `cargo build` did not run inside it. |

## Consequences and limits

Windows needs one administrator step per machine. macOS and Linux need none.

**What was tested.** A GitHub-hosted Windows Server 2025 Datacenter 24H2 machine (x86_64, build 26100.33438, Git for Windows installed). In the full run of 2026-10-11, 5,577 tests passed. The 144 tests and checks that failed under the restricted-token sandbox all passed as the sandbox user. It has not run on Windows 11 with a standard user, on ARM64, or on a machine without Git for Windows. The weaker fallback path has not run on a real machine.

**DNS is not confined on Windows Server 2025.** Windows refuses the two filters that would block local name lookups (`FWP_E_OUT_OF_BOUNDS`), and the third one does not see them. A command without the network can still look up a name, and so can send data out inside a lookup. `selfcheck` reports this on its `dns:` line. On other versions the effect is unknown; run `selfcheck`.

**Other gaps:**

- The sandbox user can read whatever every local user can read, such as other drives and `Program Files`.
- It can write some folders that every user can write, such as certain subfolders of `ProgramData` and the Windows folder. It can also write drives attached after setup, and its own profile, which keeps files between commands.
- Registry keys and named objects that every user may write are not closed.
- Traffic that Windows itself sends for a program (network file paths, WebDAV, ping) is not proved blocked.
- Two commands of the same sandbox user, which includes any two in one folder, can write each other's files and open each other's processes.
- There is a brief moment at launch when another program of the same sandbox user could open the runner.
- `git init` and other Git ref writes fail for a repository inside your user profile, because Git reads attributes of every parent folder.
- The `.git` write protection for the sandbox user has not been verified on Windows.
- A command's launch does not re-check that the network filters still exist. `status` and `selfcheck` do.

Details of the test setup are in [WINDOWS-TESTING.md](../WINDOWS-TESTING.md).
