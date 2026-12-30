# kGraf reference

This page lists every user-facing command, flag, setting and file, and describes the detailed
behavior. Read the [usage guide](USAGE.md) first. It walks through a first run. Internal and
benchmark flags are listed by `--help` only.

Commands are written as `kgraf ...`. `-C <dir>` (or `--root <dir>`) runs a command against
another repository. `-C` and `--help` work on every command. Numbers such as decision 0042
name a record in [`decisions/`](decisions) that gives the reasoning.

## Contents

- [Commands](#commands)
- [Flags of `orchestrate`](#flags-of-orchestrate)
- [Settings, files and precedence](#settings-files-and-precedence)
- [Providers](#providers)
- [How planning and dispatch behave](#how-planning-and-dispatch-behave)
- [Changing a run](#changing-a-run)
- [Stop, resume and records](#stop-resume-and-records)
- [Dependencies, worktrees and landing](#dependencies-worktrees-and-landing)
- [Permissions](#permissions)
- [Desktop app](#desktop-app)
- [Platform details](#platform-details)
- [Network, files and diagnostics](#network-files-and-diagnostics)

## Words used on this page

| Word | What it means here |
|---|---|
| run | One job: your instruction, its plan and the work on it. It has an id. |
| orchestrator (or planner) | The model that plans the run and directs it. Some flags and keys say `planner`. |
| plan, re-plan | The list of contracts. A re-plan is an orchestrator call that changes that list. |
| contract | One task of the plan: an instruction, the files it may write and a check. |
| worker | A model that carries out one contract. |
| attempt | One try by a worker at a contract. |
| round | One model reply in a worker, with the tool calls it asks for. |
| hold, held | kGraf has stopped work on a contract and does not retry it on its own. |
| route | One vendor, protocol (the wire) and address. `route:model` names a model on it. |
| adapter | The kGraf code that speaks one wire. |
| model kind | What a model returns, such as text or a vector. |
| graph | A database of your repository's code and how its parts connect. |
| slice | The part of the graph, with its source, that is relevant to one symbol. |
| work node | An entry in the graph for a piece of work. |
| worktree | A separate checkout of your repository, made by git. Each worker gets one. |
| run branch | The git branch `kgraf/<run>`, where a run collects its work. |
| verify command, check | A command that decides whether work passes. |
| gate | A quality command, such as tests or lint, that runs on merged work. |
| root gate | The last check of the whole merged result. A run completes only if it passes. |
| land | Merge a run's work onto your own branch. |
| lease (write claim) | A running contract's hold on the files it writes, so no other contract writes them. |
| ledger | The record of every model call and its tokens. |
| trace | The run's event log. |
| notice | A message kGraf prints or shows about something that happened. |
| interface contract | An agreed code interface between a contract that writes it and one that uses it. |
| stub | A placeholder version of that code, with the right shape and no real behavior. |
| hand back | A worker returns its unfinished work to the orchestrator. |
| compaction | A worker's history is replaced with a summary so that it has room to go on. |
| triage | One small model call that decides whether a request needs a full plan. |
| decider | A model that answers a question with one of a fixed set of answers. |
| sandbox | A restricted environment that commands run in. |
| orchestrator box | The text box in the desktop app where you type to a run. |

## Commands

### Graph

The **graph** is a database of the repository's code: files, functions, types, their calls,
which files change together, and roadmap items.

| Command | What it does |
|---|---|
| `kgraf index` | Build the graph, or bring it up to date. |
| `kgraf index --dry-run` | Report what would change. Writes nothing. |
| `kgraf index --include-nested` | Also walk nested repositories and git worktrees. They are skipped and named by default. |
| `kgraf index --no-presume` | Skip reading roadmap documents. |
| `kgraf symbol <name>` | Resolve a symbol name to its graph nodes. |
| `kgraf slice <name> --budget N` | Print the symbol's context, sized to N estimated tokens. Default 2000. |
| `kgraf query '<pattern>' --limit N` | Run a structural query. Default limit 50. |
| `kgraf cochange --commits N --oversize-cap N` | Compute which files change together, from git history. Defaults 2000 and 200. |
| `kgraf partners <path> --min-count N --max-commit-size N --limit N` | List the files that change with a path. Defaults 1, no size limit, 25. |
| `kgraf plan` | List presumed work nodes and their state. |
| `kgraf plan --from-roadmap [--source <file>]` | Read roadmap documents into presumed work nodes. `--source` is repeatable. |

Query patterns look like this:

```
kind=function name~^handle
kind=method -calls-> name=parse
kind=struct <-contains- kind=file path~^crates/
```

Only `kgraf index` writes the graph. The other graph commands stop and say so when the graph is
missing or was written by another schema version. A name that matches several nodes is
refused, and the candidates are listed.

`--oversize-cap` limits the work: kGraf skips a commit that touches more files than this, and
the output says so. `--min-count` and `--max-commit-size` filter only what `partners`
prints.

#### What indexing reads

- It skips `target`, `node_modules`, `.git` and similar output.
- It honors the project's `.gitignore` files and `.git/info/exclude`.
- It skips files over 2 MiB and files that are not UTF-8. It prints what it skipped.
- It reads Rust, Python, TypeScript, TSX, JavaScript and Markdown with kGraf's own rules.
- It reads Go, Java, C, C++, Ruby, C# and PHP from each grammar's tags query. A slice marks
  members of these languages as matched by name only.
- It skips installed packages, including any directory that holds a `pyvenv.cfg`.

The graph holds locations (a file path and line span), not source text. Source is read from disk
when a slice is made, and a slice refuses a file that changed since it was indexed. A slice name
can be a bare or dotted name, `Type::method`, a name with a crate or module prefix, or
`path/to/file.rs::name`. A name that matches several nodes gives no slice, and the trace lists the
candidates. Slices work least well for changes that span the whole codebase.

#### Roadmap documents and work nodes

kGraf can read your roadmap documents and show each item of work in the graph, without a model.

A **work node** is an entry in the graph for a piece of work. A **presumed** work node comes from
a roadmap document. kGraf marks it done, partly done or remaining, from what the document says
and what the code holds.

`kgraf index` reads `ROADMAP`, `TODO`, `PLAN`, `MILESTONES`, `BACKLOG` and `TASKS` files
(`.md` or `.markdown`, any letter case, in the root or `docs/`). It makes no model call.
Running it again updates the same nodes. It never duplicates or deletes them, and never
overwrites a node that you changed or that real work took over. With `--from-roadmap`, finding
no roadmap document is an error.

### Run work

| Command | What it does |
|---|---|
| `kgraf orchestrate` | Run the orchestrator on an instruction, or resume a run. See [Flags of `orchestrate`](#flags-of-orchestrate). |
| `kgraf land --run RUN` | Merge a run's verified work onto your branch. See [Landing](#landing). |
| `kgraf worker` | Run one worker in its own worktree. See [Flags of `worker`](#flags-of-worker). |
| `kgraf clean <worktree> [--force]` | Remove a kept or stranded worktree. See [Worker worktrees](#worker-worktrees). |
| `kgraf mirror rebuild RUN` | Write a run's plan into the graph again. See [The plan in the graph](#the-plan-in-the-graph). |
| `kgraf allow mcp__<server>__<tool> [--note TEXT] [--revoke]` | Always allow an MCP tool in this project. See [MCP tools](#mcp-tools). |
| `kgraf instructions scan`, `import <folder>`, `show`, `choose <skill> <hash>` | Gather instruction files and skills. See [Instructions and skills](#instructions-and-skills). |

`kgraf land` flags:

| Flag | Meaning |
|---|---|
| `--run RUN` | The run to land. Required. |
| `--into BRANCH` | The target branch. |
| `--commit SHA` | Land this commit of the run's branch. |
| `--untested` | Land although no gate passed on what lands. |
| `--recover` | Repair a checkout that a land left part way. Conflicts with `--into`, `--commit` and `--untested`. |

### Accounting

The **ledger** is a record of every model call and its tokens. Each row carries a hash of the
row before it (a hash chain), so a changed row can be detected. Cost is worked out
from the ledger and a [prices file](#prices-file).

| Command | What it does |
|---|---|
| `kgraf providers [--verified-only]` | List routes with their vendor, wire, model kinds, how they report token use, and whether that is verified. `--verified-only` keeps the verified ones. |
| `kgraf call --provider R --model M [prompt]` | Make one recorded call. |
| `kgraf spend [--prices FILE]` | Total the ledger. Without prices, or for a model with no price, it says unpriced. |
| `kgraf unreconciled` | List calls whose spend is not known. See below. |
| `kgraf unreconciled resolve <call-id>` | Close one such call with your provider's figures. |
| `kgraf ledger verify` | Walk the hash chain and report the first broken row. Redacted rows are named. |
| `kgraf ledger redact <call-id> --reason TEXT` | Remove a payload captured by accident, such as a secret. The chain still verifies. |
| `kgraf demand` | Compare how much work runs started with and without a saved plan from an earlier run. |

`kgraf call` also takes `--max-tokens N` (default 256) and `--record FILE`, which writes the
exchange as JSON. The credential is never written to that file. Without a prompt, it asks the
model to reply with one word.

#### Unreconciled calls

Sometimes kGraf cannot know what a call cost, for example when it was stopped partway. These
commands list such calls and let you enter the figures from your provider's invoice.

`kgraf unreconciled` lists, with the partial usage recorded for each:

- calls left `unreconciled` or `in_flight`;
- calls shown as `cancelled` that kGraf stopped (a cancel, a deadline or a steer) before the
  provider reported any usage.

The provider may have billed a cancelled call for what it processed before the stop. Its
spend is unknown, not zero.

`resolve` flags:

| Flag | Meaning |
|---|---|
| `--input N`, `--cache-read N`, `--cache-write N`, `--output N`, `--reasoning N` | The usage your provider's invoice shows, counted the way that provider's protocol counts it. A field you leave out keeps the recorded figure. |
| `--no-charge` | The provider billed nothing. Conflicts with the usage flags. |
| `--abandoned` | Required for a call marked in flight. It states that the process that made the call is gone. |

On a route whose input count includes cached tokens, `--input` is the prompt total. On a route
that counts them apart, `--input` excludes cache reads and writes. `--output` excludes
reasoning tokens. A call is resolved once, and there is no bulk form. A call that was cancelled
after usage was reported is already priced at that usage, and `resolve` refuses it.

### Schedules

| Command | What it does |
|---|---|
| `kgraf schedule add <id> --instruction FILE --zone ZONE (--cron EXPR \| --at TIME)` | Add a schedule. |
| `kgraf schedule list [--prices FILE]` | Show schedules, their last run, and why one is disabled. |
| `kgraf schedule remove <id>` | Detach a schedule. Its work node keeps the run history. |
| `kgraf schedule enable <id>` | Clear a disable so the schedule fires again. |
| `kgraf schedule run-now <id> --route route:model --prices FILE` | Run now, the same way `orchestrate` does. |

`add` options:

| Option | Meaning |
|---|---|
| `--zone ZONE` | An IANA time zone such as `America/New_York`. Required. |
| `--cron EXPR` | A recurring pattern with seconds first. `0 0 3 * * *` is daily at 03:00. |
| `--at TIME` | One run at an RFC 3339 instant, such as `2026-09-27T03:00:00Z`. |
| `--missed-policy skip\|run-once` | What to do with occurrences missed while the app was closed. `run-once`, the default, does one catch-up run for all of them. |
| `--node ID` | Attach to an existing work node. Without it, kGraf makes a node `schedules/<id>`. |

`run-now` takes these flags of `orchestrate`: `--route`, `--planner`, `--model-route`,
`--prices`, `--max-items`, `--max-agents`, `--steps`, `--max-tokens`, `--window`, `--verify`,
`--shell-timeout`, `--fetch-deps`, `--no-fetch-deps`, `--warn-rule-conflicts`,
`--no-warn-rule-conflicts` and `--keep-worktrees`. It also takes `--force`, which runs a
disabled schedule. Without `--verify`, it uses the first test command that the project's build
files declare.

The desktop app fires schedules while it runs, including from the tray. A scheduled run that
ends blocked or stopped is recorded as failed.

### Dependencies

| Command | What it does |
|---|---|
| `kgraf deps status` | Show the stored answers, whether dependencies are ready offline, and each missing install with its command. |
| `kgraf deps allow [manager]` | Let kGraf fetch crates.io dependencies (no argument), or run one package manager's missing install, whenever a run needs it. |
| `kgraf deps refuse [manager]` | Never fetch or install. |
| `kgraf deps reset [manager]` | Forget the answer. The next run that needs it asks. |
| `kgraf deps fetch` | Run the cargo fetch now. |
| `kgraf deps install [manager]` | Run the missing installs now, once. Stores nothing. |

The managers are `npm` (also pnpm, Yarn and Bun), `python`, `go`, `maven`, `gradle`,
`dotnet`, `composer` and `bundler`.

After `refuse`, a run that needs the cargo fetch stops before it starts. A run that needs
another install goes on without it and says so.

### Diagnostics and sandbox

| Command | What it does |
|---|---|
| `kgraf diag show` | Print the diagnostics file and its path. |
| `kgraf diag export [--out FILE]` | Write a scrubbed copy that you can share. The default name is `kgraf-diag-export-<ts>.jsonl`, in the current directory. |
| `kgraf sandbox setup [--slots N]` | Windows only. Create the sandbox users and firewall rules. |
| `kgraf sandbox status` | Show what setup created. |
| `kgraf sandbox remove` | Windows only. Undo setup. |

### `kgraf-app`

| Flag | Meaning |
|---|---|
| `--project DIR` | Open that project. Run `kgraf index` there first. Projects you opened before open too. |
| `--config FILE` | Settings file. The default is in the platform config directory. |
| `--no-tray` | Run without a tray icon. Closing the window quits. Schedules run while the window is open when background mode is on, and a failed scheduled run shows a card. |
| `--probe` | Print the graphics adapters and exit. |
| `--force-software` | Accept only a CPU adapter. |
| `--measure SECONDS` | Measure frame timing after the first frame, print a report and exit. |
| `--continuous` | Repaint every frame instead of only on change. |
| `--no-vsync` | Present without vsync. |
| `--screenshot FILE` | Save the window to a PNG, then quit. |
| `--screenshot-after SECONDS` | The delay before the screenshot, after the first frame. Default 3. |

## Flags of `orchestrate`

These flags control one run. The **orchestrator** (or planner) is the model that turns your
instruction into contracts. A **contract** is one unit of work: an instruction, the files a worker may
write, and a check. A **worker** carries out one contract. A **route** is one vendor, wire and
address, and `route:model` names a model on it.

### Models

| Flag | Default | Meaning |
|---|---|---|
| `--route route:model` | required | A worker route. Repeatable. Workers rotate across routes. |
| `--planner route:model` | first `--route` | The orchestrator's model. |
| `--model-route kind=route:model` | none | A route for another [model kind](#other-model-kinds). Repeatable. |
| `--consult point=route:model` | none | Also ask a decider about a decision. See [Consulting a decider](#consulting-a-decider-at-triage). |
| `--routing rotation\|fitness` | `rotation` | `rotation` rotates workers across routes. `fitness` sends contracts that depend on each other to one vendor and picks each worker's model by measured cost per satisfied task. |
| `--reasoning [SCOPE=]LEVEL` | unset | See [Reasoning level](#reasoning-level). Repeatable. |
| `--planner-reasoning LEVEL` | unset | The same as `--reasoning planner=LEVEL`, with `off`, `low`, `medium` or `high`. Setting both is refused. |
| `--rate-limit ROUTE=RPM[/BURST][@MAX_WAIT_MS]` | none | Limit one route's calls per minute, shared by the orchestrator and workers. A call that would wait longer than `MAX_WAIT_MS` (default 60000) fails. Repeatable. |

### Instruction and run

| Flag | Default | Meaning |
|---|---|---|
| `--instruction FILE` | | The instruction text, used as written. Conflicts with `--resume`. |
| `--prices FILE` | required | The [prices file](#prices-file). |
| `--run ID` | `run-<unix seconds>` | The id of a new run. |
| `--resume RUN` | | Continue a run from its record. |
| `--change FILE` | | With `--resume`: reopen the run with a change. See [Changing a run](#changing-a-run). |
| `--edit FILE` | | With `--resume`: reopen the run with its instruction as you edited it. |
| `--from-run RUN` | | With `--instruction`: start a new run from a copy of RUN's plan. |
| `--interactive` | off | Read notes, `?` status questions and y or n answers from the terminal during the run. |
| `--corpus` | off | Plan from the repository's documents and code. See [Start from existing documents](#start-from-existing-documents). |
| `--approve PLAN_ID`, `--accept-command NAME`, `--correction TEXT`, `--interpret-budget N` | | Used with `--corpus`. |

With `--interactive`, a note is acknowledged as soon as it is saved, and a status question is
answered, even while the run waits on an orchestrator call.

### Checks and gates

A **verify command** decides whether one attempt passes. A **gate** is a quality command, such
as tests or lint, that runs on the merged result.

| Flag | Default | Meaning |
|---|---|---|
| `--verify CMD` | `cargo test --workspace` | The acceptance command for each attempt. |
| `--gate-command CMD` | discovered | A quality gate. Repeatable. |
| `--gate-timeout SECS` | 1800 | Longest one gate run or one `--verify` run. |
| `--retry-gate NAME` | | With `--resume` and `--gate-note TEXT`: run a held or failed gate again, with a fresh allowance of fix attempts. |
| `--waive-gate NAME` | | With `--resume` and `--gate-note TEXT`: skip (waive) a held or failed gate. |
| `--contract-checks` | off | Experimental. See [Interface checks](#interface-checks). |
| `--check-timeout SECS`, `--check-compile-timeout SECS` | 600, 600 | Limits for one interface-check test run and compile. |
| `--interface-review` | off | Before an attempt that produces an interface counts as verified, a model from a different vendor, on a consumer's route, reviews it. The finding is advice only. |
| `--own-checks`, `--no-own-checks` | off | See [A contract's own check](#a-contracts-own-check). |
| `--zero-test-plans`, `--no-zero-test-plans` | off | Apply the [zero-test rule](#checks-that-select-no-test) to every contract. |

Without `--gate-command`, kGraf looks for the project's commands (Cargo, the npm `test`
script, pyproject, or a Makefile `test` target). A project with none has no gate.

### Limits and parallelism

| Flag | Default | Meaning |
|---|---|---|
| `--max-items N` | 4 | Work items in flight at once. |
| `--max-agents N` | 8 | Live workers at once, parallel attempts included. |
| `--steps N` | 30 | Rounds in one block for each worker. See [Run limits](#run-limits). |
| `--max-checkpoints N` | 10 | The most blocks a worker may be granted. |
| `--max-tokens N` | 16,384 | Output cap of one worker reply. |
| `--planner-max-tokens N` | 32,768 | Output cap of one orchestrator call. An answer cut off at the cap fails and names this flag. |
| `--window N` | 128,000 | Context window assumed for models, in tokens. |
| `--point PCT` | measured, else 80 | Compaction point: the share of the window, 5 to 95 percent, at which a worker stops and hands over to a new one. |
| `--answer-wait SECS` | measured | How long a worker's question waits for the orchestrator, 30 to 1800. |
| `--shell-timeout SECS` | 600 | Longest one worker shell command. |
| `--time-limit SECS` | none | Wall-clock budget for the run. See [Time limit](#time-limit). |

When `--answer-wait` is not set, kGraf works it out for each call: twice the 95th percentile of
the orchestrator model's recent latencies, between 120 and 900 seconds, or 300 seconds with too
little history. An answer that arrives later still reaches the worker at its next round. A
shell command that passes `--shell-timeout` has its process group killed, and its output so
far is kept. The flag wins over `shell_timeout_secs` in `.kgraf/worker.json`.

### Planning options

| Flag | Default | Meaning |
|---|---|---|
| `--plan auto\|full` | `full` | `auto` sizes the instruction first. See [Small requests](#small-requests). |
| `--early-start`, `--no-early-start` | off | With `--plan auto`, start a worker beside the sizing call. See [Early start](#early-start). |
| `--plan-streaming`, `--no-plan-streaming` | off (on in the app) | Start the first ready contract while the plan is still arriving. See [Start work while the plan streams](#start-work-while-the-plan-streams). |
| `--concurrent-planner`, `--no-concurrent-planner` | off | Keep other work moving during orchestrator calls. See [Planner calls during a run](#planner-calls-during-a-run). |
| `--cache-layout`, `--no-cache-layout` | off | Lay out change requests for the provider's prompt cache. See [Prompt cache layout](#prompt-cache-layout). |
| `--no-collapse-chains` | off | Keep chains of contracts as the orchestrator wrote them. See [Chains of contracts](#chains-of-contracts). |
| `--early-nonparty` | off | Dispatch order. See [Dispatch order](#dispatch-order). |

### Live changes, shared servers and other behavior

| Flag | Default | Meaning |
|---|---|---|
| `--live-changes`, `--no-live-changes` | off | Apply what you type to the running plan. See [Change a run while it works](#change-a-run-while-it-works). |
| `--local-priority`, `--no-local-priority` | off | Answer you first on a shared local model server. See [A shared local server](#a-shared-local-server). |
| `--local-slots N` | unknown | The local server's parallel slots. |
| `--interactive-reserve`, `--no-interactive-reserve` | off | Keep one request free for you on a rate-limited route. See [Rate-limit reserve](#rate-limit-reserve). |
| `--sessions true\|false` | true | Give every agent the session tools `ask_user_question`, `spawn_subagent`, `send_message` and `request_connection`. |
| `--keep-worktrees` | off | Keep every worker's worktree and build output. |
| `--fetch-deps`, `--no-fetch-deps` | ask | Answer the [dependency](#dependencies-1) question for this run only. |
| `--warn-rule-conflicts`, `--no-warn-rule-conflicts` | off | Warn when your verify or gate command runs a program that your rules block for workers. The command still runs. |

The permission flags (`--permission-mode`, `--allow`, `--allow-path`, `--deny`, `--ask`,
`--permissions-file`, `--plan-review`, `--approve-plan`, `--script-constructs` and
`--container-sandbox`) are in [Permissions](#permissions).

### Time limit

`--time-limit SECS` tells a run to finish within a fixed amount of real time. Use it when a run
must not go on for longer than you can wait.

The time counts from when the run opens. Without the flag, kGraf holds no time back.

**What you see.**

- Every worker gets the time that is left as its deadline. A worker stops between rounds when its
  next round would not end in time. kGraf expects the next round to take as long as the longest of
  the last three.
- kGraf still checks the files that a stopped worker leaves, as they are.
- No new attempt starts when the time left is shorter than one round. A notice says so, and the run
  ends with what it has.

**Time kept for checking and merging.** kGraf keeps part of the limit for verification, merge and
the gate. This is the **reserve**.

- At first the reserve is the last tenth of the limit, at most 120 seconds.
- After the project has earlier runs, kGraf uses their timings. The trace records how long each
  verification, gate and merge took. The reserve is the longest recent total, plus a quarter and
  2 seconds. It is never less than the tenth and never more than half the limit.
- A project with no earlier run is timed at the start. The gate commands run once on the run branch
  in a temporary worktree, with no model, for at most half the limit. The reserve is twice their
  time. The trace records this as a `gate` record with id `check-probe`. The first attempt waits for
  this timing for at most the fixed tenth.
- A verification during the run raises the reserve for attempts that start after it.

**Orchestrator calls that can be skipped.** Some orchestrator calls are optional, such as questions about
interfaces and re-plans. The orchestrator may use 30 percent of the limit for them. kGraf does not
make such a call if it would start past that share, or is expected to end past it. Then:

- Interface links between contracts go unchecked, with a notice.
- A held plan is not planned again. Its failing checks are dropped with a notice, and the contracts
  run.

The first plan is never skipped.

**Rare cases.**

- A round still running at the deadline is cut, and its call is recorded as cancelled.
- A round can be stuck on something other than its model and tool calls, such as writing the
  transcript. It is stopped at the run's limit. Its tool calls are stopped first, then the round is
  dropped.
- A cancelled call that was already sent has unknown spend. A call that was never sent is recorded
  at zero.
- If writing the transcript stalled, the worker's last events are missing from its transcript. A
  notice says so.
- A run that still ends past its limit says by how much and why, in a notice and a `limit_overrun`
  trace record. A notice names a worker that stopped past its deadline, with the milliseconds.
- When no further attempt can start, the files a stopped worker leaves are the only result for that
  contract. A check that cannot fail then accepts them too, with a notice. That verification is
  stopped at the limit if it would run past it, and the verdict says so.
- One round, for the rule on new attempts, is the last measured round of the fastest route. With no
  measurement, it is 15 seconds or 5 percent of the limit, whichever is larger.
- The trace records `time_limit` events with the actions `worker_stopped`, `tree_verified`,
  `attempt_refused` and `limit_overrun`.

### Interface checks

`--contract-checks` makes kGraf test the code interface between two contracts before any worker
starts. Use it when one contract builds code that another calls, and a mismatch would cost a lot.
It is experimental.

The orchestrator writes **interface contracts**: the code interface that one contract produces and
another uses. kGraf checks each one in the sandbox before the first worker starts:

- the code compiles against a **stub**, a placeholder with the right shape and no real behavior;
- the tests fail against the stub;
- the tests pass against a reference, a sample solution that the orchestrator writes;
- both sides agree to the interface.

A worker may challenge an interface.

The orchestrator is asked for an interface only where the producing contract writes a source file, and
at most twice. If a check still fails after the plan's one re-plan, kGraf drops it with a notice,
and the contracts run. Interface contracts carry whole files, so a run with them may need a higher
`--planner-max-tokens`.

### Dispatch order

`--early-nonparty` lets contracts that are ready start before contracts that still have interface
steps to do. Use it with `--contract-checks` when ready work waits behind those steps.

A contract with an interface may still need both sides to agree, or its stub merged, before it can
start. These steps run one contract at a time, so a ready contract can wait behind them. With the
flag, the ready contracts start first.

A contract keeps its place in line while its interface checks are still running, or when they have
passed and its stub is merged. The order you chose and each contract's own checks do not change.

Routes are handed out in start order, so a contract can get a different route than it would without
the flag. The run file key is `early_nonparty`. The run record does not keep it, so give the flag
again with `--resume`.

## Flags of `worker`

`kgraf worker` runs one worker on a brief. It works in `.kgraf/workspaces/`, commits its work to
`refs/kgraf/attempts/<worker>-<n>`, and never merges. `--help` also lists `--ledger`,
`--worker`, `--task` and the other internal flags.

| Flag | Default | Meaning |
|---|---|---|
| `--provider ROUTE`, `--model ID` | required | The route and model. |
| `--brief FILE` | required | The instruction text. |
| `--slice SYMBOL` | none | Add a symbol's graph slice to the worker's context. Repeatable. Needs `kgraf index` first. |
| `--budget N` | 12 | Rounds in one block. |
| `--max-checkpoints N` | 10 | The most blocks. |
| `--max-tokens N`, `--window N`, `--point PCT` | as `orchestrate` | Same meaning. A worker uses at most 100,000 tokens of the window. |
| `--reasoning [SCOPE=]LEVEL` | unset | Scopes are `worker`, `worker_round` and `worker_compaction`. |
| `--mode complete\|stream` | `complete` | `stream` needs an adapter that streams. |
| `--events FILE` | `.kgraf/worker-<id>.jsonl` | Where the transcript goes. A new run needs a new file. |
| `--resume FILE` | | Continue from a transcript and append to it. |
| `--base REV` | `HEAD` | Where the worktree starts. |
| `--integration-branch NAME` | checked-out branch | The branch whose attributes the commit step reads. |
| `--config FILE` | `.kgraf/worker.json` | Worker configuration, including MCP servers. |
| `--shell-timeout SECS` | 600 | Longest one shell command. |

## Settings, files and precedence

### Files

| File | What it holds |
|---|---|
| `.kgraf/run.json` | Run settings for one project. The desktop app reads it. |
| `.kgraf/worker.json` | Worker configuration: `mcp_servers`, `build_commands`, `shell_timeout_secs`. |
| `settings.toml` | Your settings, for all projects. The app and the command line share it. |
| `permissions.toml` | Your permission rules, for all projects. |
| prices file | What each model costs. |

`settings.toml` and `permissions.toml` are in kGraf's per-user configuration directory.
`KGRAF_SETTINGS_PATH` points the command line at another settings file.
`KGRAF_PERMISSIONS_PATH` or `--permissions-file` points at another permissions file.

### Precedence

A value comes from the first source that sets it:

| Order | Source | Applies to |
|---|---|---|
| 1 | Command-line flag | the command |
| 2 | Key in `.kgraf/run.json` | runs the desktop app starts, for that project; it counts as a flag there |
| 3 | User setting in `settings.toml` | every run |
| 4 | Built-in default | every run |

**The command line never reads `run.json`.** For `kgraf orchestrate`, the order is the flag, the
user setting, then the default. `kgraf schedule run-now` ignores the `plan_mode` and
early-start settings and plans in full. It takes the `live_changes`, `local_priority`,
`local_slots` and `interactive_reserve` user settings, since it has no flag for them.

A setting outside its range, or not a whole number, stops the command and names the key. Each
command prints the effective limits, and where each came from, as `limits` lines on standard
error.

### `run.json`

`run.json` holds the `orchestrate` flags as JSON with snake_case keys. `routes` and `prices` are
required. Unknown keys are refused. `worktrees` is refused too: the Settings switch decides it.

```json
{
  "routes": ["kimi:<model-id>"],
  "prices": "prices.json",
  "model_routes": ["embedding=openai:text-embedding-3-small"]
}
```

A project with no `run.json` uses the routes you add in the app under Settings > Providers, with
the prices in `.kgraf/prices.json`. The app creates that file as `{}` when it is missing. A
`run.json` replaces those routes entirely.

### Run limits

These limits stop a worker or a call from running on forever. Raise them for large tasks.

Six limits have a slider in the app under Settings > Runs and a key in `settings.toml`.

| Limit | `settings.toml` key | Range | Flag | Default |
|---|---|---|---|---|
| Rounds in one block, per worker | `rounds_per_worker` | 4 to 200 | `--steps` (`orchestrate`, `schedule run-now`), `--budget` (`worker`) | 30 orchestrated, 12 for `kgraf worker` |
| Most blocks a worker may be granted | `max_checkpoints` | 1 to 50 | `--max-checkpoints` | 10 |
| Worker reply output cap (tokens) | `worker_max_tokens` | 1,024 to 131,072 | `--max-tokens` | 16,384 |
| Orchestrator call output cap (tokens) | `planner_max_tokens` | 4,096 to 131,072 | `--planner-max-tokens` | 32,768 |
| Context window assumed (tokens) | `context_window` | 8,192 to 1,000,000 | `--window` | 128,000 |
| Answer wait (seconds) | `answer_wait_secs` | 30 to 1,800 | `--answer-wait` | measured per call |

A single worker uses at most 100,000 tokens of the window. A reply cap above what the model
supports is lowered for the run, and the run says so on a `clamped` line.

#### Blocks and progress

A worker that is getting somewhere gets more time, and one that is stuck is stopped.

A **block** is a set of rounds. Near the end of a block, kGraf checks what the worker did. It
looks for changed files, better results in the worker's own tests or builds, and no bad pattern.
A bad pattern is the same error repeated, failed patches piling up, or the same call with the
same result. A worker that makes progress gets another block, up to `max_checkpoints`. Two blocks in a row
without progress end the attempt as stuck. kGraf never reads what the model says about its own
progress. With `max_checkpoints` at 1, the round limit is fixed.

A block of 9 rounds or more also has one early check, a third of the way in (round 10 of 30). kGraf
speaks up if the worker has changed no file and improved no check, or repeats a failure. It tells
the worker once to write its best attempt now, or to report what blocks it. This check never ends
the attempt.

When an attempt ends before verification (out of rounds, stuck or stalled), the next attempt is
told what stopped it and what it tried: the files it wrote and the commands it ran, each with
its exit status and, for a failure, its error line. Repeated commands are listed once with a
count. The list is built without a model call and is capped at about 1,500 tokens, dropping the
oldest lines first. Only the previous attempt's list is carried.

### Compaction point

A model can only read a limited amount at once (its context window). The compaction point sets how
full that window may get before kGraf steps in, so that a long task does not overflow it. Lower it
if workers lose track late in long tasks.

The **compaction point** is a percentage of the window. When a worker reaches it, one of two things
happens:

- Usually the worker **hands back**. It returns the unfinished part to the orchestrator, which makes
  it a new, smaller contract (a child contract).
- Otherwise kGraf **compacts** the worker. It makes one recorded model call that summarizes the work
  in a fixed format, and the worker goes on with the summary.

kGraf compacts instead of handing back when it would refuse the child contract. It also does so when
the child would be too big to start within the planned size for a contract, which is half the
compaction point.

After a compaction, the earlier events stay in the transcript. The worker can read them with the
`recall_history` tool, and the summary lists the files it already read. Separately, kGraf hides old
tool outputs on every request.

The app slider runs from 5 to 95 percent and defaults to 80. A `point` key in `run.json` wins over
the slider. The command line takes `--point`.

**Rare cases.**

- A worker is compacted again only if it made progress since the last time, and only a limited number
  of times.
- A worker may hand back, get no child contract, and have changed files. kGraf then checks its work
  as it is. A pass merges it. A failure keeps the contract held, and kGraf says so.
- The point is judged on the token counts that the provider reports. Before the first report, kGraf
  only estimates, and the estimate runs high. So a worker whose brief is estimated past the point
  still runs its first round, and its transcript records both numbers. kGraf refuses a brief only
  when the estimate reaches the whole window.

### Reasoning level

Some models can think more or less before they answer. `--reasoning` sets how much on each call.
Repeat it for more scopes.

| Form | Applies to |
|---|---|
| `--reasoning LEVEL` | every call |
| `--reasoning SCOPE=LEVEL` | a group (`planner`, `checks`, `worker`) or one call kind (`decompose`, `worker_round`, and others that the ledger records in `call_kind`) |

The levels are `unset`, `off`, `low`, `medium` and `high`. `unset` is the default: kGraf sends no
field and the model's own default applies. The most specific scope wins.

kGraf sends `off` only on a wire where it has verified that `off` turns reasoning off, and it
checks every answer. It refuses `low`, `medium` or `high` before any call if that level was
measured to have no effect on the route. If the level was never measured there, kGraf sends it,
and the run says `UNVERIFIED`. See "Reasoning level by
route" in [MODEL-SUPPORT.md](MODEL-SUPPORT.md).

The same settings go in `run.json` as a `reasoning` object and in `settings.toml` as a
`[reasoning]` table.

### Prices file

A JSON object from model name to five rates, in micro-dollars per million tokens (3,000,000 is
$3.00):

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

The numbers are examples, not real rates.

- `orchestrate` and `schedule run-now` require the file. `spend` and `schedule list` accept it.
- kGraf uses it only to show and record cost. kGraf sets no spend limit: set one in your
  provider's console.
- A model with no entry still runs. Its spend is shown as unpriced, never as zero. `{}` is a
  valid file.
- A key written `<model>@<route>` applies to calls on that route and wins over the model's own
  entry. Azure routes are priced only in that form, because a deployment name is your own
  choice.

## Providers

`kgraf providers` lists the routes. [MODEL-SUPPORT.md](MODEL-SUPPORT.md) says which routes and
model kinds have run against the live service (VERIFIED) and which are built but untested.

### Keys and local servers

Each route reads its key from its own environment variable, `KGRAF_<ROUTE>_API_KEY`, with the
route id in upper case and `-` written as `_`. Routes that share a vendor key share a variable:
`kimi` and `kimi-anthropic` read `KGRAF_KIMI_API_KEY`, and `kimi-code` reads
`KGRAF_KIMI_CODE_API_KEY`. Set keys in your own shell. Vertex AI and Bedrock also read cloud
credential files.

The local routes (`ollama`, `llama-cpp`, `systemone`, `tei`) take no key. Set
`KGRAF_<ROUTE>_BASE_URL` to an `http://` or `https://` URL to move one. Only routes that take no
key can be moved this way.

| Route | Default address |
|---|---|
| `ollama` | `http://localhost:11434/v1` |
| `llama-cpp`, `tei` | `http://localhost:8080/v1` |
| `systemone` | `http://localhost:8000` |

Every local route in a run must accept a connection when the run starts. Otherwise the run fails
before it builds anything.

### Encryption in transit

kGraf encrypts everything it sends to providers, using methods chosen to also resist future
attacks where the server supports them.

Every connection kGraf makes to a model provider, an MCP server or the update check uses one TLS
profile ([decision 0103](decisions)):

- **TLS 1.3 only.** A server that cannot do TLS 1.3 is not reached over TLS 1.2. Its calls fail,
  and the error says that the server does not support TLS 1.3.
- **One cipher suite:** `TLS13_AES_256_GCM_SHA384`.
- **Key exchange, in order of preference:** `X25519MLKEM768` (a post-quantum hybrid),
  `secp384r1`, `X25519`. The server chooses. With a classical group, traffic recorded today
  could be decrypted later by a quantum computer.

#### The key exchange notice

When a run starts, kGraf opens a test connection (a TLS handshake, which sets up the encryption) to
each `https://` host that the run's routes use, once per host. It sends no request, so this makes no
API call and costs nothing. The run never waits for these connections. Each result is a notice when
it arrives (usually within a second), written to the trace and listed in the run report:

```
notice     TLS to api.anthropic.com (route `anthropic`): TLS 1.3, TLS13_AES_256_GCM_SHA384, key exchange X25519MLKEM768 (post-quantum hybrid).
```

| The notice says | Meaning |
|---|---|
| `Warning:` and a classical group | The server chose a classical group. The run goes on. |
| `Warning:` and that calls will fail | No TLS 1.3, or no common cipher suite or group. |
| not checked | The host did not answer within 5 seconds, its address could not be worked out (Bedrock with no AWS region, say), or the run ended first. The route's first call reports its own error. |

The Bedrock runtime endpoint in us-east-1 chose `X25519` when measured on 2026-12-04. If your
prompts and code must stay confidential for years, use a route whose notice shows
`X25519MLKEM768`. Local `http://` routes have no TLS and are not checked.

### AWS Bedrock

Route `bedrock` (Converse API). It is untested. Credentials, in order of precedence:

```
export AWS_BEARER_TOKEN_BEDROCK=...       # a Bedrock API key
# or access keys
export AWS_ACCESS_KEY_ID=...
export AWS_SECRET_ACCESS_KEY=...
export AWS_SESSION_TOKEN=...              # only for temporary keys
export AWS_REGION=us-east-1               # or AWS_DEFAULT_REGION
```

kGraf also reads a profile with static keys (`AWS_PROFILE`) from `~/.aws/credentials`, or from
the file that `AWS_SHARED_CREDENTIALS_FILE` names. A profile that needs SSO, role assumption, a
credential process or web identity is refused. Export temporary keys instead. The model id is the
Bedrock model id or inference profile id.

### Google: Gemini and Vertex AI

| Route | Reaches | Credential |
|---|---|---|
| `gemini` | Gemini through `generateContent` | `KGRAF_GOOGLE_API_KEY` |
| `vertex-gemini` | Gemini on Vertex AI | Vertex settings |
| `vertex-anthropic` | Anthropic models on Vertex AI | Vertex settings |

All three are untested. The `google` route is Gemini's OpenAI-compatible layer, which ignores
parameters it does not support. Use `gemini` to control thinking.

```
export KGRAF_VERTEX_CREDENTIALS=adc       # or metadata, gcloud, or a service-account key file path;
                                          # if unset, GOOGLE_APPLICATION_CREDENTIALS is used
export KGRAF_VERTEX_PROJECT=my-project    # optional with a key file
export KGRAF_VERTEX_REGION=us-east5       # or global; there is no default
```

`adc` reads the key file that `GOOGLE_APPLICATION_CREDENTIALS` names, or else the gcloud user
credentials file. `metadata` asks the metadata server. `gcloud` runs
`gcloud auth print-access-token`. Where a `KGRAF_VERTEX_*` variable is unset, kGraf reads
`GOOGLE_CLOUD_PROJECT` (or `GCLOUD_PROJECT`) and `GOOGLE_CLOUD_LOCATION` (or
`GOOGLE_CLOUD_REGION`).

### Azure OpenAI

Routes `azure-openai` (Chat Completions) and `azure-openai-responses`. Both are untested.

```
export KGRAF_AZURE_OPENAI_API_KEY=...
export KGRAF_AZURE_OPENAI_RESOURCE=my-resource     # the name alone
export KGRAF_AZURE_OPENAI_API_VERSION=v1           # the Responses route takes v1 only
export KGRAF_AZURE_OPENAI_DEPLOYMENTS=my-chat=gpt-4o-2024-08-06
kgraf call --provider azure-openai --model my-chat
```

The model you pass is the deployment name. `KGRAF_AZURE_OPENAI_DEPLOYMENTS` maps each
deployment to the exact model string the service returns, date suffix included. A reply that
names another model stops the call and leaves its spend unreconciled. Price a deployment with a
`<deployment>@azure-openai` entry.

### Other model kinds

A **model kind** is what a model returns. `--route` and `--planner` are always generative
(text and tool calls). Declare any other kind with `--model-route kind=route:model`, or
`model_routes` in `.kgraf/run.json`.

| Kind | Returns | Tool | Served by |
|---|---|---|---|
| `embedding` | a vector per text | `embed` | `openai`, `google`, `llama-cpp`, `ollama`, `tei`, Azure routes |
| `rerank` | a score per document | `rerank` | `together`, `llama-cpp`, `tei` |
| `typed-decision` | a value in a declared answer space | `decide` | `systemone` |

```
kgraf orchestrate --route kimi:<model> --prices prices.json --instruction task.txt \
  --model-route embedding=openai:text-embedding-3-small \
  --model-route typed-decision=systemone:jev-latest
```

A route added with `--model-route` runs no worker. The orchestrator is told which routes exist and
may call their tools while it plans. Every worker gets the tools too. Nothing calls them by default.
Every call is a ledger row. A route that does not serve the kind you name is refused. kGraf never
switches to another route.

#### System-One models

A System-One model answers typed questions about a state you give it, over the `/v1/systemone` wire.
Start a server that answers `POST /v1/systemone` at `http://localhost:8000`, then declare the route.
The server's default model alias is `jev-latest`. The route sends no credential. kGraf refuses an
answer that is not in the declared set of answers. A typed answer is not a verified answer.

#### Consulting a decider at triage

You can have a second model give its opinion on one decision, so that you can see how often it
agrees. It does not change what the run does. Use it to judge a decider before you rely on one.

A **decider** is a model that answers with one of a fixed set of answers (model kind
`typed-decision`). The one decision it can be asked about is **triage**: the call of `--plan auto`
that decides whether a request needs one worker or a full plan (see
[Small requests](#small-requests)). Use `--consult triage=route:model`, or `consult` in
`.kgraf/run.json`:

```
kgraf orchestrate --route kimi:<model> --prices prices.json --instruction task.txt \
  --plan auto \
  --model-route typed-decision=systemone:jev-latest \
  --consult triage=systemone:jev-latest
```

```json
{
  "model_routes": ["typed-decision=systemone:jev-latest"],
  "consult": ["triage=systemone:jev-latest"]
}
```

Each time kGraf asks the decider is one **consult**. **The decider's answer changes nothing in the
run.** kGraf asks it the same question as the triage call, about the request and its named files:
"one worker" or "a full plan". It records both answers. The triage call's answer decides.

- Each consult writes a `triage` trace record with step `consult`. It holds the decider's choice,
  probability and confidence, the triage answer, whether they agree, and the milliseconds. It also
  holds the running count for that route on this repository (agreed, disagreed, failed).
- Each consult is one ledger row of kind `decide`, counted against the orchestrator and charged to
  the run. A local decider is unpriced.
- A decider that fails or is late adds a notice and a trace record with the reason.
- The count is kept per `route:model`. kGraf cannot tell that a server now serves a new model under
  the same alias. Name the model so that the count stays meaningful.
- With no `consult` entry, nothing is consulted. `kgraf schedule run-now` takes no `--consult`.

**Rare cases.**

- The deadline is the triage call's own, at most 5 seconds. After it, kGraf cancels the consult, and
  its ledger row is closed as cancelled. The triage answer waits for the consult until then at most.
- kGraf refuses these at the start: a route not declared with `--model-route typed-decision=...` in
  the same run, a route of another kind, an unknown decision point, or one point named twice.

## How planning and dispatch behave

### The sequence

1. **Setup.** The run indexes the working tree, checks dependencies and checks that each local
   route answers.
2. **Plan.** The orchestrator splits the instruction into contracts. A malformed answer is asked
   for again, at most twice.
3. **Dispatch.** Workers run in parallel, each in its own worktree and sandbox, each fed from
   graph slices.
4. **Verify.** Each attempt runs the `--verify` command. An attempt that changed none of its
   contract's declared files is not verified, even if the command passes.
5. **Merge.** Verified work merges onto `kgraf/<run>`. The gates run, and `--verify` runs again on
   the merged result. This last run of the whole command is the **root gate**. The run completes
   only when it passes.

An attempt that changed no file is also refused when a Rust file it was to write holds only
placeholder bodies.

When `--verify` is a whole-suite runner that kGraf recognizes (`cargo test --workspace`,
`pytest`, `go test ./...`, `npm test`, `mvn test`, `gradle test` and others), each contract is
first checked on the tests of its own files only. A check that fails only because other
contracts have not merged yet is left to the root gate.

### While workers run

**Write claims.** Two workers never write one file at the same time. Before a contract starts, it
claims all the files it writes at once, so two contracts cannot block each other forever. A contract
waits when a running one holds one of its files. A worker that cannot run never holds files that
another waits on.

**What is committed.** kGraf commits the worker's change. It checks that the commit touches only
files the contract may write, and merges only that commit. Lockfiles, caches, build output and
compiled files are left out with a notice. A check that changes committed files fails verification.

**Route faults.** If kGraf cannot reach a route, it leaves that route out for a waiting time that
doubles with each failure. The attempt does not count against its contract. After three faults in a
row with no other route, the contract is held.

**Merge conflicts and trial merges.** If git reports a conflict when work is merged back, kGraf
starts a worker to resolve it. While two or more contracts are running, kGraf also tries merging
their work every 60 seconds. It merges each onto the run branch, and in pairs. It runs the gate
commands on the merges that are clean. It records in the run record both text conflicts and merges
that break the gate commands. A trial never delays or cancels a merge. It takes one work-item slot,
like a gate, and no setting turns it off.

**Quality gates.** Every group of contracts in the plan has a gate. It runs on one fixed commit, so
merging never stops for it. A failing gate stops new work from starting, does not cancel running work,
and opens a fix contract. A failing gate below the root is run again at the commit the run started
from. If it fails there too, it is **inconclusive**: it stops nothing, and the root gate decides.

**Agent messages.** Messages between a pair of agents are kept in one file under `docs/agent-comms/`,
committed to the run branch.

**Secrets.** kGraf removes the secrets it knows from text sent to a model. Build and test output
is also searched for text that looks like a secret. So is all text that is saved or shown.

### Chains of contracts

When the orchestrator splits work into steps that must run one after another, the split saves no time.
kGraf usually joins such steps into one contract, which you see in the run's notices.

A **chain** is a series of contracts where each one waits for the one before it. By default, kGraf
makes a chain into one contract when all its steps run on one route and one worker can carry it.
Each split would cost an interface and an agreement step. The trace holds a `chain_collapsed`
record.

Two steps stay separate when both of these are true:

- The first step writes source code that an interface can check.
- Both steps are large: each step's instruction and code are at least a quarter of the planned size
  for one contract on that route.

The first step's interface stub then lets both start at once. A trace notice names the two steps and
the reason. The rest of the chain on either side is joined as usual.

kGraf keeps the plan as the orchestrator wrote it:

- with `--plan-review`;
- with an order that you chose;
- with `--no-collapse-chains`;
- when there are several routes and the steps are not all set to one route.

The run file key is `collapse_chains` (set it to `false`). The run record does not keep it, so give
the flag again with `--resume`.

### Small requests

With `--plan auto`, a small request goes straight to one worker, with no planning call. Use it for
quick fixes that name the file to change. In the app, the switch is Settings > General > "Run small
requests without a plan".

kGraf first sizes your instruction by fixed rules, with no model call:

| Size | When |
|---|---|
| small | All of: at most 400 characters; one sentence or one list item; one or two named files that exist or sit in an existing directory; no roadmap phase or decision named; no other contract holding a lease on a named file. |
| large | Any of: over 1,500 characters; three or more sentences or list items; four or more named files across two or more top-level directories; a roadmap section named. |
| neither | One **triage** call decides: reasoning off, at most 64 output tokens, never asked again. |

A **lease** is a running contract's claim on a file it writes.

A small request, or one that triage answers "one", becomes one contract:

- Its instruction is yours, word for word.
- It may write the named files and the other files of their package.
- Its check is `--verify`, narrowed to the tests of the files it writes.

Large requests are planned in full. So are requests that triage answers "split".

A request that names no file is never small, because its contract would have no files to write. It
goes to triage, or is planned in full when it is large.

**Rare cases.**

- The package limit is 64 files. Past it, the contract may write only the named files. A write
  outside them needs a grant from the permission mode.
- A triage call that fails, or answers with anything but the JSON asked for, leads to a full plan.
  kGraf prints a notice.
- The triage call has a deadline: twice the planner route's 90th percentile time (measured, or a
  default), at most 30 seconds and at most the time the run has left. Past it, the call is cut and
  recorded as cancelled, the request is planned in full, and kGraf prints a notice.
- A file name with no directory, such as `config.rs`, counts only when exactly one indexed file has
  that name. A dotted word such as `Node.js` or `self.plan` is not a file, and sends the request to
  triage.
- A **workflow template** is a saved plan shape from an earlier run whose work passed. If a verified
  one-step template writes exactly the named files, it answers "one" with no call. A run started this
  way is not saved as a new template.

#### Checks that select no test

Sometimes the narrowed test command runs no test at all. kGraf then does not count the contract as
verified until the root gate passes.

This applies when a narrowed `cargo test` selects no test and no dependent package's check runs
beside it. The tests that kGraf recognizes are a file under `tests/`, a `#[test]`, `#[tokio::test]`,
`#[rstest]`, `proptest!` or a doctest. kGraf marks the contract unverified (`scoped_check_vacuous`).
The mark clears when the root gate passes on a commit that holds its merge, and a notice says so.

This rule covers only the contract of a small request. `--zero-test-plans` (Settings > General >
"Hold planned work that no test checks") applies it to every contract. Then every pass of the root
gate clears the marks of the contracts merged in that commit.

#### The root gate of a small request

The full check still runs, but in the background, after the worker's change is verified. A run
completes only when it passes.

The root gate runs on each verified commit of `kgraf/<run>`, one run at a time. A commit verified
while the gate runs waits for that run to end. The next run takes the newest commit and drops older
waiting ones. A failure after the merge is printed as a notice and opens a contract to fix it.

#### Early start

`--early-start` starts the worker while the triage call is still running, so you wait less. It is on
by default in the app. The worker's change merges only after triage answers "one".

The worker starts early when all of these are true:

- It has files it may write: the named files' package; only the named files when another contract
  holds a lease in that package; or the whole repository when no file is named and no other contract
  is live.
- A worker slot is free.
- The triage call is expected to take longer than kGraf needs to start a worker. kGraf uses the
  route's measured triage time, or else 3 seconds for a hosted route and 8 for a local one.
- Fewer than half of past triage answers were "split".
- Plan review would not show the contract first.

The trace names each condition that was not met (`triage`, step `early_unmet`). The early worker may
verify its work before triage answers. In Manual, Accept edits and Auto modes, a permission request
from it waits for that answer too. If the answer is "split", kGraf stops the worker, releases its
worktree and leases, records what it used, and plans the request.

#### Plan review and resume

With plan review on, you approve a small request's one contract as a card before any work starts.

In Manual, Accept edits and Auto modes, plan review shows that card with no planning call.
Orchestrator decides and Bypass never ask, so the contract runs without a card. With plan review on,
no worker starts before triage answers.

A run stopped while its triage call was out is planned in full when you resume it, with no second
triage call. An early worker it had started is cancelled first.

#### Precedence and trace

Each setting comes from the first of these that sets it: the flag, then the run file (`plan`,
`early_start` in `.kgraf/run.json`), then the user setting (`plan_mode = "auto"`, `early_start` in
`settings.toml`). The default is `full` with no early start.

The trace records each step as a `triage` event: `decision` with the time since the request,
`asked`, `answer`, `early_start`, `merge_held`, `early_cancelled`, `fallback` and `lost`. The start
time of a small request is measured from when the request arrived (`small_request_dispatch`, or
`triage_dispatch` when triage decided).

### Start work while the plan streams

The first plan is the longest wait in a run. With `--plan-streaming`, kGraf reads the plan as the
model writes it and starts the first ready contract before the rest is finished. It is on by default
in the app.

Only one contract starts this way. It starts when it:

- waits for no other contract (has no `depends_on`);
- is not expected to need splitting;
- writes no file that an earlier contract writes;
- has a free worker slot; and
- arrives while the orchestrator is expected to need more than 1.5 more seconds to finish, which is the
  time kGraf needs to start a worker. kGraf uses the route's measured planning time, or else 25
  seconds for a hosted route and 90 for a local one.

A trace notice that starts with `plan streaming:` names each condition that was not met.

What happens to the early contract:

- It may finish its work, but it merges only after the whole plan is accepted.
- A later contract that writes the same file waits for it, like any contract.
- If the finished plan holds it exactly as written, it goes on.
- If the plan changes it, drops it or joins it with another contract, kGraf stops the worker and
  releases its worktree and leases. This counts as a **cut**. kGraf joins two contracts that write
  one file and are checked by one test.

No contract starts early when plan review is on, or when the orchestrator may call model tools. The
same holds for any plan after the run's first (a split or a re-plan). A change to a run has its own
rules, in the next section.

It works only on a planner route that has a recorded streamed exchange with the real service. These
are `anthropic` and `ollama` (table "Streamed calls" in [MODEL-SUPPORT.md](MODEL-SUPPORT.md)). On
any other route the plan arrives in one piece, and a notice says why. The same happens on a route
where more than one start in four was cut (counted after at least four starts).

The setting comes from the flag, then the run file key `plan_streaming`, then the user setting
`plan_streaming` in `settings.toml` (Settings > General > "Start work while the plan streams"), then
off. The app and the command line share `settings.toml`. Each time the app saves its settings, it
writes `plan_streaming` (true unless you switched it off). So after one save in the app,
command-line runs and scheduled runs also start early. Pass `--no-plan-streaming`, or set the key to
`false`, for a run that must not.

**Rare cases.**

- A plan that is refused and asked again is judged the same way when the new plan arrives. The
  contract keeps running meanwhile.
- Joining a [chain](#chains-of-contracts) leaves the early contract out: the contracts after it are
  joined among themselves.
- It must pass the rules the finished plan passes: valid paths to write, a known route and tools, and
  a check that can fail. A contract that fails them does not start early.
- Only one contract starts early per plan, also after a re-ask and after a stop and resume.
- If you turn plan review on while the plan streams, kGraf stops the contract when the plan arrives
  and shows the whole plan. This is not counted as a cut.

### Start work while a change streams

When you change a running plan, kGraf can start a newly added contract before the orchestrator has
finished answering. It uses the same setting as above (`--plan-streaming`, the run file key and the
user setting `plan_streaming`).

A change costs one re-plan call (`replan_delta`). The first contract it adds starts early when all of
these are true:

- You have accepted the run's plan. Plan review's Change re-plans a plan you have not approved, so
  nothing starts on it.
- Your permission mode does not ask before any change applies. kGraf knows the kind of change only
  from the whole answer, so a mode that could ask holds the start. A change that stops running work,
  or replaces verified work, asks in every mode except Orchestrator decides and Bypass. So an added
  contract starts early only in those two.
- The planner route has a recorded streamed exchange, and no more than one start in four was cut
  (the same rule and count as for the first plan).
- The contract has no `depends_on`. It writes a file that no open contract and no earlier added
  contract writes. Its id is new in the run, and it passes the rules for a plan.
- A worker slot is free, and the orchestrator is expected to need more than 1.5 more seconds to finish.
  kGraf uses the route's measured re-plan time, or else 20 seconds per 1,000 output tokens of the
  call's cap on a hosted route and 15 seconds on a local one.

Only one contract starts early per change, also after a re-ask and after a stop and resume. An added
contract is never split in advance. A trace notice that starts with `plan streaming:` names each
condition that was not met.

What happens to the early contract:

- It merges only after the whole change is applied. It may finish before then, for example while the
  change waits for your answer. A finished contract that waits uses no worker slot.
- If the whole answer adds it exactly as written, the change applies and its worker goes on.
- If the answer changes or drops it, kGraf stops the worker, releases its worktree and leases,
  records what it used and counts a cut.

**Rare cases.**

- If you switch to a mode that asks while the answer streams, the started contract keeps running
  while the change waits on its card. It merges only after your yes.
- A refused answer that is asked again keeps the contract running until the new answer arrives. The
  second request tells the orchestrator that the contract runs and gives it as written, so the
  orchestrator can keep it.
- If the refusal was caused by the running contract itself, a later cut is not counted. kGraf
  decides this by the contract, not by the wording of the refusal. A rule that names the contract
  (for example, its id is added twice) points to it. For a check that gives only a reason, kGraf
  checks the answer again without the running contract. If it then passes, that contract was the
  cause. So a contract is also named when it breaks a rule only together with another.
- These also stop the early contract before the change applies: a refused change, your no, a change
  left pending, a failed or cut call, a stop of the run, or closing the session. Only a cut caused
  by the orchestrator's answer or its rules counts against the route.
- If starting it early fails, kGraf undoes it as a cut, and the change adds the contract like any
  other, with a new worker id.
- A change that still adds a contract under the id of a stopped one runs it with a new worker id. So
  the stopped worker's transcript and ledger rows stay separate.
- If kGraf exits before the change applies, the resumed run first stops the early contract and counts
  the cut. It then asks for the change again in one piece, or applies the answer it saved.

### Planner calls during a run

Some contracts must wait for the orchestrator before they start. `--concurrent-planner` lets the other
contracts carry on in the meantime. In the app, the switch is Settings > General > "Keep work moving
during orchestrator calls".

The waits are for an interface agreement, its stub merge, the tests of the code that uses it, or a
check that the plan still matches the code. By default the whole run pauses for each such call. With
the flag, other contracts keep verifying, merging and starting. Only the contract that needs the
answer waits. The first plan is made the same way either way. The run file key and user setting are
`concurrent_planner`.

### A shared local server

If your orchestrator and workers share one local model server, your own questions can be very slow.
`--local-priority` makes workers give way to you.

A local model server can serve only a few requests at once (its parallel slots). In one measurement,
a small call took 4.0 seconds alone and 48.6 seconds while other calls ran. With the flag, kGraf
gives your call the server in two ways:

- A worker does not start a new round while a call that you wait on is running: the plan, the reading
  of your instruction, or an answer in the box. Calls nobody waits on (a review, a re-check) do not
  hold workers back. Rounds already running finish.
- With 5 or more slots, workers use at most one slot less than the server has while you have typed in
  the last 10 minutes.

Both count against one cap: 20 percent of the workers' slot-time over any 10 minutes. Past it, your
call waits its turn like any other.

It acts only when all of these are true:

- you turned it on;
- the orchestrator and a worker use the same local route;
- `--local-slots` is 2 or more;
- calls that overlap were measured to be more than twice as slow as calls alone.

Otherwise the run report names the reason. If you turned it on and it cannot act (no slot count, one
slot, no shared local route), the run says so when it starts. At the end, the report says how long
rounds were held back and how long a slot was kept for you.

Set `--local-slots` to the value you set on the server (`OLLAMA_NUM_PARALLEL`, or the llama.cpp slot
count). kGraf cannot read it. Without it, local priority stays off: the run says so with a notice and
a warning on standard error, and the report says so again. The run file keys and user settings are
`local_priority` (Settings > General > "Answer me first on a shared local server") and `local_slots`
("Server slots").

**Rare cases.** kGraf treats one address as one server. Two routes that point at one address share it
(the `llama-cpp` and `tei` defaults are both on `localhost:8080`). Two routes that reach one server
through different addresses are not seen as one. The time a worker is held back is not counted in
its measured round time, but it still uses up the worker's time limit.

### Rate-limit reserve

`--interactive-reserve` keeps one request free for you on a route with a rate limit, so that workers
do not use it all up before you ask something.

It applies to a route with `--rate-limit` and a burst of 5 or more. Workers stop one request short of
the burst, and that request is left for calls you wait on. kGraf writes the setting to the shared
rate-limit file, so it holds for every kGraf process that uses the route's key. The run file key and
user setting are `interactive_reserve` (Settings > General > "Keep one request free for me on a
rate-limited route").

### Prompt cache layout

Many providers charge less for text they have seen recently (the prompt cache). `--cache-layout`
arranges re-plan requests for that cache. Use it to compare runs with and without the arrangement.
kGraf does not claim that this saves money.

With `--cache-layout` (run file key and user setting `cache_layout`), each re-plan call for a change
lists the plan's contracts in id order. When a contract closes, only its own line changes. kGraf puts
a cache mark at the end of the plan text and sends the run's cache key.

kGraf leaves the mark out:

- where the route does not accept one;
- where the plan is shorter than the model will cache;
- where the run's previous change request is older than the time the provider keeps a cache.

A cache mark costs a cache write, at a higher rate than an uncached read. The run report shows, for
each kind of call, `cache read N% of input`, and the tokens written with the extra price paid. A
vendor with no cache field shows `cache read share not reported`. The `changes` line counts re-plan
calls and repeat requests, so you can compare runs with the layout on and off by calls and tokens.

[MODEL-SUPPORT.md](MODEL-SUPPORT.md) says which routes accept a mark or a key. For a Chat Completions
route that takes `prompt_cache_key`, name its route id in the run file's `prompt_cache_key_routes`.
kGraf refuses the file if a name is not a Chat Completions route of the run. Triage, re-check and
planning requests are not affected.

### A contract's own check

Some contracts have nothing that `--verify` can test, such as a documentation or config file.
`--own-checks` lets the orchestrator give such a contract its own test command.

With `--own-checks` (Settings > General > "Let a contract carry its own check"), the orchestrator may give
a contract a `check`: a command that fails when the contract's work is wrong. kGraf runs it only when
`--verify` tests nothing for that contract (the command cannot fail, such as `true`, or the narrowed
check selects no test). If the check passes, the contract is verified.

A check must be able to fail for a real reason: a test run or build (`cargo test`, `cargo build`,
`npm test`, `go test`) or a test of a file the contract writes (such as `grep`). These cannot fail
for a real reason:

- `true`, `:`, `exit 0`, `echo`, `test -f`, `test -e`, `ls`, `cat`, and version or help requests such
  as `cargo --version`;
- a command whose failure is hidden by a trailing `|| true`, `; true` or `exit 0`;
- a command that takes its result from the last command of a pipe (`cargo test | tee log`), unless
  `set -o pipefail` comes first.

kGraf does not judge substitutions, subshells, or `if` and `for` blocks. Write plain commands joined
by `&&`.

kGraf refuses a check that cannot fail, or that runs a program your deny or ask rules name. It does
so when it reads the plan, and asks the orchestrator again. Beyond your rules, the permission mode
decides. Bypass and Orchestrator decides accept any check. The other modes accept it only when every
program it runs is in your allow set, since nobody is there to approve it. A change to a contract's
check replaces the contract.

Without `--own-checks`, no check is stored. A plan copied with `--from-run` keeps a copied check only
if it passes the same rules. Otherwise a notice says it was dropped.

## Changing a run

You can change what a run is doing, or add to a finished one, without planning it all again. Use it
when you think of a fix or a new requirement after the plan is made.

A change costs one orchestrator call (`replan_delta`) against the existing plan, not a new plan. The
branch `kgraf/<run>` continues, and only what the change adds or alters runs.

| Command | What it does |
|---|---|
| `kgraf orchestrate --resume RUN --change FILE ...` | Reopen a completed or stopped run with the change in FILE. |
| `kgraf orchestrate --resume RUN --edit FILE ...` | Reopen it with its instruction as you edited it. The differing lines are the change, and the orchestrator reads the whole edited text. If no line differs, nothing is sent and the exit code is 0. |
| `kgraf orchestrate --instruction FILE --from-run RUN ...` | Start a new run from a copy of RUN's plan. |
| `/edit` in the box | Open the run's instruction (the original and every applied change, as one text) in the input field. Send it to apply your edit as one change. It targets the run in this window, or else the newest stored run, and names it. |
| `/edit --new` in the box | The same, as a new run copied from that run. |

The orchestrator answers a reopen with one of three things:

- contracts to add, change or remove;
- `no_change`: its answer is printed as a notice;
- `replan_all`: the plan stays as it is and your change waits. A full new plan runs only if you say
  yes.

A reopen makes no first-plan call and no re-check call.

With `--from-run`, a contract counts as done if you already landed its work (its verified commit is
in the new run's starting point), or if its merge changed nothing. The others still need to run. One
re-plan call applies the difference between RUN's instruction and FILE. Work in plain folders (no
git) counts as not done. RUN is only read, never written.

**Rare cases.** The call has reasoning off and an output cap of 600 tokens for each contract the
change names, at least 1,200. An answer cut off at the cap is asked once more with the cap doubled.

### What a change does to each contract

A change adds contracts, adds text to them, replaces them or removes them. What that does depends on
how far each contract has got.

- A change that only adds text at the end of a contract's instruction and acceptance **amends** it.
- A change to its files, dependencies, route or check **supersedes** it: a new version replaces it.
  Contracts that depended on the old one now depend on the new one.

| The contract is | Amended (text added) | Superseded (replaced) | Removed |
|---|---|---|---|
| Not started, or held | Its instructions are rewritten, and a hold is cleared. | The old one closes as replaced; the new one is queued. | It closes as removed and never runs. |
| Running (including a stopped run's attempt that would resume) | The worker gets the new text at its next round. | The attempt is stopped. Its transcript is kept, its worktree is released as your worktree setting says, and its leases are released. | As superseded. |
| Verified | A new follow-up contract `<id>.f<n>` depends on it. Contracts that depended on it and have not run depend on the follow-up too. | As amended. Verified work that depended on it is named as possibly out of date. | Refused. |

Added contracts take the id `d<n>.<id>`, where `n` is the number of the change in the run. A
replacement also takes the id `d<n>.<id>`. An id already taken is refused.

Verified work named as possibly out of date is checked again in the background after the follow-up
merges. The run waits for that check. A failure is a notice and never blocks. A check cut short by
the end of the run is named.

**Rare cases.**

- The new plan passes the same checks as a first plan. A refused answer is asked for once more with
  the reason, and a second refusal leaves the plan unchanged.
- If a contract that the change names changed state while the change was being planned, the orchestrator is
  asked once more, with each conflict named. A change applies whole or not at all.
- Quality gates over a changed contract run again, and the root gate covers added contracts.
- An added contract may depend only on verified work outside the change. A dependency on a replaced,
  removed or never-verified contract is refused by name.
- The cap on new contracts per change counts follow-ups and replacements.

### Who must say yes

Your permission mode decides whether a change applies on its own or waits for your yes. It depends on
how much the change does to work already planned or done:

- **additive**: it adds contracts, adds text, or adds a follow-up;
- **reshaping**: it replaces or removes work that has not started;
- **cutting**: it stops running work, or replaces verified work.

| Mode | Additive | Reshaping | Cutting |
|---|---|---|---|
| Manual | asks | asks | asks |
| Accept edits | applies | asks | asks |
| Auto | applies | applies | asks |
| Orchestrator decides | applies | applies | applies, but refuses to replace verified work when no contract writes its files |
| Bypass | applies | applies | applies |

A change you wrote yourself (`--change`, `--edit`, `/edit`, plan review's Change) counts as your yes
for an additive or reshaping change in every mode. A cutting change follows the mode.

- When the mode asks, the app's box shows the change as a card (Yes applies it, No refuses it). With
  `--interactive`, the terminal asks: `apply change N? [y/n]`.
- With nobody to answer, or if the time limit passes first, the change stays **pending**, with a
  notice.

**Rare cases.**

- Your answer is tied to that change number. It does not answer a card that changed meanwhile.
- A card can be withdrawn before you answer (the run stopped, or the mode no longer asks). The
  terminal is then free again, so the next line you type is a note.
- A pending or refused change that is picked up at a reopen, copy or resume stops the run before any
  work starts. The run exits with an error and names each change and why.
- Refusing plan review's Change leaves the shown plan as it was. Plan review itself also ends at the
  time limit, with nothing started.
- Outside Orchestrator decides, a change that replaces verified work whose files no contract writes
  still applies. A notice names those files (the verified code stays merged on the run branch), and
  the report counts it as verified work lost.

### Refusals and safety

kGraf will not change a run that something else is using, and a crash cannot leave a change half
done.

A reopen is refused, and nothing is written, when another process holds the run (it is live, or being
landed), or when the run has an unfinished land. If a land stopped while git was updating your
checkout, kGraf says so, and you can finish it first with `kgraf land`. In the box, your edit stays in
the input field.

Killing kGraf is safe. Each step of a change is saved: received, planning, answered, applied (or
refused, or pending). A resume goes on from the saved step. A saved answer is applied with no new
call, and a call that never got an answer is made once more. A change is never applied twice or in
part. New text sent to running work is saved with the change, and a resume delivers each piece once.

### The change report

Each change has a line in the run report that shows what it did and what it cost:

```
change     N (source, session S) state: what it did; delta T tokens, plan P tokens (ratio of it)
```

`delta` is the tokens of the change. `plan` is the tokens of the first planning call, shown beside it
for comparison. Delta tokens include failed calls and calls cut off by a stop. A `changes` line counts
changes per working session, refused and pending changes, `replan_all` answers and verified work
lost.

At the plan review card, Change re-plans just the difference on the shown plan, and a `replan_all`
answer runs a full plan. With nobody at the card, Change runs a full plan. Later checks of the plan
read the original instruction and every applied change.

**Rare cases.** The trace records each step as a `change` event and each reopen as a `reopened` event.
Tools that read the trace split working sessions there, so the time between sessions does not count as
run time.

### Change a run while it works

With live changes on, you can type to a running run and it updates the plan while the work goes on.
Use it to correct course without stopping.

Turn **live changes** on with `--live-changes`, the run file key `live_changes`, or the
`live_changes` user setting (Settings > General > "Apply what I type to a running plan"). kGraf then
decides what each line you type means by fixed rules, never by asking a model:

| You type | It becomes |
|---|---|
| a line that asks ("how far along is it?") | a question, which gets an answer |
| "can you ...", "could you ...", "would you ...", "will you ...", "please ..." (even with a `?`) | a change to the plan |
| `/note <text>` | a note: information for the run, no plan change |
| `/now <text>` | a change that reaches a running worker at once, without waiting for its next round |
| `/to <contract> <text>`, or the input field of a selected node | a message straight to that work node |
| anything else | a change to the plan |

With live changes off (the default), every line is a note. The setting comes from the flag, then the
run file, then the user setting, then off.

#### How a change is applied

- One re-plan call plans the change. kGraf applies it between steps of the run. Lines you type while
  the call runs are sent together in the next one.
- If the change names a file that a running worker writes, that worker gets it at its next round, even
  before the plan changes.
- A queued or held contract is rewritten. A running one gets the new text while it works.
- A change that replaces or removes a running contract stops its worker.
- A change to verified work becomes a follow-up contract. The verified work stays merged.
- When your permission mode asks, you see a card, and the run goes on meanwhile.

**Rare cases.**

- A stopped contract closes and its worktree is discarded only after the worker ends. Nothing the
  stopped worker made is verified or merged. Its call is counted as cancelled, with the usage it
  reported. `kgraf unreconciled` lists a call stopped before any usage arrived.
- If a re-plan call hits a rate limit, kGraf asks once more after the wait the vendor gives, up to 10
  seconds. After a second limit, or a longer wait, the change stays pending, and the run says so.
- A line that the rules could read two ways gets one confirm card with both readings, the first one
  selected. This happens when a line has both question words and change words. It also happens when
  a line in the box names the selected node's contract or files, or comes within five seconds of
  selecting it. A short line with no verb while a card is open gets a card too. With nobody to
  confirm, kGraf takes the first reading and the reply says so. kGraf keeps the rate of
  confirmations for each case.
- With live changes on, every worker is offered the `direct_change` report (see
  [Talking to a work node](#talking-to-a-work-node)), so the tool list is the same for the whole run.
  A report from a contract with no open direct message is refused, and the worker is told to use
  another kind.

#### Keeping a finished run open

A run started from the desktop app can stay open after its work is done, so that you can ask for more.
Turn on the run file key or user setting `stay_attached` (Settings > General > "Keep a finished run
open for changes"). It works only with live changes on. A command-line run always ends when its work
is complete.

`/close` ends an open session. While the run still works, it ends the session when the run ends, and
stops no worker. `/new` closes it and tells you to start the next one with `/run`. The run's final
records are written when it closes. Without live changes, `/close` is not a command.

#### Talking to a work node

You can send a message straight to one contract, without going through the orchestrator. Use it for a
detail that only that task needs.

In the app, select a contract on the graph. The panel beside it shows an input field under the node's
name. It sends the same message as `/to <contract> <text>`. Enter sends, and Shift+Enter adds a line.
Two buttons choose whether the message arrives at the next round or interrupts the round now.

- A **small** message is added to the contract's instruction ("From the user, directly: ..."), so a
  retry, the verifier and a resume read it. A running worker gets it at its next round, or at once
  with `/now`.
- A **big** message is one that affects more than this contract. The worker keeps working inside its
  files while one background re-plan call adjusts the plan.

A message is big when it names any of these: a file the contract may not write, an interface the
contract is part of, a configured route or model, the contract's acceptance command, or a test file
it does not write. It is also big when the worker then edits an interface file, adds a dependency to
a package manifest, or reports a `direct_change`.

A message to verified work becomes a follow-up through a plan change. Every message and how it was
classed is in the change log and the trace.

A node that holds a direct message shows one small dot, and its label says the same in words:

| Dot | Meaning |
|---|---|
| Ring | Open: waiting for the work or for a background re-plan. |
| Filled gray | Answered: the node took it. |
| Filled yellow | Refused; needs you. The reason is in the box. |

A node with several messages shows the most urgent state and the count. The mark goes away when the
contract closes.

**Rare cases.**

- kGraf refuses a message that names a file another live contract writes, and both you and the worker
  see the reason. If the worker already touched such a file, its attempt is stopped and nothing it
  made is merged. A new attempt starts from the tip of the run branch, with a note of what stopped the
  old one, without your text.
- The input field is off, and says why, when the node's run is not open in this window or live changes
  are off. A gate, a schedule and the run's root node have no input field. Text you wrote for one node
  is dropped when you select another.

## Stop, resume and records

You can stop a run at any time and continue it later, without paying again for finished calls.

Press Ctrl-C, or send SIGTERM, to stop `orchestrate` or `schedule run-now`. Then:

- Nothing new starts. Every running worker and model call is cancelled, and the ledger records
  each call.
- A cancelled worker call is recorded with the usage it reported before the stop. One stopped before
  any usage arrived has unknown spend, since the provider may have billed it.
  `kgraf unreconciled` lists it as `cancelled` so you can resolve it with the provider's figure. A call
  that ended for another reason and may have been billed also appears there.
- The report prints with status `Stopped`. Each worktree the run left is named, with how to continue or
  remove it.
- The exit code is 128 plus the signal number: 130 for Ctrl-C, 143 for SIGTERM.
- Stopping can take up to 30 seconds. A second interrupt exits at once.

`kgraf orchestrate` also exits nonzero when a run ends blocked, or with a change that was not applied.

**Resume** with `kgraf orchestrate --resume <run-id> --route ... --prices ...`. A resume does not repeat
a paid call. A note sent to a run that is not running (from the box or `--interactive`) is saved and
acknowledged as waiting, and the next resume or reopen takes it in first. `--resume` alone refuses a
completed run; reopen one with a [change](#changing-a-run) instead. A held or failed gate is run again
or waived with `--resume`, `--retry-gate` or `--waive-gate`, and `--gate-note`.

### The plan in the graph

You can see each run and its contracts on the graph, and they survive a crash.

Every run writes its plan into the project's graph as work nodes: a plan root `run:<run id>`, one item per
contract (`run:<run id>/item/<contract>`), the dependencies between items, and each contract's history
(the change that revised or removed it, the commit that verified it).

The run record is the source of truth. The nodes are derived from it and written in the same step,
so they cannot disagree after a stop or a crash. A contract keeps its item for its whole life. A
change that replaces a contract gives the replacement a new id. When a change drops a dependency,
the old link stays in the graph as history. An item's body holds its current dependencies. The graph
view draws each contract once, from the record. A run's root node is also drawn, with its land
state. Selecting it takes you to the orchestrator box, and its Land button does the same as `/land`.
The live activity card shows one line for all the plan rows of one save.

If a notice says these graph rows were not written, the run went on and its record is saved. Run
`kgraf mirror rebuild RUN` to write them again. The command says whether they already matched (and writes
nothing) or what it rewrote, with the time it took. A node or fact the record does not give is marked
removed or closed, never deleted, so a second rebuild always says they match. A resume compares the two
first and rewrites only if they differ.

## Dependencies, worktrees and landing

### Dependencies

Workers cannot download anything, so the libraries your project uses must already be on your disk.

Workers build and test with the network off, so a run needs the project's dependencies on disk before it
starts.

- **Rust (crates.io).** `kgraf deps allow` lets kGraf run `cargo fetch` when a run needs it. The answer
  is stored in `.kgraf/dependency-fetch.json`.
- **Other languages.** Install them yourself (`npm ci`, `pip install -r requirements.txt` in a `.venv`,
  `go mod download` and so on), or run `kgraf deps allow npm` (or `python`, `go` and so on) to let kGraf
  run that install in its sandbox. `kgraf deps status` shows each command. A changed command asks again.
- **With no answer**, `orchestrate` at a terminal asks, and the app shows a card. An unattended run stops
  before it starts and says how to answer.
- **For one run only**, use `--fetch-deps` or `--no-fetch-deps`. They store nothing.
- **Workers never download.** A command that downloads packages is refused in every permission mode,
  Bypass included (the exception is a disposable task container).
- Installed folders (`node_modules/`, `.venv/`, `vendor/`) are linked into each worktree read-only.
- Only crates.io is fetched for Rust. A git or other registry dependency stops the fetch.

An install that kGraf runs for you writes only inside the project (never its `.git` or `.kgraf`) and
kGraf's package cache. On macOS and Linux it reaches only the allowed package registries, through kGraf's
proxy. On Windows its network is open, with or without sandbox setup; see
[Platform details](#platform-details).

Workers cannot merge changes to `.cargo`, `rust-toolchain` or other build-tool and version-manager
configuration. Make those by hand.

### Worker worktrees

Each worker works in its own copy of your repository, so workers do not get in each other's way.
kGraf removes the copies when they are no longer needed.

A **worktree** is a separate checkout of your repository that git manages. Each worker gets one.

kGraf deletes a worktree, with its build output, once nothing needs it. To keep them, pass
`--keep-worktrees` to `orchestrate` or `schedule run-now`, or in the app turn off Settings > Runs > "Delete
worker worktrees after use". A worktree that a live worker, a stopped run or a pending merge needs is never
deleted. A worktree that cannot be deleted stays, and the report names it.

`kgraf clean <worktree>` removes a kept or stranded worktree. A stranded one belonged to a process on
another machine or in another PID namespace, so nothing removes it on its own. The command looks in both
`.kgraf/worktrees` (runs) and `.kgraf/workspaces` (`kgraf worker`); write `worktrees/<name>` or
`workspaces/<name>` when both hold that name. It is refused while the owner or any process started in the
worktree runs. `--force` is needed when a run record still names the worktree; the resume then starts that
worker over.

#### Build output reuse

Compiling from nothing is slow, so kGraf reuses build output from earlier attempts. You do not need to
do anything. Running attempts never share a build folder.

- When a worktree with a build folder is released, kGraf keeps it for the run's next new attempt. It
  first resets it to its starting commit, cleans it and checks it (no leftover lock, no running
  process, the same toolchain). Every tracked file is then marked changed, so your own code is always
  rebuilt, and only third-party output is reused.
- When the run ends, that build folder joins a small shared set in `.kgraf/worktrees/.warm`: at most 2
  folders, and none while the disk has under 32 GiB free. A later attempt's build folder starts as a
  quick copy of one (a copy-on-write clone, which shares disk space until a file changes).
- With `--keep-worktrees`, nothing is reused.
- You can delete `.kgraf/worktrees/.warm` while no run of the project is active.

**Rare cases.**

- If a reuse or copy fails, kGraf uses a fresh worktree or builds from nothing, and the report says why.
- Only cargo's own cache folders are kept, never a build folder that is a link. A disk that cannot make
  copy-on-write clones keeps no shared set.
- `kgraf worker` fills its build folder from the same set when no warm directory is given, under the
  same rules. It prints why when it builds from nothing.

#### Free disk

When the disk gets full, kGraf runs fewer things at once. It never stops work that is already running.

Before a new work item starts, kGraf reads the free space on the disk that holds `.kgraf/worktrees`.
It also reads the size of one build folder (the newest shared one, or else the largest released one;
with neither, only the 8 GiB rule applies).

- Above 32 GiB free, the number of items started drops below `--max-items` to what the space can fit,
  but never below one.
- Under 8 GiB free, no new item starts until space is freed.

Each change is announced once, as a notice with the count of live build folders.

### Landing

A run does its work on its own branch, `kgraf/<run>`. Your branch changes only when you **land**, so
you can check the work first. Run `kgraf land --run RUN`, or `/land` in the app's box, to merge it onto
your branch.

**Which branch.** With no `--into`, the target is the branch the run started from, and it must be
checked out now. Otherwise kGraf refuses and names both branches. Every question kGraf asks names the
target, the commit and how many commits it brings.

**What lands.** The newest commit of `kgraf/<run>` that the root gate passed on. `--commit` picks
another one. Work still in progress does not block it and can be landed next time.

**What you get.** Always one merge commit, even when a fast-forward is possible. Your old branch commit
is the first parent and the run's commit the second. Nothing is squashed. The message lists the
verified contracts and ends with the lines `kGraf-Run: <run>` and `kGraf-Gate: <commit> tree <tree>`
(the commit and tree that the gate passed on).

**Your files.** If the target branch is checked out (in your main checkout or a linked worktree), kGraf
moves it with your own git: `git merge --ff-only <merge commit>` in that folder. Local edits to other
files stay. If a local change would be overwritten (modified, staged, or an untracked file in the way),
git refuses and nothing changes.

**If your branch moved on since the run began**, the merged result is new code, so the root gate runs on
it first. A conflict lands nothing. Resume the run so that a worker merges your branch into
`kgraf/<run>`, then land again.

**If no gate passed.** If the gate never ran, failed, or failed on the merged result, kGraf warns you,
names the gate and why, and lands only if you say yes (`--untested`, or the prompt). The merge commit
then starts with `UNTESTED:` and carries the line
`kGraf: UNTESTED - root gate <gate> did not pass: <reason>` and the line `kGraf-Gate: untested`. With
nobody at the terminal, kGraf never lands untested.

**Suggestions.** kGraf suggests landing but never lands without your yes, in every permission mode. It
asks when every contract is verified and the root gate passed on the newest commit, when your branch
gained commits while checked work waits, or when a session closes with checked work not landed. In the
app this is a card in the box (Land, Not now, each with a confirm step). At the end of an
`--interactive` run it is a `land?` line that you answer with `y` or `n`. Only one suggestion is open at
a time.

**Signing.** If your `commit.gpgSign` is on, the merge commit is signed with your `user.signingKey` and
`gpg.format`, without a prompt. If signing fails, nothing is committed, no branch moves, and git's
message is shown. kGraf's own commits on `kgraf/<run>` are not signed. The first commit kGraf makes in
an empty repository is signed the same way as a land.

**Requirements.** Landing needs git 2.42 or later. An older git is refused before anything is written.

**While a run is still working**, land it from its box with `/land`, never from a second process. The
gate on the merged result then runs in the background while the run keeps taking notes and answers. One
land waits at a time. If that gate fails, kGraf merges your branch into `kgraf/<run>` and opens a
contract there to fix it. A conflict lands nothing, and kGraf says so.

**Rare cases.**

- A run that recorded no start branch needs `--into`. The branch name must match exactly: on a file
  system that ignores case, `--into Main` does not mean `main`.
- A branch with a rebase or bisect in progress is refused. So are a detached HEAD and a branch with no
  commit yet, by name. A target that nobody has checked out moves only if it is still where kGraf found
  it.
- A yes to land untested work holds only for that commit and target as they were. If the target moved
  before you answered, kGraf warns again. `--untested` answers ahead of time, after the warning is
  printed.
- A commit that holds a stub whose real code has not been verified is refused, and kGraf names the
  interface.
- After "Not now", kGraf suggests again only after new verified work and 15 minutes. The run record
  keeps your refusals.
- **Hooks and filters are fixed when the run starts.** `git merge` here is the only step of a land that
  runs your hooks (`post-merge`) and filters. At the start of the run, kGraf copies your hooks into its
  own run folder and records every setting that names a program (filters, diff and merge drivers, the
  file-system monitor, signing). A land runs exactly those. Hooks or filters that a worker committed or
  configured never run. Yours (git-lfs, for example) run as they were. kGraf asks only about what it
  cannot fix this way: a signing setting changed since the start, and a config file that git reads later
  (an included file in your work tree, `.lfsconfig`) that the merge changes. Each is listed with its
  file and blob (git's content id). The yes covers that list, commit and target, and is checked again
  right before the move.
- **Git may not finish updating your files** (it hit its time limit or got a signal), leaving files
  partly written. kGraf says so and keeps the land open. `kgraf land --run RUN --recover` puts back the
  files it can tell apart, removes files the land added and a leftover lock, and lists the rest. Then
  land again.
- After a land, `kgraf/<run>` moves forward to include the merge commit, and keeps work verified after
  the landed commit. It never moves backward. If a land is interrupted between moving your branch and
  this step, the next `kgraf land` finishes it, even if you committed on top. If git reports an error
  after your branch moved (a hook killed at its time limit), the land is not undone. kGraf finishes it
  and shows the error.

### Start from existing documents

With `--corpus`, kGraf works out a plan from the documents already in your repository, and shows
it to you before anything runs.

`kgraf orchestrate --corpus --route ... --prices ...` reads the repository's documents and code, prints the
plan it read with a plan id, and stops. Nothing is created in the repository. Work the code already does is
not planned again.

- `--correction "..."` reads again with a correction. Repeatable, applied in order.
- `--approve <plan-id>` runs that stored plan with no new model call. An unknown id is refused.
- `--accept-command NAME` turns a proposed validation command into a gate. A command you do not name stays
  proposed.
- `--interpret-budget N` bounds the reading call's input tokens. The default is 40 percent of the window.
- In an empty directory, also give `--instruction`.

### Instructions and skills

Your workers can use the instruction files and skills that you already wrote for other coding agents.

`kgraf instructions scan` gathers the instruction files (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md` and others)
and `SKILL.md` skills that your other coding agents use into `.kgraf/inventory.json`. `import <folder>`
adds a folder. `show` prints layers, skills, conflicts and problems. kGraf never silently picks between two
variants of a skill: resolve the conflict with `choose <skill> <hash>` (a unique prefix of the hash is
enough).

Runs read the inventory once, at start, so run `scan` again to pick up changes. Each worker's prompt lists
the skills by name and description, and the worker has a `skill` tool to activate one. A skill with
`disable-model-invocation: true` is not listed. A skill's `allowed-tools` list limits the worker to those
tools once it activates the skill. Entries name kGraf's tools (`read_file`, `list_directory`,
`search_files`, `apply_patch`, `replace_in_file`, `shell`, `graph_slice`, `skill`,
`mcp__<server>__<tool>`). A name from another agent, such as `Bash`, matches nothing.

### MCP tools

MCP (Model Context Protocol) servers give workers extra tools. Configure them in `.kgraf/worker.json`,
section `mcp_servers`. This example sets up one program on your machine and one hosted server:

```json
{
  "mcp_servers": [
    {
      "name": "files",
      "transport": { "type": "stdio", "command": "mcp-fs", "args": ["--root", "."] }
    },
    {
      "name": "github",
      "transport": {
        "type": "streamable_http",
        "url": "https://mcp.example.com/mcp",
        "headers": { "Authorization": { "env": "GH_TOKEN", "prefix": "Bearer " } }
      }
    }
  ]
}
```

`env` names the environment variable that holds the token. kGraf refuses a token written in the file
itself. `http://` works only for a server on your own machine. A server that accepts only an OAuth
sign-in cannot be used yet, because kGraf has no sign-in command.

An unattended worker is denied an MCP tool until you record a rule with
`kgraf allow mcp__<server>__<tool>`. Remove it with `--revoke`. `--note` records why. The rules live in
`.kgraf/allow-rules.json`.

## Permissions

Workers run in a sandbox with limits. A worker can ask to do something beyond what the basic rules allow. It can also report that a rule
refused something it needs (a **shortfall**). One **mode** decides who answers. Choose it in the app's
orchestrator box or with `--permission-mode`. The default is Manual. Pick a stricter mode to approve
things yourself, or a looser one to leave a run unattended. The command line cannot ask you, so there
kGraf refuses any request that would need your answer.

| Mode | `--permission-mode` | Who answers |
|---|---|---|
| Manual | `manual` | You answer every request. |
| Accept edits | `accept-edits` | File edits are granted. Commands, network and MCP tools ask you. |
| Auto | `auto` | What your allow set names is granted. Anything else asks you. |
| Orchestrator decides | `orchestrator-decides` | The orchestrator grants or refuses each request against the contract. It never asks you. |
| Bypass | `bypass` | Everything is granted without asking. |

Giving `--allow` without `--permission-mode` puts the run in Auto. Your **allow set** is the programs,
paths and tools you list as allowed.

### Bypass

Bypass lets workers do anything without asking. Use it only in a throwaway environment.

**Bypass offers no protection against prompt injection or unintended actions.** Workers may also write
the repository's git directory and kGraf's `run.json` and `worker.json`. kGraf checks the repository
after such writes. If git can no longer read it, or a settings file is no longer valid, kGraf puts the
old files back and fails that attempt.

`--container-sandbox` selects Bypass for a run whose commands run in a throwaway container. It also
requires `KGRAF_CONTAINER_SANDBOX=1`. `disable_bypass = true` in `permissions.toml` refuses the mode from
every source. kGraf refuses Bypass when it runs as root, unless it was started in a container that says
so.

### Rules that hold in every mode

Some things are blocked or asked about no matter which mode you choose.

- A deny rule blocks matching calls, Bypass included.
- An ask rule asks.
- Deleting a system path is refused.
- A run that nobody is watching refuses anything that would ask.
- Writing the ledger, trace, run records, transcripts or graph is refused.
- A command that downloads packages is refused outside a throwaway remote environment such as a task
  container.

### Where to set them

You can write your own rules, on the command line or in a file that applies to all your projects.

| Setting | Flag | `permissions.toml` key |
|---|---|---|
| Deny rule `TOOL` or `TOOL(PATTERN)`, such as `shell(curl*)` | `--deny` | `deny = [...]` |
| Ask rule, same form | `--ask` | `ask = [...]` |
| Programs Auto may grant (exact program name, such as `python3`) | `--allow PROGRAM` (older name `--may-grant`) | `[allow] programs` |
| Paths Auto may add to the files a contract may write (exact, or a prefix ending in `*`) | `--allow-path PATH` | `[allow] paths` |
| Tools Auto may grant | | `[allow] tools` |
| Show the plan and wait for your yes | `--plan-review` | `plan_review` |
| Approve the reviewed plan without showing it | `--approve-plan` | |
| Shell features a mode may grant inside `sh -c` | `--script-constructs LIST` | `script_constructs` |

The file is `permissions.toml` in kGraf's per-user configuration directory. `KGRAF_PERMISSIONS_PATH` or
`--permissions-file` points elsewhere. A file inside the project is refused. Settings > Permissions in
the app edits it. The command line cannot show a plan for approval, so it refuses a new run with plan
review on unless you give `--approve-plan`.

`--script-constructs` takes a comma-separated list of `variables`, `subshells`, `background`,
`input-redirects`, `escapes` and `outside-redirects`, or `none`. It replaces the file's list for the
run. All are off by default. With one on, a script that uses it is granted when every program that kGraf
can see in it is granted. kGraf cannot see what a variable or substitution runs. Deny and ask rules
still apply.

### Files written outside a contract

If a worker writes a file that its contract does not list, your mode decides whether that is all right.

A worker's file tools are refused a path that its contract does not list, and the mode decides whether
to add it. A shell command is not stopped per path, so a file it writes outside the list is judged when
the worker finishes.

- A mode that would grant the path adds it to the contract, records the grant and says so in a notice.
  These are Bypass, Orchestrator decides, Accept edits, and Auto with the path in `--allow-path`.
- A path that another contract lists is never added.
- Otherwise the attempt fails and says why. If the next attempt fails on the same paths, the contract is
  held at once instead of tried again.

### Processes left running

Programs that a worker leaves running, such as a test server, are ended when its attempt ends, with a
notice.

**Rare cases.** In a task container (the Terminal-Bench bridge), the processes of the accepted attempt
stay, since the task judges the container. The processes of the other attempts end.

### Build and test commands

Common build and test commands run without asking you, inside the sandbox with the network off.

These are `cargo build`, `check`, `test`, `clippy` and `fmt --check`, and the common build and test
commands of npm, pytest, go, Maven, Gradle and dotnet. Each has limits on its arguments. The run's
`--verify` and `--gate-command` commands run as written. Change the list with `build_commands` in
`.kgraf/worker.json`.

### Shortfalls

When a rule blocks something a worker really needs, the worker reports it instead of working around it,
and your mode decides what happens.

kGraf judges the report by what was actually refused, never by how the worker words it. Then you answer,
the mode grants, or the orchestrator decides. A grant that your deny or ask rules would block again is
never made. A contract is started again at most twice for shortfalls. Every grant, hold and answer is in
the trace.

**Rare cases.**

- Under Bypass, in a run nobody is watching, a report may blame the environment (a missing module, no
  network, a command the worker wrongly thought was not allowed). kGraf answers with the facts, and the
  worker keeps working. The trace names the fact.
- A real gap in the instruction gets text added once. After that the contract is held.
- A worker's shell description and system prompt match the run. In Bypass they say that any command runs
  without approval. In a task container they also say that kGraf does not cut off the network there and
  that installing packages is allowed.

## Desktop app

Run `kgraf index` first. The app shows the project's graph, updated live from the index.

**Layout.** The left side holds Graph, Search, Providers and Settings. The menu button opens your projects. The center is the graph, with
filter chips, a legend, a minimap and zoom controls (keys `/`, `m`, `+`, `-`, `0`). Below it are the pinned
approval cards and the **orchestrator box**, where you type to the run. The right side holds "Up next" (the
selection, search results and transcripts) and "Live activity" (the graph's change log, newest first). The
bell counts everything that needs you across open projects: approvals, questions, held runs and failures. A
failure is a pinned card with Dismiss. Runs in one project keep going while you view another. Tool approvals
are answered in place: allow once, allow always or deny.

**Large graphs fold.** Code elements fold into their parents and files into their folders. No node shows
more than 64 children, and the automatic view draws at most 1,000 folder and code nodes. Work nodes fold
too and are never opened automatically. Click a folded node to open it.

**Box commands.** Plain text is a note for the running run.

| Command | What it does |
|---|---|
| `/run <instruction>` | Start a paid run, the same way as `kgraf orchestrate`. Uses `.kgraf/run.json`, or the routes in Settings. |
| `/status` | Ask where the run stands. |
| `/compact`, `/compact selected`, `/compact <worker>` | Compact the orchestrator, or a worker. |
| `/edit`, `/edit --new` | Change a run by editing its instruction. See [Changing a run](#changing-a-run). |
| `/land`, `/land into <branch>` | Land the run. See [Landing](#landing). |
| `/note`, `/now`, `/to`, `/close`, `/new` | See [Change a run while it works](#change-a-run-while-it-works). |
| `/help` | List the commands. |

Once kGraf has measured an interaction, `/status` adds one line per kind of interaction, each the newest
timing split into kGraf overhead, model time and tool time, for example
`latency contract_merged: 900.0 ms = kgraf 300.0 + model 600.0 + tools 0.0`. The run report prints the
same lines.

**Settings** has five tabs. A change applies at once; there is no Save button.

| Tab | What it holds |
|---|---|
| General | Background mode (the app stays in the tray, where scheduled runs fire), update checks, and run behavior switches. |
| Runs | Parallelism, the compaction point, the six run limits, deleting worktrees after use. |
| Permissions | The rule editor, the allow set, shell-script switches, Allow Bypass mode, the rule-conflict warning. |
| Appearance | Theme, color vision mode, reduced motion, GPU preference. |
| Providers | Your routes (used by projects with no `run.json`), and the active project's `run.json` routes. Keys are never stored here. |

**Updates** are off by default. Settings > General > "Check for updates on start" lets the app read the
GitHub Releases of `Marceux-Croix/kGraf` at start. "Check now" always checks. A download is checked against
the release's `SHA256SUMS`. That detects a corrupt download, not who published it.

**Rendering.** The app says when it renders on the CPU. On Linux the tray uses the StatusNotifierItem D-Bus
service: KDE Plasma has a host for it, and GNOME needs the AppIndicator extension.

## Platform details

The summary table and setup steps are in the [usage guide](USAGE.md#platform-notes).

**Linux.** Ubuntu 23.10 and later block user namespaces for a program with no AppArmor profile that grants
them. The `.deb` installs `/etc/apparmor.d/kgraf` and loads it. The profile names `/usr/bin/kgraf` and
`/usr/bin/kgraf-app`; edit the paths if your programs are elsewhere. Without user namespaces, kGraf refuses
the sandboxed installs and hidden folders, and says so.

**Windows sandbox.** Commands run as dedicated local users that `kgraf sandbox setup` creates once, asking
for administrator rights through the UAC prompt. `--slots N` (default 4) sets how many worker slots get users
of their own, so commands in different worktrees cannot write each other's files. `--slots 0` runs every
command without the network as one user. Run `setup` again with a larger N if a command reports that no slot
is free. `setup` again also refreshes what it made. Without setup, Windows uses a restricted-token sandbox
that does not block the network or confine reads, and notices say that gates and checks ran with the network
open.

**Windows dependency installs** run with the network open, both before and after `kgraf sandbox setup`.
There is no registry proxy on Windows. An install and its scripts can reach any host.

| | Before setup | After setup |
|---|---|---|
| Runs as | your user, with a restricted token | a dedicated sandbox user |
| Network | open | open |
| Reads | not confined: any file you can read | as the sandbox user, with credential paths denied |

**Windows DNS.** Windows Server 2025 refuses the filter that confines DNS lookups, and setup says so. This
affects worker commands, whose network is otherwise blocked after setup. Details:
[WINDOWS-TESTING.md](WINDOWS-TESTING.md).

## Network, files and diagnostics

The full list of network destinations is in the
[usage guide](USAGE.md#privacy-and-what-lives-where).

**`.kgraf/`** in each repository holds that project's state: `graph.db` (the graph), `ledger.db`, `runs/`
(run records and traces), `worktrees/`, `workspaces/`, `worker.json`, `run.json`, `prices.json`,
`allow-rules.json`, `inventory.json`, `dependency-fetch.json`, `schedule.db`, `package-stores/` and
`acknowledged.json`. kGraf adds `/.kgraf/` to the repository's `.git/info/exclude` and never edits your
tracked `.gitignore`. It holds the ledger and run records, so do not commit it. A `.haustoria/` folder from
an earlier name of kGraf is moved to `.kgraf/` on first use.

**Diagnostics.** kGraf keeps one local file, `diagnostics.jsonl`, in its per-user data directory. It holds
basic usage counts (launches, runs, providers and models used by name, feature use) and every error, each
under a `KG-nnnn` code ([ERRORS.md](ERRORS.md)). It is capped near 1 MB, and the oldest entries are trimmed.
kGraf never sends it. To report a problem, run `kgraf diag export` and send the copy however you choose.
`KGRAF_DIAG_PATH` moves the file. `KGRAF_DIAG_DISABLE`, set to any value, or an empty `KGRAF_DIAG_PATH`,
turns diagnostics off.

**Logging.** `KGRAF_LOG` sets the log filter. The default is `error`. Log targets that can carry a secret
stay locked whatever you set.

**kGraf's own git.** kGraf runs git on your machine to create worktrees, commit and merge. It ignores
repository hooks, filters, merge drivers, credential helpers and `GIT_*` environment variables, apart from
your commit identity. It sets `core.autocrlf=false` for its own git and for workers. Your own git is
unchanged. The one exception is [landing](#landing), which runs your hooks and filters as recorded at run
start.

## Other documents

| Topic | Where |
|---|---|
| Which routes and model kinds are verified | [MODEL-SUPPORT.md](MODEL-SUPPORT.md) |
| Error codes (`KG-nnnn`) | [ERRORS.md](ERRORS.md) |
| Why kGraf works as it does | [`decisions/`](decisions) |
| System design | [ARCHITECTURE.md](../ARCHITECTURE.md) |
