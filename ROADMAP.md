# kGraf Roadmap

kGraf is pre-release software. This page lists what works today, what is in progress and what is
planned. [docs/USAGE.md](docs/USAGE.md) explains how to use it, and
[ARCHITECTURE.md](ARCHITECTURE.md) explains how it is built.

## Works today

**Code graph**

- Indexing your repository, querying the code graph and getting context slices (the parts of the
  code an agent needs), from the command line and the desktop app.

**Runs**

- One orchestrator agent splits your instruction into tasks and runs worker agents in parallel,
  each in its own git worktree and sandbox.
- Results are checked, tested and merged onto a separate run branch.
- Every model call and its tokens are recorded in the **ledger**, a local record that shows if it
  was edited. kGraf sets no spend
  limit, so set one in your provider's console.

**Models**

- Verified with the real service: Anthropic, OpenAI, Moonshot's Kimi and a local Ollama server
  for agents, and OpenAI for embeddings.
- Every other route is built but has not been run against the real service.
  [docs/MODEL-SUPPORT.md](docs/MODEL-SUPPORT.md) lists each one.
- You can also configure embedding models, rerank models and typed-decision models (which pick a
  value from a set you give) beside text models. The
  orchestrator decides when to use them.
- A **route** is one way to reach a model. You can set routes on the app's Settings page, with keys
  read from environment variables. If a project has a `.kgraf/run.json` file, its routes replace
  them.

**Your project's files and tools**

- Roadmap and to-do files shown as work items (units of work in the graph).
- MCP servers, and the instruction files of other coding agents.
- Secrets removed from saved transcripts.
- Dependencies are downloaded only after you allow it (`kgraf deps allow`).

**Desktop app**

- Schedules on work items, which run while the app sits in the tray. Tested against a live
  provider, but not by firing from the real tray icon.
- An update check, off unless you turn it on.

**Sandbox**

- Worker commands run with the network off on macOS and Linux.
- On Linux, reads outside the worktree are denied by default. On macOS only credential and
  tool-config paths are denied.
- On Windows, commands run as a separate low-privilege user after a one-time setup. Name lookups
  (DNS) are not blocked. Settings shows the sandbox strength of your machine.
- Workers cannot change your CI workflow files (`.github/workflows`). kGraf's editing tools refuse
  the write. If a shell command changes such a file, kGraf does not merge that worker's work.
- Worktrees and build folders are reused between attempts to save disk and time. Reuse is off on
  Windows, and on Linux without Landlock.

See [Platform notes](docs/USAGE.md#platform-notes).

## In progress

**Live sessions**

Built and tested with stand-in models. Not yet run end to end with a real provider.

- A run stays open and takes changes, re-planning only what differs.
- Small requests skip planning.
- You can edit an earlier instruction and run it again as a change.
- You can talk directly to the worker on a work item.
- kGraf suggests landing, and merges one commit onto your branch when you agree.
- For each of your requests, kGraf reports where the time went: model calls, your project's
  checks and builds, or kGraf's own work.
- Live changes, direct messages and priority for your messages on a shared local model server
  are off by default.
- Starting work while the plan is still arriving is on in the app and off on the command line.

**Coordination between workers**

- A dedicated worker that resolves merge conflicts. Built, not yet seen on a real conflict.
- Trial merges of unfinished work, and ordering that favors unrelated tasks. Built, but their
  cost and benefit in real runs are not measured.
- Optional checks of the interface between two tasks before work starts
  (`--contract-checks`, off by default).

**Performance**

- Targets for how much time kGraf itself may add, apart from model calls. Benchmarks check them.
  Today's targets are temporary and still loose.
- Reusing build folders should write less to disk. How much it saves is not yet measured on a
  large repository.

**Desktop app**

- Opening a work item in the graph to see its tasks, its progress, and its model calls and cost. This
  is built and passes automated tests, but has not been tried by hand.
- Starting a run from the window against a live provider.
- Firing a scheduled run from the real tray icon.

**Platforms and releases**

- Live testing of the untested routes, starting with Gemini, Vertex AI, Bedrock and Azure OpenAI.
- Full sandbox confinement on Windows. DNS lookups still leave the machine on Windows Server
  2025.
- Signed installers for macOS (notarized), Linux and Windows. Scripts build all three, but the
  packages are unsigned.
- A signature on update downloads. Today they are checked only against a checksum published
  beside them.

## Planned

- Handling a request that does not fit the current plan: attach it to an item in your project's roadmap,
  start a new project from it, or set it aside.
- Frame-time measurements of the graph with 10,000 nodes on a machine without a GPU.
- Exact token counts for each part of an agent's context. Today the parts show "not measured".
- Reading rules from your project documents and enforcing them on the orchestrator.
- A Settings view of what reasoning trace each model can return.
- Checking on a run, or sending a note, from your phone through a messaging app.
