# Decision records

A decision record explains one design choice: the problem, what was decided, why, what was rejected, and what the choice costs or leaves open. Read one when you want to know why kGraf works the way it does. Each starts with a short plain summary. A record marked superseded has been replaced, in whole or in part, by the record it links to.

## Words used in these records

| Word | Meaning |
|---|---|
| Agent | A model working in a loop: it asks for tools, sees the results and continues. |
| Orchestrator | The one agent that plans your request and directs the others. |
| Worker | An agent that carries out one task. |
| Contract | One task of the plan: the instruction, the files it may write and how it is checked. |
| Run | Your request and all the work done for it. |
| Graph | The picture kGraf draws of your code and tasks. You work through it. |
| Provider | A company or local server that runs models. |
| Route | One way to reach a model: a vendor, a request format and an address. |
| Adapter | The code that speaks one provider's request format. |
| Gate | A step that runs your tests on merged work. |
| Lease | A lock that lets one worker at a time write a file. |
| Worktree | A separate copy of your git repository where a worker edits. |
| Sandbox | Operating system limits on what a command can read, write and connect to. |
| Interface | The agreement on code that one task builds and another uses. |
| Stub | Placeholder code that declares a function without implementing it. |
| Compaction | Shrinking a worker's conversation so it fits in the model's memory. |
| Ledger | kGraf's local record of every model call and its cost. |
| Decision model | A small model that answers a fixed-form question with a probability. Also called a decider. |
| Land | Merge a run's finished work into your own branch. |

## Read these ten first

1. [0001](0001-native-agent-loop.md) kGraf calls model providers itself and runs its own agent loop. It does not wrap another coding agent.
2. [0003](0003-graph-is-the-only-surface.md) You direct work through a graph of your code and tasks, and one text box. There is no task board.
3. [0004](0004-single-orchestrator.md) One main agent plans and directs the work. The other agents do the tasks.
4. [0009](0009-disjoint-state-write-discipline.md) Two agents never write the same file at once. Tests or the compiler decide what is accepted.
5. [0018](0018-continuous-merge-and-gate-nodes.md) Checked work is merged at once, and your tests run as steps in the plan.
6. [0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md) You choose how much agents may do without asking. Some limits hold in every mode.
7. [0011](0011-sandboxing-per-platform.md) Each operating system gets its own command restrictions, and kGraf says how strong they are.
8. [0067](0067-every-agent-is-an-addressable-session.md) You can open and message every agent, and one slider limits how many run at once.
9. [0043](0043-one-shared-prefix-many-private-slices.md) All agents' requests start with identical text, so providers can cache it and each agent's own material follows.
10. [0008](0008-cost-position.md) Expect kGraf to cost more than one good single agent. It is justified by control and visibility.

## All records by theme

### The product and how you use it

- [0002](0002-rust-tauri-local-desktop.md) **Rust core, local only, all platforms.** kGraf runs on your own machine, on macOS, Windows and Linux. There is no hosted version.
- [0003](0003-graph-is-the-only-surface.md) **The graph is the only work surface; no kanban.** You direct work through a graph of your code and tasks, and one text box. There is no task board.
- [0014](0014-work-node-hierarchy-and-execution-control.md) **Work is a tree of nodes, with progress and blocking computed, and two ways to run it.** A plan is a tree of tasks. kGraf picks the order, or you do.
- [0015](0015-dynamic-graph-and-local-perturbation.md) **The graph changes during work, and only the changed part moves.** Tasks appear and finish while you watch, and only the changed part of the graph moves.
- [0016](0016-scheduler-scope-is-the-whole-work-graph.md) **The scheduler works over the whole work graph.** Any task whose prerequisites are done can start, whichever part of the plan it belongs to.
- [0017](0017-concurrency-limits-and-settings.md) **Limited autonomy, a concurrency setting, and a settings screen.** kGraf works on its own only within limits it checks first. You set how much runs at once.
- [0032](0032-search-is-primary-navigation.md) **Search is a way to navigate, and its results are a selection on the graph.** A search field finds code and tasks, and marks the matches on the graph.
- [0034](0034-one-text-surface.md) **One text panel, fed by selection or search.** One panel beside the graph shows agents' conversations and search results.
- [0052](0052-scheduled-runs-are-in-scope-with-a-background-process.md) **Scheduled runs are in scope, and the app may run in the background.** Runs can be scheduled, and the app can wait in the system tray to start them.
- [0054](0054-a-native-rust-shell-that-runs-without-a-gpu.md) **A native Rust shell that runs without a GPU.** A native desktop app that also works without a graphics card.
- [0058](0058-the-galaxy-layout-stays-solver-free.md) **The graph layout uses no physics simulation.** The graph is laid out without physics simulation, so adding code does not shake it.
- [0061](0061-windows-msi-via-wixl.md) **The Windows MSI is built with `wixl` (msitools).** The Windows installer is built on macOS or Linux with an open-source tool.
- [0062](0062-rename-to-kgraf.md) **The product is named kGraf, and state left by the former name Haustoria keeps working.** Projects set up under the former name, Haustoria, are moved over on first use.
- [0063](0063-one-live-activity-card-routing-back-to-the-graph.md) **One small list of recent events, each linked to the graph.** One small card lists recent events, and each row leads to its place on the graph.
- [0064](0064-presumed-work-nodes-from-the-roadmap.md) **Open items in your planning documents appear on the graph.** Open items in your roadmap appear on the graph before you approve any work.
- [0066](0066-a-project-switcher-in-the-guide.md) **Several projects open in one window, switched from the navigation rail.** Several projects share one window, and a side list shows which needs you.
- [0068](0068-large-graphs-fold-children-into-parents.md) **Large graphs fold detail into parent items to stay readable.** Large codebases are drawn with detail folded away until you click to open it.
- [0069](0069-local-diagnostics-clarifies-no-telemetry.md) **Local-only diagnostics, and what "no telemetry" means.** Nothing is sent anywhere. A local file of errors is yours to export and share.
- [0070](0070-color-vision-modes-live-only-in-kgraf.md) **Color vision modes live in kGraf's own theme code, chosen by measurement.** Extra color sets for four kinds of color vision deficiency.
- [0100](0100-the-plan-is-a-living-work-graph.md) **The plan stays open, and you can change it while work goes on.** You can change your request mid-run, and only the difference is planned again.
- [0101](0101-folded-parents-draw-their-edges-and-answer-the-keyboard.md) **Folded items on the graph keep their links and stay folded.** Folded items on the graph keep their links, and your folding choices are saved.

### Orchestration and coordination

- [0004](0004-single-orchestrator.md) **A single orchestrator holds full directional control.** One main agent plans and directs the work. The other agents do the tasks.
- [0009](0009-disjoint-state-write-discipline.md) **Workers read widely, write separately, and are checked by a verifier.** Two agents never write the same file at once. Tests or the compiler decide what is accepted.
- [0012](0012-heterogeneous-specialization-primary.md) **Different specialists on different parts is the primary mode.** Parts of a problem go to different agents chosen for them. Several tries at one part are optional.
- [0018](0018-continuous-merge-and-gate-nodes.md) **Work merges as soon as it is verified, and quality gates are steps in the graph.** Checked work is merged at once, and your tests run as steps in the plan.
- [0019](0019-gates-at-hierarchy-joins-and-tests-in-done.md) **Every parent node has a check, and done includes tests.** A check must pass where tasks are combined, and a task is not done without passing tests.
- [0020](0020-cochange-is-the-collision-relation.md) **kGraf records which files change together, keeps every pair, and does not use a call graph to predict collisions.** Files that changed together before are the clue to which tasks may clash.
- [0021](0021-cold-start-policy.md) **A new project has no history, so kGraf starts by guessing which tasks may clash.** A new repository has no history, so kGraf guesses from the folder layout and relies on tests to catch mistakes.
- [0022](0022-stop-predicting-lock-at-runtime.md) **Do not predict collisions; lock files, and test merged work.** Agents lock the files they write, and merged work is tested. kGraf does not try to guess clashes.
- [0023](0023-the-coordination-curse.md) **Preventing collisions does not by itself make concurrent agents work.** Stopping agents from overwriting each other does not make them succeed together. Parallel work must prove its worth.
- [0024](0024-the-orchestrator-is-the-hypothesis.md) **Supervision by one orchestrator is a hypothesis to be tested with three setups.** Whether one directing agent helps the others is untested. A three-way comparison is planned.
- [0025](0025-scoping-depth-and-chunk-size.md) **Specify interfaces deeply, and treat piece size as a setting to tune.** What each task must deliver is spelled out closely. Smaller tasks are not automatically better.
- [0026](0026-agent-communication-is-durable-prose.md) **An agreement between two tasks is a signature and a test; agents talk in plain English saved in the repository.** Two agents that depend on each other agree through a function declaration and a test, written down in the repository.
- [0027](0027-contracts-are-amended-or-superseded.md) **A bad agreement between tasks is marked, then changed or replaced, never silently edited.** A wrong agreement between tasks is added to or replaced. The old record stays.
- [0029](0029-agents-may-challenge-a-contract.md) **Workers may challenge an agreement between tasks; the orchestrator decides.** An agent can question an agreement between tasks. The main agent decides.
- [0030](0030-mechanical-classification-and-early-detection.md) **Checks on agreements between tasks: catch faults before work starts, and judge changes by running tests.** Agreements between tasks are compiled and tested before agents write code.
- [0031](0031-closing-the-vacuity-and-handshake-holes.md) **An agreement's test must be able to fail and to pass, and each worker writes what it expects of the other.** The test for an agreement must tell right code from wrong, and each agent states what it expects of the other.
- [0033](0033-dependency-is-observed-not-predicted.md) **kGraf watches what an agent reads, instead of asking it to predict what it depends on.** kGraf notes what an agent has read and tells it when that changes.
- [0035](0035-challenge-escalation.md) **The orchestrator may overturn itself, and a challenge raised twice goes to you.** The main agent can reverse its decision. A repeated dispute comes to you.
- [0036](0036-what-counts-as-a-clear-error.md) **An error is clear when it can be checked against a record.** A dispute is clear-cut when something written down settles it.
- [0037](0037-rejections-name-their-artifact.md) **A rejected challenge names what it was checked against, or says it is judgment.** Refusing a dispute means naming the written record, or saying it is a judgment call.
- [0048](0048-deadlock-is-prevented-by-the-registry-and-arbitrated-by-the-orchestrator.md) **Workers lock files all at once, so they cannot deadlock, and the orchestrator decides who waits.** An agent gets all its file locks at once or none, so agents cannot block each other forever.
- [0049](0049-file-leases-over-serialize-and-sub-file-leases-need-stable-identity.md) **Locking whole files makes about half of waits unnecessary; locking parts needs ids that stay put.** Locking whole files causes avoidable waits. Locking single functions needs names that stay stable.
- [0050](0050-sub-file-leases-are-keyed-on-hierarchical-node-ids.md) **A lock on part of a file uses an id built from the code's structure, and a vanished id is refused.** A lock on part of a file names that piece of code, never line numbers.
- [0073](0073-merge-conflicts-get-a-resolver-worker.md) **When two changes conflict, one worker tries to combine them first.** When two changes conflict, one agent tries to combine them before the task is redone.
- [0074](0074-speculative-merge-reports-and-never-delays.md) **Trial merges report conflicts early and never delay a merge.** Unfinished work is test-merged to warn of conflicts early. It never delays anything.
- [0076](0076-consumers-write-a-test-of-what-they-expect.md) **A task that uses another's code first writes a test of what it expects.** A task that will use another's code writes a test that the builder must pass.
- [0077](0077-results-carry-the-producer-s-reasons.md) **A worker's result carries its own written reasons, for a dependent worker to read.** An agent can leave a short note of its reasons for later tasks that build on its work.
- [0078](0078-handshake-mismatch-diagnosis-and-the-checks-default.md) **How kGraf compares what two agents expect of shared code.** How kGraf compares two agents' written expectations of shared code. These checks are off by default.
- [0079](0079-a-cross-vendor-review-at-the-interface.md) **A producer's delivery can get one review from a model of another vendor; off by default.** Optionally, a model from another vendor reviews finished work once, as advice.
- [0081](0081-stubs-land-on-the-integration-branch-first.md) **Placeholder code for shared interfaces is committed before work starts.** Unimplemented function declarations are committed first, so agents build against code that compiles.
- [0082](0082-at-most-two-coupled-contracts-in-flight.md) **At most two closely related tasks run at once.** At most two closely related tasks run at the same time.
- [0085](0085-retry-route-diversity.md) **A failed task is retried on a different model unless one was fixed.** A failed task is retried on another model, unless you fixed the model.
- [0086](0086-empty-attempts-checked-against-a-placeholder.md) **Work that changed nothing or left a placeholder is not accepted blindly.** Work that changed nothing, or left code unimplemented, is not accepted on a passing check alone.

### Agents, context and tools

- [0028](0028-no-pruning.md) **Conversation files are never pruned.** Saved conversations between agents are never deleted or shortened.
- [0043](0043-one-shared-prefix-many-private-slices.md) **Workers' requests start with the same text, and their own material comes after.** All agents' requests start with identical text, so providers can cache it and each agent's own material follows.
- [0053](0053-instructions-and-skills-are-ingested-from-the-user-s-existing-agents.md) **kGraf reads the instructions and skills you already use with other agents.** kGraf reads the instructions and skills you use with other agents, and enforces each skill's tool limits.
- [0056](0056-long-running-tasks-resume-from-a-run-state-record.md) **A long run saves its state and can resume; the graph is its memory.** A crashed or stopped run resumes from saved state instead of planning again.
- [0057](0057-compaction-never-rewrites-and-runs-re-ground-on-the-original-instruction.md) **A full conversation is trimmed, not rewritten, and runs re-read your instruction.** Old tool output is hidden or dropped, not summarized, and runs re-read your instruction.
- [0067](0067-every-agent-is-an-addressable-session.md) **You can open and message every agent, and one slider limits how many run.** You can open and message every agent, and one slider limits how many run at once.
- [0095](0095-a-worker-that-cannot-hand-back-is-compacted-once-by-the-runtime.md) **A full worker that cannot split its task gets its conversation summarized.** An agent whose memory is full, and cannot split its task, gets its conversation summarized.
- [0096](0096-the-round-budget-is-a-progress-checkpoint.md) **A worker gets more model turns only while it makes progress.** An agent gets more model turns only while its files or test results improve.
- [0099](0099-replace-in-file-is-an-edit-tool-that-needs-no-patch-format.md) **`replace_in_file` is an edit tool that needs no patch format.** A simple edit tool that replaces one exact piece of text.

### Models and providers

- [0001](0001-native-agent-loop.md) **kGraf implements its own agent loop against provider APIs.** kGraf calls model providers itself and runs its own agent loop. It does not wrap another coding agent.
- [0005](0005-internal-envelope-and-protocols.md) **kGraf uses one message format inside, based on Anthropic's, and no network protocol between agents.** All messages inside kGraf use one format, and agents do not talk over a network protocol.
- [0006](0006-provider-layer-shape.md) **Hand-written provider clients, a small core interface with optional capabilities, and accounting per protocol.** kGraf writes its own code for each model provider, and counts tokens according to how each one reports them.
- [0008](0008-cost-position.md) **kGraf makes no token-savings claim.** Expect kGraf to cost more than one good single agent. It is justified by control and visibility.
- [0041](0041-openai-compatible-is-two-protocols-and-vendors-live-in-a-catalog.md) **"OpenAI-compatible" is two request formats, and a table records which vendor uses which.** OpenAI has two request formats. kGraf speaks both and records which vendor uses which.
- [0042](0042-a-decider-seam-cpu-first-wire-format-targeted-calibration-gated.md) **A separate interface for small yes-or-no, choice and score decisions.** kGraf can use small models that answer narrow fixed-form questions. None ships with it.
- [0044](0044-an-adapter-is-verified-against-a-running-speaker.md) **An adapter is checked against a real server, not its own mock.** Code that talks to a provider is accepted only after it has worked against a real server.
- [0045](0045-the-local-decider-loses-to-the-frontier-and-the-seam-stays.md) **kGraf ships no small local model for predicting which changes interfere.** Small local models did no better than guessing whether two changes would clash, so none ships for that.
- [0046](0046-the-local-decider-negative-is-a-category-error.md) **The collision question needed reasoning, which this kind of model does not do.** Predicting clashes needs step-by-step reasoning, which these small models do not do.
- [0047](0047-the-local-decider-question-was-answered-and-the-seam-is-rescoped.md) **A simple file-overlap check does the job, so no small model is used for it.** Counting the files two changes share predicts clashes well enough, so no model is used.
- [0051](0051-single-user-and-hosted-mcp-servers-are-allowed.md) **kGraf stays single-user; hosted MCP servers are allowed.** One user per machine. Outside tool servers may be local or hosted.
- [0072](0072-cross-process-rate-limits-sqlite-gcra.md) **Rate limits are shared across processes through a file on disk, with no silent fallback.** All kGraf programs on your machine together stay within a provider's rate limit.
- [0075](0075-routing-by-coupling-and-measured-capability.md) **Optional choice of model by past results for each kind of task.** Optionally, each kind of task goes to the model with the best record on it.
- [0080](0080-kgraf-does-not-limit-spend.md) **kGraf does not limit spend.** There is no spending limit. Every cost is still recorded.
- [0089](0089-models-of-every-kind-are-routes.md) **You can add models of any kind; the orchestrator decides when to use them.** Models that compare text, sort search results or answer fixed-form questions can be added.
- [0090](0090-google-adapters.md) **Three ways to reach Google's models.** Three ways to reach Google's models. Built, not yet run against the live services.
- [0091](0091-bedrock-converse-adapter.md) **AWS Bedrock is reached through the Converse operations.** Support for Amazon's Bedrock model service. Built, not yet run against the live service.
- [0092](0092-azure-openai-transport.md) **Azure OpenAI works through kGraf's existing OpenAI support.** Support for OpenAI models hosted on Microsoft Azure. Built, not yet run against the live service.
- [0098](0098-one-reasoning-level-setting-covers-every-model-call.md) **One reasoning-level setting covers every model call.** One setting controls how much models "think" before answering.
- [0102](0102-a-configured-decider-is-consulted-in-shadow-at-triage.md) **A small decision model can be asked for comparison, but decides nothing.** A small model can be asked whether a request needs a full plan. Its answer is only compared.

### Security and permissions

- [0011](0011-sandboxing-per-platform.md) **A sandbox per platform, with its real strength shown.** Each operating system gets its own command restrictions, and kGraf says how strong they are.
- [0071](0071-transcript-secret-scrubbing.md) **Secrets are removed from records before they are saved or shown.** API keys and other secrets are removed before conversations are saved or shown.
- [0083](0083-host-writes-never-follow-a-link-and-merge-back-holds-the-declared-writes.md) **kGraf never writes through links, and merges stay within declared files.** kGraf never writes through symbolic links, and merges stay within the files a task declared.
- [0084](0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md) **Workers run an allowlist of build and test commands in the sandbox, with the network off.** Agents may run a fixed list of build and test commands without asking, inside a restricted environment with no network.
- [0087](0087-dependencies-fetched-on-the-host-with-consent.md) **Dependencies are fetched by kGraf, with your consent, never by a worker.** kGraf downloads missing packages only with your consent. Agents never do.
- [0088](0088-worker-worktrees-deleted-after-use-unless-kept.md) **Worker worktrees and their builds are deleted after use unless you keep them.** Each agent's copy of the repository is deleted after use, unless you keep it.
- [0093](0093-a-worker-reports-a-shortfall-and-the-orchestrator-grants-within-the-operator-ceiling.md) **What happens when a worker is refused something it needs.** An agent that is refused something reports it. kGraf grants it, adds instructions or asks you.
- [0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md) **Permission modes set by the user, the limits Bypass keeps, grouped permission requests, and plan review before dispatch.** You choose how much agents may do without asking. Some limits hold in every mode.
- [0097](0097-windows-commands-run-as-a-dedicated-sandbox-user.md) **On Windows, sandboxed commands run as a dedicated local sandbox user.** On Windows, agents' commands can run as a separate restricted Windows user.
- [0103](0103-post-quantum-key-exchange-for-all-outbound-tls.md) **Outbound connections are protected against future quantum computers.** Outgoing connections are protected against future quantum computers where the server allows it.

### Code graph, storage and engineering rules

- [0007](0007-persistence-and-event-spine.md) **One database per project, with status worked out when read.** Each project has one database file. It stores facts, and status is worked out when it is read.
- [0010](0010-galaxy-ui-stack.md) **The graph layout is computed once, saved, and stays in place.** Positions on the graph are computed once and saved, so the picture stays put as code changes.
- [0013](0013-document-corpus-seeds-the-graph.md) **A project's documents seed the graph, and kGraf imposes no format.** Your existing project documents become the plan, in whatever form they are written.
- [0038](0038-call-resolution-is-proximity-scoped-and-fanout-bounded.md) **Calls in the code graph are matched by name, by closeness, with a limit of 8.** A function call is linked to a definition by name and nearness. Very common names get no link.
- [0039](0039-accounting-is-enforced-by-an-unforgeable-call-token.md) **A call to a model provider does not compile unless it is recorded first.** A model call that is not recorded does not compile.
- [0040](0040-type-level-invariants-get-compile-fail-tests.md) **A rule the compiler enforces gets a test that the forbidden code fails to build.** Rules that the compiler enforces are tested with small programs that must fail to build.
- [0055](0055-reuse-existing-code-before-writing-new-code.md) **Reuse existing code before writing new code.** Open-source code with a suitable license is reused before new code is written.
- [0059](0059-the-ledger-is-an-event-sourced-hash-chain-with-an-external-tip.md) **The spend records are chained so that tampering shows.** The record of model calls shows if someone edited or deleted entries.
- [0060](0060-each-worktree-builds-into-its-own-target-directory.md) **Each worktree builds into its own target directory, seeded by a clone.** Each agent builds in its own folder, so it never runs another agent's compiled code.
- [0065](0065-calls-stay-in-their-language-extractors-are-stamped-a-tags-tier.md) **Function calls are never linked across programming languages.** A call in one language is never linked to a function in another.
