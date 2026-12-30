<div align="center">

<img src=".github/assets/logo.png" alt="kGraf logo" width="144" height="144">

# kGraf

**Give one instruction. A team of AI coding agents does the work, and you watch it on a live map of your code.**

[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-8b5cf6.svg)](LICENSE)
[![Built with Rust](https://img.shields.io/badge/built_with-Rust-8b5cf6.svg?logo=rust)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-8b5cf6.svg)](#install)
[![Status: pre-release](https://img.shields.io/badge/status-pre--release-f59e0b.svg)](ROADMAP.md)

[Quick start](#quick-start) · [How it works](#how-it-works) · [Usage guide](docs/USAGE.md) · [Known issues](#known-issues) · [Architecture](ARCHITECTURE.md) · [Roadmap](ROADMAP.md)

</div>

kGraf is a free, open-source desktop app and command-line tool for developers. It lets several AI
models work on one codebase at the same time, and keeps you in control.

You describe a change. One AI agent, the **orchestrator**, splits it into tasks and hands them to
**worker** agents. The workers can use models from different companies, or one that runs on your
own computer. Each worker edits its own copy of your code, and your tests decide what is kept.
Your branch does not move until you say so.

kGraf runs on your machine with your own API keys. It has no account, no server and no telemetry.

<img alt="The kGraf map during a run. Clusters of dots at the edges are folders of code, such as shop/orders and shop/reports, with thin lines for the calls between them. Four circles with letters are agents: the orchestrator, and the workers cart-banner, sales-report and receipt-line. A line joins each worker to a card for its task, and a label says what it does now, such as: cart-banner edits shop/cart/banner.py." src="docs/images/app-run.png">

*The map during a run. Each cluster of dots is a folder of code, and the thin lines are calls between
its parts. Each circle is an agent, labeled with what it is doing now, and each small card is a task
in the plan. This is the real app, zoomed in and slightly brightened, on a made-up shop project with a
scripted stand-in for the AI model.*

## How it works

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/run-flow-dark.svg">
  <img alt="Five steps from left to right. You ask for coupons at the checkout. The orchestrator splits the request into three tasks. Three workers on different AI models each write their own files. Your tests run on each result. Passing work merges onto a run branch, and you land it on your branch." src="docs/images/run-flow-light.svg">
</picture>

*One request, from your words to your branch.*

1. **You ask.** Type what you want in the app, or put it in a text file for the command line.
2. **It plans.** The orchestrator splits the request into tasks. For each task it names the files
   that may change and how to check the result. kGraf calls such a task a **contract**.
3. **Workers write.** Tasks that do not depend on each other run at the same time. Each worker has
   its own checkout of your code. Its commands run in a **sandbox**, which limits the files and
   the network they can reach.
4. **Tests decide.** kGraf runs the tests for each result. An agent that says "done" is not enough.
   A task that fails is tried again.
5. **It merges.** Passing work collects on a branch of its own, `kgraf/<run>`, and all your
   tests run on the whole. You review it and land it on your branch as one merge commit.

### Why there is a map

Agents need to know which code matters for a task. kGraf reads your source files into a **code
graph**: every function, type and file is a point, and every call between them is a line. A worker
receives the part of the graph around its task, not a pile of whole files. The app draws the same
graph as a galaxy, so you see where in your code each agent is working.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/code-graph-dark.svg">
  <img alt="Source files on the left become a graph of functions joined by calls. The function total and the three functions it calls are highlighted. They form the slice of code that a worker is given." src="docs/images/code-graph-light.svg">
</picture>

*kGraf parses the code on your machine, then gives a worker only the slice around its task.*

### What you see while it works

**First, the plan.** The app can show it before any worker starts. Every task lists the files it may
write, the code it reads and how it is checked. Approve it, change it or reject it.

<img alt="The plan review card in the kGraf window. It lists four tasks: coupon-rules, cart-banner, receipt-line and sales-report, each with the files it writes, the code it reads and its check. Below them are three buttons: Approve plan, Change plan and Reject plan." src="docs/images/app-plan.png">

**Then, any agent.** Click an agent on the map to read its conversation, send it a message, or stop
it.

<img alt="The coupon-rules agent is selected on the map, and a line joins it to its task. The panel at the right has Stop and Resume buttons, a message box, and the end of its conversation: the result of an edit that added the file tests/test_coupons.py." src="docs/images/app-worker.png">

## Quick start

You need [git](https://git-scm.com) 2.42 or later and [Rust](https://rustup.rs). kGraf builds from
source; ready-made downloads are not published yet. On Linux, install the
[system libraries](docs/USAGE.md#install) first. On Windows, you also need
[Git for Windows](https://gitforwindows.org).

**1. Install the two programs.** `kgraf` is the command line. `kgraf-app` is the desktop app.

```bash
git clone https://github.com/Marceux-Croix/kGraf.git
cd kGraf
cargo install --path crates/kgraf-cli
cargo install --path crates/kgraf-shell
```

**2. Look at your code.** This step needs no API key and costs nothing.

```bash
cd /path/to/your/repo
kgraf index
kgraf-app --project .
```

**3. Get your dependencies.** Agents work with the network off, so what your project needs must be on
disk. (On Windows, the network is off only after `kgraf sandbox setup`.) For Rust, run `kgraf deps allow` once. For other languages, install as you normally do, such as
`npm ci`.

**4. Run your first team.** Set the key of a model provider and describe the change in a file.
`<model-id>` is the model's name in your provider's documentation. `--verify` is your test command,
such as `cargo test` or `npm test`. It decides whether a result is good.

```bash
export KGRAF_OPENAI_API_KEY=...
echo "Add a --version flag to the command line, with a test." > task.txt
echo "{}" > prices.json
kgraf orchestrate --route openai:<model-id> --instruction task.txt \
  --prices prices.json --verify "<your test command>"
```

`prices.json` tells kGraf what each model costs, so it can show your spend. An empty `{}` works;
the spend is then shown as unpriced. Your provider bills you for the calls, and kGraf sets no
spending limit, so set one with your provider.

**5. Take the result.** The report at the end names the run. Review its branch, then land it:

```bash
git diff HEAD...kgraf/<run>
kgraf land --run <run>
```

The [usage guide](docs/USAGE.md) walks through each step, and shows how to add more models, run on
a local model and start runs from the app.

## What you get

| | |
|---|---|
| **Models from many providers** | Give a run several models and kGraf spreads the tasks over them. Anthropic, OpenAI, Kimi and a local Ollama server are checked against the real service. Others, such as Gemini, Bedrock, Azure and DeepSeek, are built but not yet checked. [Full list](docs/MODEL-SUPPORT.md). |
| **You choose how much to trust** | An agent may read your project, write the files of its task, and run builds and tests. For anything more, you choose: from "always ask me" to "never ask". Commands you block stay blocked in every mode. |
| **Your branch stays yours** | Work collects on a separate branch. Nothing lands without your yes. |
| **A record of every call** | kGraf logs every model call with its token count, and can show whether the log was changed later. `kgraf spend` adds it up. |
| **Works with what you have** | Reads the `CLAUDE.md`, `AGENTS.md`, `GEMINI.md` and `SKILL.md` files of your other agents, your roadmap and to-do files, and connects to MCP servers (a standard way to give agents tools). |
| **Many languages** | Rust, Python, TypeScript, JavaScript, Go, Java, C, C++, Ruby, C#, PHP and Markdown. |
| **Stop, resume, schedule** | A stopped run continues where it left off. Runs can start on a schedule, while the app is open or waiting in the menu bar or system tray. |

## Good to know

- **Several agents use more tokens than one.** kGraf does not claim to save tokens or money. By
  our own estimate, expect 2.5 to 3 times the tokens, and 3 to 7 times the cost, of a single coding agent
  ([how we got there](docs/decisions/0008-cost-position.md)). What you get for it is parallel work, a
  choice of model for each part, and a check on every result.
- **The sandbox is not equally strong everywhere.** Windows needs a one-time setup. Read the
  [platform notes](docs/USAGE.md#platform-notes) before you let agents run without asking you.
- **Where your code goes.** Only to the AI model providers and MCP servers you set up. kGraf contacts
  package registries if you allow it, and GitHub if you turn on update checks. On Windows, the
  dependency installs you allow can use the network freely. See
  [privacy](docs/USAGE.md#privacy-and-what-lives-where).

## Known issues

kGraf is a work in progress, and parts of it are not stable yet. Commands, settings and saved files
can change between versions. These are the problems you are most likely to meet:

- **Some features have not been tried in real use**, such as starting a run from the app, scheduled
  runs that start from the tray, and changing a run while it works. They pass our tests.
- **Most AI providers have not been tried yet.** Anthropic, OpenAI, Kimi and Ollama have.
- **Planning can take minutes**, above all with a model on your own computer.
- **Some local models cannot use tools**, so a worker stops without changing anything.
- **In a large repository, the plan can miss a folder that matters.** Name the files in your request.
- **An update can leave older runs unreadable.** Finish and land your runs before you update.
- **On Windows, the sandbox has gaps**, and Windows 11 has not been tested.

[All known issues](docs/KNOWN-ISSUES.md) describes each one, with its cause and what you can do. The
[roadmap](ROADMAP.md) lists what is not finished.

## Install

Step 1 of the quick start is the usual way. To build an installable package from this repository:

| System | Script | Result |
|---|---|---|
| macOS | `scripts/package-macos.sh` | `kGraf.app` and a `.dmg` |
| Linux | `scripts/package-linux.sh` | a `.deb` and a tarball |
| Windows | `scripts/package-windows.sh` | an `.msi` and a `.zip` for x64, built on macOS or Linux |

The packages are not signed, so macOS and Windows show a warning when you open them.

## Documentation

| Read | To |
|---|---|
| [Usage guide](docs/USAGE.md) | install kGraf, run it and use the app |
| [Known issues](docs/KNOWN-ISSUES.md) | see what goes wrong today, and what to do |
| [Reference](docs/REFERENCE.md) | look up a command, flag or setting |
| [Model support](docs/MODEL-SUPPORT.md) | see which models work and how well they are tested |
| [Architecture](ARCHITECTURE.md) | understand how kGraf works inside |
| [Design decisions](docs/decisions/README.md) | find out why it works that way |
| [Error codes](docs/ERRORS.md) | look up a `KG-nnnn` code |

The source is a Rust workspace in [`crates/`](crates). The
[crate map](ARCHITECTURE.md#crate-map) says what each part holds.

## Contributing

Bug reports and ideas are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) before you open a pull
request, and [SECURITY.md](SECURITY.md) to report a security problem.

## License and thanks

kGraf is licensed under the [Apache License 2.0](LICENSE). It reuses permissively licensed code
from projects that include codex-rs, container-use, codebase-memory-mcp, aider, Graphiti, litellm,
gitleaks, rerun, rmcp, Haystack and CowAgent. [`third_party/`](third_party) records where each copy
came from, and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) lists every license.
