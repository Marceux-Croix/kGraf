# Decision 0001: kGraf implements its own agent loop against provider APIs

**Status:** Accepted

**Related:** [0002](0002-rust-tauri-local-desktop.md)

## In short

kGraf talks to model providers itself. A **provider** is a company or local server that runs models. kGraf does not wrap another company's coding agent. It runs its own **agent loop**: send a request, run the tools the model asks for, send the results back. This lets you see the cost of each task as it happens and use models from several providers in one job.

## Context

Three things kGraf promises need control of that loop.

- **Cost tracking.** You see the cost of each agent and task, live, on the graph (kGraf's on-screen map of your code and work). A wrapped command-line agent reports at best a summary afterward.
- **Context.** Agents read slices (selected pieces) of the code graph instead of whole files. A vendor agent manages its own context and can ignore the slice.
- **Mixed providers.** One job can use one model for scripting and a stronger one for architecture, and they can message each other. Vendor tools take their provider from process settings, so each worker would need its own process and file-based messaging.

## Decision

- **Workers** (the agents that do the work) are tasks inside the kGraf process, driven by a Rust loop directly against provider HTTP APIs.
- kGraf does not wrap any vendor agent command line, agent SDK or agent runner.
- Each worker holds its own provider, model, credentials, base URL and sampling settings. Nothing is inherited from process settings.
- Provider-specific behavior stays in adapter crates (the code for one request format) behind one interface.
- Every provider call goes through cost accounting. A path that reaches a provider uncounted is a bug.

## Why

Only a native loop gives exact accounting, enforced context assembly and per-worker provider settings. With a wrapped agent, the graph would show a guess about what the agents are doing.

## Options rejected

- **Wrap existing command-line agents.** Fastest to build, with mature tools for free. Cost becomes an estimate, context control becomes advice, and messaging between providers becomes files on disk.
- **A native loop plus a wrapped agent as one more provider.** Such an adapter could not meet the accounting and context rules. It would weaken them or stay second-class.

## Consequences and limits

- kGraf owns tools, retries, streaming, cancellation and context assembly. This is a lot of work that vendor agents already did.
- **Revisit if** a vendor publishes an embeddable agent runtime that does three things. It reports token use per call (including cache reads and writes), accepts context assembled outside it and allows provider settings per instance.
