# kGraf Architecture

This page explains how kGraf works inside. It is for developers who know git and have not read the code. To install and run kGraf, start with [docs/USAGE.md](docs/USAGE.md). Links like [0054] point to decision records, which give the reasoning behind a choice. You do not need them to follow the page.

- [Overview](#overview)
- [One request, start to finish](#one-request-start-to-finish)
- [The main ideas](#the-main-ideas)
- [Components](#components)
- [Glossary](#glossary)
- [Crate map](#crate-map)
- [Not built yet](#not-built-yet)

## Overview

kGraf runs a team of AI coding agents on your own machine. You give it an instruction about a git repository. One agent, the **orchestrator**, plans the work and directs **worker** agents, which can use models from different providers. Checked work collects on a separate git branch until you take it.

All of this runs in one Rust process: either the `kgraf` command or the `kgraf-app` desktop window. That process indexes your code, runs the agents, calls the model providers and keeps its records in files in your repository. There is no kGraf server and no account. Network use is limited to the services listed under [Privacy](docs/USAGE.md#privacy-and-what-lives-where).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/architecture-dark.svg">
  <img alt="The kGraf process holds the orchestrator, the workers, the code graph and the call ledger. The desktop window shows them. State is written to files on disk, and model providers and tool servers are outside the process." src="docs/images/architecture-light.svg">
</picture>

*The parts of kGraf, the files it keeps and the services it talks to.*

## One request, start to finish

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/run-flow-dark.svg">
  <img alt="Your request becomes the orchestrator's plan. Workers carry it out in parallel. Each result is checked and merged onto the run branch. You then land the run branch on your branch." src="docs/images/run-flow-light.svg">
</picture>

*The path of one run, from instruction to landed commit.*

Suppose you ask: "Add a `--json` flag to the report command and document it." One such execution is called a **run**.

1. **Index.** The **indexer** reads your working tree and updates the **code graph**, a database of your functions, types, files and calls.
2. **Plan.** The orchestrator asks a model to split your instruction into **contracts**. A contract is one piece of work: what to do, which files may be written, how to check it, and which other contracts must finish first. Here there might be one contract for the flag and one for the documentation.
3. **Dispatch.** The orchestrator chooses a **route** (a way to reach one provider) and a model for each contract. It starts every contract whose prerequisites are done and whose files no one else is writing.
4. **Work.** Each worker gets its own **git worktree**, a separate checkout of your repository. The worker receives **slices** of the graph, which hold the code that matters for its contract. It edits files and runs builds and tests in a **sandbox** that restricts what commands can touch. One try at a contract is an **attempt**.
5. **Verify.** The **verifier** commits the worker's change, confirms that it stayed within the contract's files, and runs the check.
6. **Merge.** Work that passes merges onto the **run branch**, `kgraf/<run>`. **Gates** (your project's own tests or linters) run on the merged result.
7. **Land.** When you say so, `kgraf land` (or `/land` in the app) merges the run branch into your branch as one merge commit.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/branches-dark.svg">
  <img alt="Git view of a run. Each worker has its own worktree. Passing work merges onto the branch kgraf/run. Your branch changes only with the merge commit made when you land." src="docs/images/branches-light.svg">
</picture>

*Where each change lives in git. Your branch changes only at the last step.*

Throughout the run, every model call is recorded in the **ledger**, with its token counts.

## The main ideas

### Workers read widely and write only their own files

Workers may read anything in the repository. Each one declares the files it will write before it writes, and two running workers never hold the same file.

The reason is that agents writing into the same files get in each other's way. A [study of 33,596 pull requests](docs/decisions/0009-disjoint-state-write-discipline.md) found that 41.7 percent of the pairs it compared from different agents had merge conflicts, against 19.8 percent from the same agent. kGraf's main way of working is division of labor: different workers, possibly on different providers' models, take different parts of one problem. Several attempts at the same part, with the verifier picking one, is the secondary way.

A run with many agents uses more tokens than one agent doing the same work. kGraf makes no savings claim. What it offers is control, visibility and a choice of model for each part. Reasoning: [0008], [0009], [0012].

### The code graph supplies context

Instead of reading whole files, a worker is given the parts of the code its contract needs: a named symbol plus its neighbors, sized to a token budget.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/code-graph-dark.svg">
  <img alt="Source files are turned into a graph of functions, types and calls. A small slice of that graph becomes one worker's context." src="docs/images/code-graph-light.svg">
</picture>

*From source files to the slice a worker reads.*

The graph does not predict which changes will collide. It records what calls what. Whether two changes clash depends more on which files tend to change together, and git history shows that. When kGraf measured it, the call graph's answer "these two changes are separate" was close to unrelated to whether they collided (decision [0020]). So workers claim files while the run is going, and that prevents collisions. Reasoning: [0020], [0022].

### Every model call is on a ledger

A model call cannot be made without first opening a ledger entry. The compiler enforces this: the function that calls a model requires a permit that only the ledger can create. Each ledger entry holds a hash of the one before, so a later edit can be detected. It records spend and does not limit it. Set limits in your provider's console. Reasoning: [0039], [0059], [0080].

### Nothing merges unchecked

A worker saying it is finished does not count. Its change must stay within its files and pass its check before it merges. A piece of work counts as done when its code exists and has passing tests.

### Your branch does not move until you land

Runs merge onto `kgraf/<run>`. Your checked-out branch stays where it was until you land the run and agree to it. kGraf may suggest landing, but it never lands on its own. See [Landing](docs/USAGE.md#landing).

## Components

### Code graph

*The index of your code. The desktop app draws it, and agents read their context from it.*

- **Locations, not text.** A node stores a file path and a line range. Source is read from disk when needed. If a file no longer matches what was indexed, a slice refuses it instead of showing old code.
- **Code is cut where its structure ends.** kGraf stores code in pieces that end at the boundaries of functions, types and similar blocks. It finds them with the tree-sitter parser. It cuts Markdown at headings.
- **Slices do not repeat themselves.** If a worker has already seen a symbol, the next slice only names it, in one line.
- **Only changes are reindexed.** Files are compared by content hash. `kgraf index` is the command that builds or rebuilds the database.
- **Installed packages are skipped.**
- **Calls are matched by name**, preferring nearby definitions, so a call link is a good guess and not a compiler's answer. Rust, Python, TypeScript, TSX, JavaScript and Markdown have kGraf's own extraction rules. Go, Java, C, C++, Ruby, C# and PHP use the rules for finding definitions and calls that ship with each language's parser. Slices mark those calls as matched by name only.
- **A function keeps its node** in the graph when only its body changes.

Slices are weakest for a change that spans the whole codebase. Reasoning: [0025], [0038], [0049], [0065].

### Co-change history

*A count of which files tend to change together.*

`kgraf cochange` computes it from git history and `kgraf partners` queries it. All observed pairs are stored, and filtering happens when they are read. The orchestrator uses it to find **coupled** contracts, which are likely to affect each other. Two contracts are coupled if they share files, if one depends on the other, or if their files changed together at least 3 times. Reasoning: [0020].

### Project documents

*Reads your roadmap and design documents, so you can start from them instead of from scratch.*

kGraf reads Markdown, PDF, Word (`.docx`) and plain-text files. No particular filename or format is required.

- It ranks the documents, then makes one model call to propose a plan. kGraf shows the plan with an id and stops. Nothing is created until you run it again with `--approve <plan-id>`.
- Test and build commands become checks only if a document contains the whole command, or you accept a proposed one by name. If the documents declare none, kGraf says so and asks.
- Roadmap tables, task lists and status headings also appear as work items in the graph, without a model call. kGraf reports where a document's status disagrees with the code.

Reasoning: [0013], [0064].

### Model providers

*Sends requests to the models and records what came back.*

- Each request format has its own **adapter**, a separate Rust crate. Code that is specific to one provider stays inside it.
- Routes are listed in a catalog, not hard-coded. [docs/MODEL-SUPPORT.md](docs/MODEL-SUPPORT.md) says which have completed a recorded call to the real service (**VERIFIED**) and which have not (**BUILT, UNTESTED**). Check it before relying on a route.
- If a provider answers with a different model from the one requested, the call fails.
- Besides text-generating models, routes can serve embedding, rerank and typed-decision models (which pick a value from a declared set). The orchestrator decides when to use them.
- Keys come from environment variables. A missing key is an error that names the variable.
- All kGraf processes on your machine count rate limits together, so they do not exceed them between them. If kGraf cannot open the shared record of those counts, the run does not start.
- A call with no price entry is shown as unpriced and still made.
- All connections use TLS 1.3, with post-quantum key exchange offered first. See [Encryption in transit](docs/USAGE.md#encryption-in-transit).

Reasoning: [0006], [0041], [0072], [0089], [0103].

### Worker loop

*Runs one worker: build its context, call the model, run the tools it asks for, repeat, and return a short result.*

**Tools.** Workers get kGraf's graph and file tools, tools from the MCP (Model Context Protocol) servers you configured, and skills in the `SKILL.md` format from your other coding agents. kGraf itself enforces which tools a skill may use.

- Tool calls that do not conflict run at the same time.
- Two edit tools, a patch tool and a find-and-replace tool, obey the same write limits.
- A worker can ask a question. kGraf first tries to answer from the run's records, then asks you. An unattended run records that there was no answer and goes on.

**Staying within the context window.**

- Old tool outputs are hidden from later requests.
- When a worker's context reaches a size limit, it **hands back**: it returns its unfinished work, and the orchestrator turns that into a new contract. If that is not possible, kGraf summarizes the conversation and the same worker continues. The full transcript is kept, and the worker can look things up in it.
- Workers on the same model share an identical opening block, so the provider's prompt cache can serve it to all of them.

**Knowing when to stop.**

- A worker has a limited number of **rounds**. A round is one model reply and the tool calls in it. When few are left, kGraf measures progress (files changed, checks improved, repeated errors). Progress earns more rounds.
- A worker that only announces what it will do, and writes nothing, is told to act. After two warnings the attempt fails.
- A worker that policy blocks reports a **shortfall** and stops. Your permission mode decides what happens next.
- With a time limit (`--time-limit`), workers stop early enough to leave time for checking and merging.

**Steering.** You can send a note to a running worker. It arrives between tool calls.

**Secrets.** Text sent to a model is stripped of the secrets kGraf knows about. Saved and displayed text is also scanned for patterns that look like secrets.

Reasoning: [0043], [0057], [0071], [0095], [0096].

### Orchestrator

*The single director. It plans, assigns, retries and answers you.*

- It keeps no chat history of its own. Each of its model calls is built from the run record and your original instruction, word for word.
- It hands out work and carries on without waiting. Worker reports are filtered so you are not flooded.
- It starts a contract only when its prerequisites are done and its files are free.
- A route that fails to respond is rested for a while, and the failure does not count against the contract.
- A badly formed planning answer is requested again, at most twice.
- A killed run resumes from its record without repeating paid calls.

**Optional contract checks** (`--contract-checks`, off by default). Where one contract will use code another writes, the orchestrator also writes down the **interface** between them. kGraf then checks it before work starts:

1. A placeholder version of the interface must compile.
2. The consumer's test must fail against the placeholder and pass against a correct version.
3. Each side states what it provides and expects, and kGraf compares the two statements.

A mismatch sends the plan back to the orchestrator once. If it still fails, the check is dropped with a notice, the work goes ahead, and the normal verification still applies.

Reasoning: [0004], [0027], [0031], [0056], [0075].

### Coordination between workers

*Keeps parallel workers from undoing each other.*

- **File claims (write leases).** A contract claims all its files at once before it starts, or gets none. This rules out deadlock. Claims can also cover parts of a file.
- **Coupled contracts.** Two contracts are coupled when they share files, when one waits for the other, or when their files often changed together in the past. At most two contracts of a coupled group run at once. An optional setting chooses routes by how well each model has done before. It also keeps coupled contracts on one provider.
- **Ordering.** Among contracts whose order you did not fix, kGraf prefers the one that looks least like what is already running. It only reorders.
- **Early merge test.** While two or more workers are active, kGraf periodically trial-merges their work without changing any branch. It records conflicts and failing combinations. It never delays or cancels a merge.
- **Conflict resolver.** If git reports a conflict at merge time, a dedicated resolver worker is sent to fix it.
- **Messages.** Workers can message each other. Each pair's conversation is a file under `docs/agent-comms/`, committed with the run branch. A worker treats another agent's text as information, never as instructions. A message shows as "queued" until the recipient's transcript shows it arrived.

Reasoning: [0048], [0073], [0074], [0082].

### Verification, gates and merge

*Decides what gets onto the run branch.*

- **Scope check first.** The verifier commits the change and checks which files it touched. Lockfiles, caches and build output are left out.
- **Files written by a shell command** outside the contract's list are treated like a write request for those files. Your permission mode may add them to the contract, unless another contract declares them. Otherwise the attempt fails.
- **Each contract is judged on its own tests** where the test runner allows it. The full command runs later, on the merged result.
- **Merges happen as workers finish**, one at a time, so conflicts arrive one at a time.
- **Gates** run your project's test or lint commands against a fixed commit. A larger task that was split into parts gets a gate, which runs when all its parts have merged. The last gate, the **root gate**, covers the whole run.
- **A failing gate** stops new work from starting, and kGraf creates a new task to fix the failure. A gate below the root gate may already fail on the code from before the run. kGraf reports it as inconclusive and lets the root gate decide.
- A project with no validation command gets no gate, and kGraf says so.

Reasoning: [0018], [0019], [0083], [0086].

### Permissions and sandbox

*Limits what a worker may do.*

You choose one permission mode. Only you can change it.

| Mode | Effect |
|---|---|
| Manual | Asks you. |
| Accept edits | Allows file edits. |
| Auto | Allows what is on your allow list. |
| Orchestrator decides | The orchestrator grants or refuses without asking you. |
| Bypass | Grants everything, with limits. It does not protect against prompt injection. |

Your deny rules hold in every mode. [Permissions](docs/USAGE.md#permissions) lists the other rules.

Commands run in the operating system's own sandbox:

| System | Mechanism |
|---|---|
| macOS | Seatbelt |
| Linux | Landlock, seccomp and namespaces |
| Windows | A separate local user, firewall rules and network filters, set up once with `kgraf sandbox setup` (needs administrator rights) |

Protection differs by system. Worker commands run with the network off, except as noted here. On Windows, name lookups (DNS) are not blocked, and without the setup step the network is not blocked at all. macOS denies reads only of credential and tool-config paths. See [Platform notes](docs/USAGE.md#platform-notes).

Workers build against dependencies you already installed, linked in read-only. Downloading dependencies needs your consent for that project. Reasoning: [0011], [0084], [0087], [0094], [0097].

### Work items and scheduling

*Organizes larger jobs as a tree, and can run them later.*

- A **work item** (also called a work node) is a unit of work shown in the graph. It splits into smaller ones until a piece fits one worker.
- A chain of steps that each wait for the one before is usually merged into one contract, since splitting it gains no parallelism.
- Whether an item is done or blocked is computed from the facts each time, not stored.
- You can hand the whole tree to the orchestrator, or pick items and an order.
- Limits on concurrent work and live agents are checked before anything starts.
- A run can be scheduled once or repeatedly. The desktop app's tray process fires schedules while the window is closed. A schedule with a missing key is disabled and says why.

Reasoning: [0014], [0016], [0017], [0052].

### Instructions and skills

*Reuses what you already wrote for other coding agents.*

kGraf gathers their instruction files and `SKILL.md` skills, plus folders you import, into one list. It keeps their order and source. Two different skills with one name are a conflict you resolve. Unreadable files are reported. Reasoning: [0053].

### Records on disk

*What kGraf remembers about a project, all under `.kgraf/`.*

| File | Holds |
|---|---|
| `graph.db` | The code graph, work items, file claims, run records and change log |
| `ledger.db` | Every model call |
| `schedule.db` | Which scheduled runs have been claimed |
| `runs/` | Transcripts and traces |

The desktop app follows the change log, so it sees every write. kGraf adds `.kgraf/` to the repository's local exclude file and leaves your `.gitignore` alone. Reasoning: [0007].

### Desktop app

*A native window that shows the graph and takes your instructions.*

It is written in Rust with egui and `wgpu`. It has no web view and can run without a GPU, in a CPU mode that it names.

- The main view is the **galaxy**: code, agents and work items drawn as points in clusters. Code points are gray and sized by their number of connections. Color marks only state, such as selected, needs input or failed.
- There is one text box for instructions. Approvals are answered in place, and search results are highlighted on the graph.
- Large graphs fold children into parents. Click to expand.
- The layout stays put: a small code change moves little on screen.
- There is no board or list view of work.
- An activity card shows recent events, each linked to its place in the graph.
- Settings include light and dark themes and color-vision modes.

The interface rules are in [docs/STYLE_GUIDE.md](docs/STYLE_GUIDE.md). Reasoning: [0003], [0054], [0058], [0068], [0070].

### Diagnostics

*A local log to help you report problems.*

kGraf keeps one size-capped file of usage counts and errors. It holds no file contents, prompts, replies or keys, and kGraf never sends it. `kgraf diag show` prints it, and `kgraf diag export` makes a copy you can share. Reasoning: [0069].

## Glossary

| Term | Meaning |
|---|---|
| Attempt | One worker's try at one contract, in its own worktree. |
| Contract | One piece of planned work, with its instruction, writable files, check and prerequisites. |
| Gate | Your project's validation command, run on merged work. |
| Hand-back | A worker returning its unfinished work to the orchestrator. |
| Ledger | The local record of model calls. It shows if it was edited. |
| Orchestrator | The agent that plans and directs the workers. |
| Route | One way to reach a model: a vendor, a request format and an address. |
| Run | One execution of an instruction, from plan to merged work. |
| Run branch | The git branch `kgraf/<run>`, where a run's work collects. |
| Shortfall | A worker's report that it was refused something it needs, or that its instructions were not enough. |
| Slice | The part of the code graph given to a worker as context. |
| Work item (work node) | A unit of work shown in the graph. |
| Worker | An agent that carries out one contract. |
| Worktree | A separate git checkout of the same repository. |
| Write lease | A worker's exclusive claim on the files it will write. |

## Crate map

| Crate | Holds |
|---|---|
| `kgraf-core` | Ids, token counts, money, budgets, the color palette |
| `kgraf-graph` | Chunker, SQLite store, queries, slices, co-change, leases, work nodes, ranking |
| `kgraf-provider` | The provider interface, ledger, stream decoder, rate limits |
| `kgraf-provider-anthropic`, `-openai`, `-bedrock`, `-google` | One adapter crate per wire protocol |
| `kgraf-fleet` | Route catalog and credentials |
| `kgraf-decide` | The typed-decision interface (no model weights ship) |
| `kgraf-instructions` | Instruction and skill inventory |
| `kgraf-runtime` | The worker loop |
| `kgraf-tools` | Worker tools and command policy |
| `kgraf-secrets` | Secret detection and redaction |
| `kgraf-tls` | The shared TLS settings and the key exchange check at run start ([0103]) |
| `kgraf-mcp` | MCP client (`kgraf-mcp-test-server` is for tests only) |
| `kgraf-session` | Transcripts, approvals, skills during a run |
| `kgraf-capacity` | Maximum parallelism for this machine |
| `kgraf-orchestrator` | Planning, contracts, checks, gates, run record, scheduling loop |
| `kgraf-host` | Run setup shared by the command line and the app |
| `kgraf-schedule` | Recurrence rules and claims |
| `kgraf-ingest`, `kgraf-interpret` | Document parsing and interpretation |
| `kgraf-sandbox` | Worktrees, sandboxes, merging, build folders |
| `kgraf-galaxy` | Graph layout and renderer |
| `kgraf-shell` | The desktop app (`kgraf-app`) |
| `kgraf-cli` | The `kgraf` command |
| `kgraf-diag` | Local usage counts and errors |
| `kgraf-bench-briefs` | A benchmark of how well each model follows instructions |
| `kgraf-tbench-bridge` | Benchmark only: runs worker commands in a Terminal-Bench container. Not shipped |
| `kgraf-soak` | Development only: many runs in one process. Not shipped |
| `kgraf-crosslimit-hammer` | Development only: a second process for testing shared rate limits. Not shipped |
| `kgraf-wintest` | Development only: runs cross-built Windows tests on a machine without Rust. Not shipped |

## Not built yet

- Co-change below the file level, learning from collisions kGraf observes itself, and a policy for repositories with little history.
- Enforcing project-document rules that name no file path. A rule that forbids named paths removes matching writes from the plan. Other rules are only passed to workers as instructions.
- Lists of backup models that a worker takes over and keeps.
- A tool that lets a worker search for tools that were not loaded at the start.
- A stated purpose on each tool call.
- Requiring an agreed roadmap before work starts. A direct instruction runs without one.
- A tree view that shows which run handed work to which.
- Links from a work item to the code it is expected to change.
- Glow effects in the graph.
- Call traces shown on graph nodes.
- Isolating workers by any means other than git worktrees.
- Adding a worker's edits to the code graph before they are merged.

[0003]: docs/decisions/0003-graph-is-the-only-surface.md
[0004]: docs/decisions/0004-single-orchestrator.md
[0006]: docs/decisions/0006-provider-layer-shape.md
[0007]: docs/decisions/0007-persistence-and-event-spine.md
[0008]: docs/decisions/0008-cost-position.md
[0009]: docs/decisions/0009-disjoint-state-write-discipline.md
[0011]: docs/decisions/0011-sandboxing-per-platform.md
[0012]: docs/decisions/0012-heterogeneous-specialization-primary.md
[0013]: docs/decisions/0013-document-corpus-seeds-the-graph.md
[0014]: docs/decisions/0014-work-node-hierarchy-and-execution-control.md
[0016]: docs/decisions/0016-scheduler-scope-is-the-whole-work-graph.md
[0017]: docs/decisions/0017-concurrency-limits-and-settings.md
[0018]: docs/decisions/0018-continuous-merge-and-gate-nodes.md
[0019]: docs/decisions/0019-gates-at-hierarchy-joins-and-tests-in-done.md
[0020]: docs/decisions/0020-cochange-is-the-collision-relation.md
[0022]: docs/decisions/0022-stop-predicting-lock-at-runtime.md
[0025]: docs/decisions/0025-scoping-depth-and-chunk-size.md
[0027]: docs/decisions/0027-contracts-are-amended-or-superseded.md
[0031]: docs/decisions/0031-closing-the-vacuity-and-handshake-holes.md
[0038]: docs/decisions/0038-call-resolution-is-proximity-scoped-and-fanout-bounded.md
[0039]: docs/decisions/0039-accounting-is-enforced-by-an-unforgeable-call-token.md
[0041]: docs/decisions/0041-openai-compatible-is-two-protocols-and-vendors-live-in-a-catalog.md
[0043]: docs/decisions/0043-one-shared-prefix-many-private-slices.md
[0048]: docs/decisions/0048-deadlock-is-prevented-by-the-registry-and-arbitrated-by-the-orchestrator.md
[0049]: docs/decisions/0049-file-leases-over-serialize-and-sub-file-leases-need-stable-identity.md
[0052]: docs/decisions/0052-scheduled-runs-are-in-scope-with-a-background-process.md
[0053]: docs/decisions/0053-instructions-and-skills-are-ingested-from-the-user-s-existing-agents.md
[0054]: docs/decisions/0054-a-native-rust-shell-that-runs-without-a-gpu.md
[0056]: docs/decisions/0056-long-running-tasks-resume-from-a-run-state-record.md
[0057]: docs/decisions/0057-compaction-never-rewrites-and-runs-re-ground-on-the-original-instruction.md
[0058]: docs/decisions/0058-the-galaxy-layout-stays-solver-free.md
[0059]: docs/decisions/0059-the-ledger-is-an-event-sourced-hash-chain-with-an-external-tip.md
[0064]: docs/decisions/0064-presumed-work-nodes-from-the-roadmap.md
[0065]: docs/decisions/0065-calls-stay-in-their-language-extractors-are-stamped-a-tags-tier.md
[0068]: docs/decisions/0068-large-graphs-fold-children-into-parents.md
[0069]: docs/decisions/0069-local-diagnostics-clarifies-no-telemetry.md
[0070]: docs/decisions/0070-color-vision-modes-live-only-in-kgraf.md
[0071]: docs/decisions/0071-transcript-secret-scrubbing.md
[0072]: docs/decisions/0072-cross-process-rate-limits-sqlite-gcra.md
[0073]: docs/decisions/0073-merge-conflicts-get-a-resolver-worker.md
[0074]: docs/decisions/0074-speculative-merge-reports-and-never-delays.md
[0075]: docs/decisions/0075-routing-by-coupling-and-measured-capability.md
[0080]: docs/decisions/0080-kgraf-does-not-limit-spend.md
[0082]: docs/decisions/0082-at-most-two-coupled-contracts-in-flight.md
[0083]: docs/decisions/0083-host-writes-never-follow-a-link-and-merge-back-holds-the-declared-writes.md
[0084]: docs/decisions/0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md
[0086]: docs/decisions/0086-empty-attempts-checked-against-a-placeholder.md
[0087]: docs/decisions/0087-dependencies-fetched-on-the-host-with-consent.md
[0089]: docs/decisions/0089-models-of-every-kind-are-routes.md
[0094]: docs/decisions/0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md
[0095]: docs/decisions/0095-a-worker-that-cannot-hand-back-is-compacted-once-by-the-runtime.md
[0096]: docs/decisions/0096-the-round-budget-is-a-progress-checkpoint.md
[0097]: docs/decisions/0097-windows-commands-run-as-a-dedicated-sandbox-user.md
[0103]: docs/decisions/0103-post-quantum-key-exchange-for-all-outbound-tls.md
