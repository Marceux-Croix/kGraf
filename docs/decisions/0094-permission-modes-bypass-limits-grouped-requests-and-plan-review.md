# Decision 0094: Permission modes set by the user, the limits Bypass keeps, grouped permission requests, and plan review before dispatch

**Status:** Accepted

**Supersedes:** [0093](0093-a-worker-reports-a-shortfall-and-the-orchestrator-grants-within-the-operator-ceiling.md) (in part: the operator ceiling)

**Related:** [0004](0004-single-orchestrator.md), [0017](0017-concurrency-limits-and-settings.md), [0027](0027-contracts-are-amended-or-superseded.md), [0029](0029-agents-may-challenge-a-contract.md), [0035](0035-challenge-escalation.md), [0053](0053-instructions-and-skills-are-ingested-from-the-user-s-existing-agents.md), [0063](0063-one-live-activity-card-routing-back-to-the-graph.md), [0084](0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md), [0093](0093-a-worker-reports-a-shortfall-and-the-orchestrator-grants-within-the-operator-ceiling.md)

## In short

One setting, the **permission mode**, sets what a **worker** (an agent that edits code) may do without asking you. Only you can set it. Your deny and ask rules apply in every mode, and so do the sandbox and a few fixed limits. kGraf looks inside scripts and wrapper commands, so wrapping a command does not dodge a rule. It cannot see every way code can start a program.

Words used on this page:

- The **orchestrator** is the agent that plans your request and directs the others.
- A **gate** is a step that runs your tests on merged work.
- The **ledger** is kGraf's local record of every model call and its cost.
- To **land** is to merge a run's work into your own branch.
- A **held** task is paused until you act.
- The **trace** is the recorded log of what a run did.
- To **dispatch** a task is to start a worker on it.
- A **sandbox** is a set of operating system limits on what a command can do.

## Context

A worker sometimes needs a program or a file that its contract did not allow. Someone has to decide. Asking the user every time is slow; never asking is unsafe. Claude Code solves this with named modes that the user picks and can change at any time. One is a bypass mode that keeps a few limits. Many requests also arrive at once, and a user may want to see the plan before any worker starts.

## Decision

### Five modes

| Mode | A tool call that needs approval, or a shortfall |
|---|---|
| Manual | You answer. |
| Accept edits | File-tool edits and `mkdir`, `touch`, `mv`, `cp` are granted. The rest asks. |
| Auto | What your **allow set** (programs, tools, paths you listed) names is granted. The rest asks. |
| Orchestrator decides | The orchestrator grants or refuses each one and never asks. |
| Bypass | Everything is granted. |

- You set the mode in the desktop app, in your user-level `permissions.toml`, or with `--permission-mode`. A project file (`run.json`, `worker.json`) cannot set any permission, because a worker can write it. A worker's report cannot either.
- A change applies at once, including to requests that are waiting.
- The mode and your allow set decide a grant, never the worker's wording.
- A grant is a program the worker's shell may run, or a path added to the contract's declared writes.
- Orchestrator decides refuses without asking in four cases. The retry limit is reached. An earlier grant did not help. The request is for a tool. The request is for a path no worker may write.
- When you must be asked and you are at the desktop, the contract is held until you answer. With nobody attending, the request is denied and the message says how to allow it.

### Rules and limits no mode lifts

- **Deny** rules (`tool` or `tool(pattern)`) block in every mode. **Ask** rules ask in every mode. No mode grant is made against either, and a saved "allow always" does not cover an ask rule.
- Deleting the filesystem root, a top-level directory, your home directory, or a glob over one of them is refused. Deleting the whole workspace, its `.git`, a path that leaves it, or a recursive delete of a target kGraf cannot resolve asks.
- The operating system sandbox stays on. Hooks still run.
- A run nobody attends denies what would still ask.
- `disable_bypass = true` in your file refuses Bypass from every source. Bypass is refused when kGraf runs as root, unless `KGRAF_CONTAINER_SANDBOX=1` says it is in a disposable container. The desktop offers Bypass only after you turn on "Allow Bypass mode" and accept a warning.
- kGraf's read tools never leave the worktree (the worker's private checkout). A skill's `allowed-tools` still restricts, even in Bypass.

Rules use kGraf's tool names. Claude Code's names are also read:

- `Bash` is `shell`.
- `Edit`, `Write`, `MultiEdit` and `NotebookEdit` are `apply_patch`.
- `Read` is `read_file`.
- `Grep` and `Glob` are `search_files`.
- `LS` is `list_directory`.

Some Claude Code tools have no kGraf tool (such as `WebFetch`); a rule naming one loads, does nothing, and prints a notice. Any other unknown name is refused, so a typo in a deny rule does not silently do nothing. The command line stops on a refused entry. The desktop keeps the valid entries and, if a deny or ask entry was refused, stays in Manual until you fix the file. An MCP (external tool server) rule that matches no tool is reported when the run starts.

With `warn_rule_conflicts` on (off by default), kGraf warns when your own verify or gate command runs a program your rules block for workers. It runs your command anyway; rules bind workers.

### How kGraf reads a command

A rule must match the program that really runs, not just the first word. kGraf looks:

- inside `sh -c` and `eval` scripts, command substitutions, groups and subshells;
- past prefix words and wrappers (`env`, `sudo`, `timeout`, `nohup`, `xargs` and others) and programs given as arguments (`find -exec`, `su -c`, `ssh host CMD`, `docker exec`, `npx`);
- at `cmd` and PowerShell scripts, when their text is certainly the text that will run;
- at Git settings and variables that name a command (`core.sshCommand`, `GIT_PAGER`, aliases);
- at build recipes (`make`, `npm run`, `just`, cargo aliases and runners);
- at interpreter code (Python, JavaScript, Ruby, PHP; Perl, awk and AppleScript by text scan), for calls that start a program.

A rule matches the program's base name, ignoring case and Windows extensions.

What kGraf cannot read (a sourced file, a variable as the program name, `docker run` with no command, dynamic code) is **unreadable**. While you have a deny or ask rule on the shell with a pattern, such a command asks in every mode, Bypass included. No program grant ever covers it.

**Grants cover every program.** Granting `env` does not grant `env curl x`; `curl` needs its own grant. Commands run remotely (`ssh host CMD`), `find -exec` and `-delete`, `watch`, `setsid`, `flock` and the like are never granted by a program name. A refused command is reported with the inner program, so the worker's request names what is missing.

**Scripts.** A plain `sh -c` script (commands joined by `;`, `&&`, `||`, `|` or new lines) is judged command by command. Allowed cargo build and test commands, optionally after one `cd` into the worktree, run without approval, as in [0084](0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md). Scripts with other shell features ask, unless you turn on one of six switches in your `permissions.toml` (all off by default):

| Switch | Lets a mode grant scripts with |
|---|---|
| `variables` | `$VAR`, `$(...)`, backquotes |
| `subshells` | `( ... )`, `{ ...; }`, brace lists |
| `background` | `&`, `\|&` |
| `input_redirects` | `<`, heredocs, `<<<` |
| `escapes` | `\`, comments, other quoting, `VAR=value` prefixes |
| `outside_redirects` | output redirection outside the worker's files |

With a switch on, kGraf checks only the programs it can see. A command named by a variable runs unchecked, including past the delete limit.

A file that a command's judgment was based on (a recipe, a script) is checked again before it runs. If it changed, the command is refused and must be run again.

### Bypass and Git

In Bypass only, a worker may also write:

- the repository's Git directory;
- kGraf's settings files `run.json` and `worker.json`;
- `.gitattributes`, `.gitmodules` and `.githooks`.

kGraf's own records (spend ledger, trace, run records, transcripts, graph, schedule, saved allow rules) stay refused in every mode.

Git directory writes are protected like this:

- kGraf takes a snapshot first (refs, config, index, and object files as hard links) and checks the repository afterward. On a failed check it restores the snapshot, and the attempt fails and is not merged.
- A repository lock keeps kGraf's own Git processes away from a write being checked. Parallel workers' shell commands do not lock each other. When two overlapping commands may have damaged the repository, both attempts fail.
- On **macOS**, a Bypass shell command can write the Git directory. It cannot write the files that could make Git run a program: `config`, `info/attributes`, `commondir` and included config files. Change configuration with the patch tool.
- On **Linux and Windows**, that protection cannot be enforced, so the shell keeps the Git directory read-only and says why. Writes go through the patch tool.

The three tracked files (`.gitattributes`, `.gitmodules`, `.githooks`) are ordinary changes: scoped, reviewed and merged like any file. Your own Git will honor them after you land them, as with any change you accept.

### kGraf's own Git runs nothing a repository selects

Every Git command kGraf runs on your machine ignores inherited `GIT_*` variables. It also turns off hooks, filters, merge and diff drivers, editors, credential helpers, signing and network transports. It needs Git 2.31 or newer. So files that need a filter (Git LFS, git-crypt) are stored as committed, and paths with a custom merge driver conflict instead of merging. Your own Git is unchanged.

kGraf and its workers use `core.autocrlf=false` and LF line endings, so a Windows checkout does not make every text file look changed. A repository that needs CRLF sets `eol=crlf`.

### Grouping and records

- Requests raised within 2 seconds of the first form one card, with Grant and Deny per item and confirmed Grant all and Deny all.
- Every grant and mode change is recorded in the run's trace and the graph's activity card. A grant is recorded only if the command then ran; otherwise it is recorded as refused.

### Plan review

Off by default; turn it on in the app, in your file, or with `--plan-review`. After planning, the plan waits for you, and the graph highlights what each contract would write. **Approve** dispatches it, **Change** sends your note to the orchestrator, **Reject** ends the run with nothing done. A run with nobody to approve is refused before it creates anything, unless you pass `--approve-plan`.

## Why

- **The limit is the mode.** A separate ceiling beside the mode would be a second thing to set.
- **Only the user's files set it.** A file a worker can write must never choose what the worker may do.
- **Rules run last** in the approval chain, so no earlier hook can rewrite a call after it was checked.
- **Read, then fail closed.** A rule that matches only the first word is easy to get around by accident. Asking when kGraf cannot read errs toward asking.

## Options rejected

- A separate ceiling next to the mode.
- Storing the mode in a project file.
- Detecting a container to allow root: a false positive would lift the refusal on a real machine.
- A new panel for requests and plans; both live in the orchestrator box.
- A full shell parser library: it would read more than kGraf needs and still need the mapping to programs.

## Consequences and limits

- Reading commands is not a sandbox. Code can reach a program in ways no static reading sees. The mode and the sandbox are the boundary; reading makes your rules see what code names plainly.
- Third-party task runners and profilers (`npm-run-all`, `gdb --args`, `perf stat`, `entr`) are unreadable. Environment variables that name a command are read only for Git. Bash's `/dev/tcp` network redirection is not matched by any program rule.
- Test runners run your project's test code, which kGraf does not read.
- Broad matching has a cost. A rule may match a word that was only an option's value. Loading a virtualenv script with `source` asks when shell rules exist.
- Claude Code's prefix rules approve what a wrapper or recipe runs. kGraf does not.
- No grant turns the network on, and tools cannot be granted to a single attempt.
- A mode change made with no run in flight is saved but not logged in any project.
- A run can wait indefinitely on a permission request.
- On an Apple M4 Max, the permission check costs under 1% of a sandboxed shell call. It takes 3 to 90 microseconds, or about 0.6 ms the first time a new script is read. The call takes 15.5 ms.
- Windows behavior of the disabled Git hooks path has not been run.
