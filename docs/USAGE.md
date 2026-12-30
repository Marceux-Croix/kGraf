# kGraf usage guide

kGraf is a desktop and command-line tool that splits a coding task among several AI agents working in
your git repository. One model plans the work. Other models do the parts at the same time, in separate
copies of the code. Only parts that pass your tests are merged.

kGraf also builds a map of your code: files, functions and the calls between them. You can search it
and look at it, and the agents use it to find the code they need.

This guide is meant to be read top to bottom. The [reference](REFERENCE.md) lists every command,
flag, setting and rule. Commands are written as `kgraf ...`; add `-C <dir>` to run one against
another repository.

- [What you need](#what-you-need)
- [Install](#install)
- [First look, with no key and no cost](#first-look-with-no-key-and-no-cost)
- [First run with agents](#first-run-with-agents)
- [How a run works](#how-a-run-works)
- [Terms](#terms)
- [Everyday tasks](#everyday-tasks)
- [The desktop app](#the-desktop-app)
- [Platform notes](#platform-notes)
- [Privacy and what lives where](#privacy-and-what-lives-where)
- [Troubleshooting](#troubleshooting)

## What you need

- A git repository to work on.
- For agent runs, either an API key from a model provider or a local model server (such as Ollama or
  llama.cpp). Looking at your code needs neither.
- Rust, to build kGraf. There is no ready-made package yet.
- git 2.42 or later.

## Install

With [rustup](https://rustup.rs), the Rust version the repository pins (in `rust-toolchain.toml`)
installs itself on the first build. Without rustup, you need Rust 1.95 or later. On Linux, the
desktop app also needs system libraries:

```
sudo apt-get install -y --no-install-recommends \
  pkg-config libx11-dev libxi-dev libxrandr-dev libxcursor-dev \
  libxkbcommon-dev libwayland-dev libssl-dev libglib2.0-dev
```

Then:

```
git clone https://github.com/Marceux-Croix/kGraf.git
cd kGraf
cargo install --path crates/kgraf-cli     # installs `kgraf`, the command line
cargo install --path crates/kgraf-shell   # installs `kgraf-app`, the desktop window
```

## First look, with no key and no cost

Nothing in this section calls a model.

```
cd /path/to/your/repo
kgraf index
```

This builds the **graph**, a database of your files, functions and types, and the calls between them.
It also notes which files change together, and the items in your roadmap or TODO files. It lives in `.kgraf/` inside your
repository, which kGraf hides from git. Run `kgraf index` again after you change code.

```
kgraf symbol main                                  # find a name
kgraf slice main --budget 1500                     # its code and neighbors, about 1500 tokens
kgraf query 'kind=function -calls-> name=main'     # which functions call main
```

The size is in **tokens**, the units that models read and providers bill: about four characters each.
The [reference](REFERENCE.md#graph) explains how to write a query.

A **slice** is one symbol (a function, type or other named piece of code) with the code around it,
cut to a size. An agent receives slices in place of whole files.

Open the graph in a window:

```
kgraf-app --project /path/to/your/repo
```

## First run with agents

This walks through one small task in a Rust project. It makes paid model calls.

**1. Set your key** in your own shell. Never put it in a file you commit.

```
export KGRAF_ANTHROPIC_API_KEY=...
```

A **route** is one way to reach a model, such as `anthropic` or `openai`. Each has its own variable,
`KGRAF_<ROUTE>_API_KEY`. `kgraf providers` lists the routes. [MODEL-SUPPORT.md](MODEL-SUPPORT.md) says which have run
against the live service (VERIFIED) and which are built but untested.

**2. Describe the task** in `task.txt`:

```
Add a `discount_percent` field to the Order type. Apply it when the total is
computed, and reject values above 100. Add tests for 0, 10, 100 and 101.
```

**3. Write `prices.json`**, the cost of each model in millionths of a dollar per million tokens
(3000000 is $3.00). The numbers here are examples; use your provider's rates.

```json
{
  "<model-id>": {
    "uncached_input": 3000000,
    "cache_read": 300000,
    "cache_write": 3750000,
    "output": 15000000,
    "reasoning": 15000000
  }
}
```

kGraf uses the file to show what a run cost. It sets no spending limit, so set one in your provider's
console. A model missing from the file still runs, and its cost is shown as unpriced.

**4. Allow dependency downloads.** Agents build with the network off (on Windows, only after
[setup](#platform-notes)), so the project's dependencies
must be on disk first. This lets kGraf run `cargo fetch` for this project when needed:

```
kgraf deps allow
```

For other languages, install the dependencies as you normally do, such as `npm ci`.

**5. Run it.** `--verify` is the command that decides whether an agent's work passes. It defaults to
`cargo test --workspace`, so name your own if your project is not Rust, such as `npm test`.

```
kgraf orchestrate --route anthropic:<model-id> --instruction task.txt \
  --prices prices.json --verify "cargo test"
```

**6. Read the output.** At the start, kGraf prints lines like these:

```
run        run-<number>
integrate  <the run's branch>
gates      <the commands that check the merged result>
trace      <path of the run's log file>
```

`integrate` is the branch that collects the work. A gate is a test command that runs on the merged result.

Then the agents work. Press Ctrl-C to stop; you can [continue later](#everyday-tasks). At the end a report prints, with lines such as these:

```
status     Completed
verified   <the parts that passed>
held       <a part that could not pass>: <why>
spent      <cost>
```

`Completed` means every part passed and the merged result passed your checks. `Blocked` or `Stopped`
means it did not, and the command exits with an error. The report names what was left unfinished.

**7. Look, then land.** The work is on a branch named `kgraf/<run>`. Your own branch has not moved.

```
git log kgraf/run-<number>
git diff HEAD...kgraf/run-<number>
kgraf land --run run-<number>
```

`land` adds the work to your branch as one merge commit.

## How a run works

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/run-flow-dark.svg">
  <img alt="Your request goes to the orchestrator, which makes a plan. Workers carry out the parts in parallel, each part is checked, passing work is merged onto the run branch, and you land it on your branch." src="images/run-flow-light.svg">
</picture>

*A run, from your request to your branch.*

1. **Plan.** The **orchestrator**, one model, splits your instruction into **contracts**. A contract
   is one piece of work: what to do, which files it may change, and how it is checked.
2. **Work.** A **worker** (a model) takes each contract. It works in its own git worktree, a separate
   copy of the code, inside a sandbox that limits what its commands can reach. Workers run in parallel.
3. **Check.** Your `--verify` command decides whether a worker's try passes. A part that fails is
   tried again. If it still cannot pass, kGraf sets it aside and says why. The report calls this
   **held**.
4. **Merge.** Passing work merges onto `kgraf/<run>`. Then your checks run again on the merged result,
   and the run completes only if they pass.
5. **Land.** You move the work to your own branch when you choose.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/branches-dark.svg">
  <img alt="Git view: your branch, the run branch kgraf/run, one worktree for each worker, and the merge commit made when you land." src="images/branches-light.svg">
</picture>

*Your branch stays where it is until you land.*

### Landing

`kgraf land --run RUN`, or `/land` in the app, merges a run onto the branch it started from
(`--into BRANCH` names another). It always makes one merge commit. It refuses to overwrite local
changes. If your checks did not pass on what would land, kGraf warns and lands only on your yes, and
marks the commit `UNTESTED`. kGraf may suggest landing, but never lands without your yes.
[All the landing rules](REFERENCE.md#landing).

### Permissions

Without asking, an agent may read the project, write the files its contract names and run the usual
build and test commands. When it wants to do more, a **permission mode** decides who answers.
The default is Manual.

This matters in the app. The command line cannot ask you, so there kGraf refuses any request that would
need your answer. Before a run, allow what it needs with `--allow`, or choose Orchestrator decides.

| Mode | `--permission-mode` | Who answers |
|---|---|---|
| Manual | `manual` | You answer every request. |
| Accept edits | `accept-edits` | File edits are granted. Commands, network and MCP tools ask you. |
| Auto | `auto` | What you listed as allowed is granted. Anything else asks you. |
| Orchestrator decides | `orchestrator-decides` | The orchestrator grants or refuses. It never asks you. |
| Bypass | `bypass` | Everything is granted. |

**Bypass offers no protection against prompt injection or unintended actions.** Use it only in a
disposable environment. Your deny rules (`--deny`) hold in every mode, and with nobody to answer,
anything that would ask is refused. [All the permission rules](REFERENCE.md#permissions).

## Terms

| Term | Meaning |
|---|---|
| **Graph** | The database of your code that `kgraf index` builds. The app draws it. |
| **Slice** | One symbol with its surrounding code, cut to a size. |
| **Token** | The unit that models read and providers bill, about four characters. |
| **Orchestrator** | The model that plans the work and directs the workers. |
| **Contract** | One piece of work: an instruction, the files it may change, and a check. |
| **Worker** | A model that carries out one contract. |
| **Attempt** | One worker's try at a contract. |
| **Held** | Set aside because it could not pass, with the reason. |
| **Worktree** | A separate checkout of your repository, managed by git. |
| **Verify** | The command that decides whether an attempt passes. |
| **Gate** | A quality command (tests, lint) run on the merged result. |
| **Run** | Everything from one instruction, with its branch `kgraf/<run>`. |
| **Land** | Merge a run's work onto your branch. |
| **Route** | One way to reach a model: a vendor, a request format and an address. `route:model` names a model on it. |
| **Ledger** | The log of every model call and its tokens. `kgraf ledger verify` shows whether it was changed. |

## Everyday tasks

Set `--route`, `--prices` and `--verify` as in your first run; `...` below stands for them. Without
`--verify`, kGraf checks the work with `cargo test --workspace`.

**Stop and resume.** Press Ctrl-C. kGraf cancels the work in flight and records it. To continue:

```
kgraf orchestrate --resume <run-id> ...
```

A resume does not repeat a paid call.

**Change a run.** Write the change in a file and reopen the run. Only what the change adds or alters
runs, on the same branch.

```
kgraf orchestrate --resume <run-id> --change change.txt ...
```

To edit the original instruction instead, use `--edit`. To type changes while a run is working, add
`--interactive --live-changes`. See [Changing a run](REFERENCE.md#changing-a-run).

**Choose a permission mode.** Add `--permission-mode accept-edits` (or another from the table above),
or choose it in the app's input box. To see the plan and approve it before any worker starts, turn on
"Review the plan before workers start" in the app. The command line cannot show a plan for approval, so there a new run with `--plan-review` is refused
unless you also give `--approve-plan`.

**Let kGraf fetch dependencies.** For Rust, `kgraf deps allow`. For other languages, install them
yourself, for example with `npm ci` or `go mod download`. Or let kGraf run the install:
`kgraf deps allow npm`. `kgraf deps status` shows what is missing. Workers never download anything.

**Use a local model.** Start your model server, then name it as a route. Local routes need no key.

```
ollama pull <model>
kgraf orchestrate --route ollama:<model> --instruction task.txt \
  --prices prices.json --verify "<your test command>"
```

Choose a model that can call tools. Some cannot, or write the call as plain text, and then a worker
does nothing: see [what is known about local models](MODEL-SUPPORT.md#ollama). `{}` is a valid prices
file. To use another address, set `KGRAF_OLLAMA_BASE_URL` (or the variable for
your route). See [Keys and local servers](REFERENCE.md#keys-and-local-servers).

**Schedule a run.** This adds a run every day at 03:00:

```
kgraf schedule add nightly --instruction task.txt --zone America/New_York --cron "0 0 3 * * *"
```

The desktop app must be running (it can stay in the tray) for schedules to fire. It takes routes from
`.kgraf/run.json` or from Settings. `kgraf schedule run-now nightly ...` runs one from the command
line. See [Schedules](REFERENCE.md#schedules).

**See what was spent.**

```
kgraf spend --prices prices.json
kgraf unreconciled        # calls that ended before the provider reported their tokens
kgraf ledger verify       # check that the record is intact
```

**Clean up.** kGraf deletes worker worktrees when nothing needs them. Remove a kept one with
`kgraf clean <worktree>`. Keep them all with `--keep-worktrees`.

## The desktop app

Run `kgraf index`, then `kgraf-app --project <dir>`.

<img alt="The kGraf window with no run active. The map in the center shows the project's folders as clusters of dots with file names. A legend explains the symbols: dots are code, circles with a letter are agents, cards are plan items, a yellow badge needs your input. Below the map are the permission mode and the message box. At the right are Up next and Live activity." src="images/app-map.png">

*A freshly indexed project. The legend in the corner explains the symbols.*

- **Center:** the graph of your project, with filters and a legend. Move the pointer over it to show a
  minimap and the zoom buttons.
- **Left:** graph, search, providers and Settings. The menu button at the top opens your projects.
- **Below the graph:** cards asking for your approval, and the input box.
- **Right:** "Up next" (your selection, search results and transcripts) and "Live activity" (changes
  to the graph).
- **Bell:** everything that needs you, across open projects.

In the input box, plain text is a note to the running run. `/run <instruction>` starts a paid run.
`/status` asks where it stands, `/land` lands it, and `/help` lists the rest.

`/run` takes its providers from `.kgraf/run.json`, or else from the routes you add under Settings >
Providers. A small `run.json`:

```json
{
  "routes": ["anthropic:<model-id>"],
  "prices": "prices.json",
  "verify": "<your test command>"
}
```

Paths in this file start from `.kgraf/`, so put a copy of your `prices.json` in that folder.

The key variables must be set in the environment the app is started from. Settings changes apply at
once. See [Desktop app](REFERENCE.md#desktop-app) for the tabs, commands and flags.

## Platform notes

| | macOS | Linux | Windows |
|---|---|---|---|
| Built | Yes (universal `.dmg` by script) | Yes (tarball and `.deb` by script) | Yes (x64 `.msi` and `.zip` by script, cross-built) |
| Tested | Development platform | Ubuntu 24.04, in CI and containers ([guide](LINUX-TESTING.md)) | A hosted Windows Server 2025 runner. Not tested on Windows 11 or ARM64 ([guide](WINDOWS-TESTING.md)) |
| Sandbox setup | None | None. Needs unprivileged user namespaces | Once per machine, with administrator rights |
| Network off for worker commands | Yes | Yes | After setup only. Name lookups (DNS) are not blocked |
| Reads outside the worktree | Only credential and tool-config paths are denied | Denied by default | Not confined before setup. After setup, a separate user with credential paths denied |
| Network during dependency installs | Registry hosts only | Registry hosts only | Open to any host |

The packages are not signed with a developer certificate, so expect Gatekeeper and SmartScreen
warnings. `scripts/package-macos.sh`, `scripts/package-linux.sh` and `scripts/package-windows.sh` build
them.

**Linux.** Ubuntu 23.10 and later block user namespaces for programs with no AppArmor profile. The
`.deb` installs one. For a tarball install, from the unpacked folder:

```
sudo install -m 644 share/apparmor/kgraf /etc/apparmor.d/kgraf
sudo apparmor_parser -r -W /etc/apparmor.d/kgraf
```

**Windows.** kGraf needs Git for Windows (git and Git Bash), which is not bundled. If Git Bash is missing
and `winget` is available, kGraf asks once whether to install it for your user. Otherwise it shows the
download link. `KGRAF_GIT_BASH_PATH` names a Git Bash in another place.

Set up the sandbox once. The command asks for administrator rights:

```
kgraf sandbox setup     # create the sandbox users, firewall rules and filters
kgraf sandbox status    # show what exists
kgraf sandbox remove    # undo the setup
```

Without setup, worker commands can use the network. Dependency installs can use it with or without setup,
so an install script can send out any file it can read. Before setup, that is every file you can read. [Details](REFERENCE.md#platform-details).

## Privacy and what lives where

kGraf runs on your machine for one user. It has no account, no hosted mode and no telemetry. These are
all the network connections it makes:

| Destination | When | What is sent |
|---|---|---|
| Model providers you configure | Every model call. Also, when a run opens, one test connection to each provider, which sends no request ([below](#encryption-in-transit)) | Prompts, which include code from your repository |
| MCP (Model Context Protocol) tool servers you configure, and their sign-in endpoints | When a worker uses their tools | Tool calls and results |
| A package registry | Only for a project where you ran `kgraf deps allow` or passed `--fetch-deps`: crates.io for Rust, and the registries of any package manager you allowed | Package requests |
| GitHub Releases of `Marceux-Croix/kGraf` | Only if you turn on "Check for updates on start" or press "Check now" | A version query, and the installer download if you accept it. No release is published yet |
| `winget` | Windows only, if you agree to install Git for Windows | `winget`'s own downloads |
| Any host, from a dependency install | Windows only, when you allow installs | The install and its scripts, which have open network access |

Local routes talk to your own machine or the address you set. kGraf's own git never uses the network.

On your disk, `.kgraf/` in each repository holds that project's graph, run records, the ledger and
worktrees. Do not commit it; kGraf excludes it from git for you. kGraf also keeps a small diagnostics
file of usage counts and errors in your user data folder. It is never sent; `kgraf diag show` prints it,
and `KGRAF_DIAG_DISABLE` turns it off. See [Network, files and diagnostics](REFERENCE.md#network-files-and-diagnostics).

### Encryption in transit

Connections to providers, MCP servers and the update check use TLS 1.3 only. A server without TLS 1.3 is
not reached. kGraf first offers encryption that a future quantum computer should not be able to break. When a run
starts, it prints what each provider's server chose. A `Warning:` there means the server chose the older
kind, so someone who records the traffic today could decrypt it with a quantum computer later. Local `http://` servers are not
encrypted. [Details](REFERENCE.md#encryption-in-transit).

## Troubleshooting

Errors in the diagnostics file carry a `KG-nnnn` code, explained in [ERRORS.md](ERRORS.md).
Problems in kGraf itself are listed under [known issues](KNOWN-ISSUES.md).

| You see | Cause and fix |
|---|---|
| ``no credential for `anthropic`: set KGRAF_ANTHROPIC_API_KEY ...`` | The key is not set in this shell (or in the environment the app started from). Export it. |
| `the following required arguments were not provided: --prices` | Write a prices file and pass `--prices`. `{}` is valid. |
| `the dependencies of ... are not in the local cache` | Run `kgraf deps allow`, or `cargo fetch` yourself. For other languages, run the install the message names, or `kgraf deps allow <manager>`. |
| A route is not ready, or a local server accepts no connection | Start the server (for Ollama, `ollama serve`), or set `KGRAF_<ROUTE>_BASE_URL` to its address. |
| `The Windows sandbox user is not fully set up` | Run `kgraf sandbox setup`. If a command says no slot is free, more workers run than setup made room for: run setup again with `--slots N` and a larger N. |
| `this Ubuntu blocks user namespaces` | Install the AppArmor profile shown under [Platform notes](#platform-notes). |
| `run ... is blocked`, or a gate fails | Read the reason and the `held` lines. Fix the cause and [resume the run](#everyday-tasks). For a failed gate, add `--retry-gate NAME --gate-note "why"` to run it again, or `--waive-gate NAME --gate-note "why"` to go on without it. The report prints the gate's name. |
| A graph command says the graph is missing or from another version | Run `kgraf index`. |
| Landing is refused | The message names the reason: the wrong branch is checked out, local changes would be overwritten, or git is older than 2.42. |
