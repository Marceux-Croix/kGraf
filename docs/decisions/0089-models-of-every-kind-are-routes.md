# Decision 0089: You can add models of any kind; the orchestrator decides when to use them

**Status:** Accepted
**Related:** [decision 0006](0006-provider-layer-shape.md), [decision 0042](0042-a-decider-seam-cpu-first-wire-format-targeted-calibration-gated.md), [decision 0045](0045-the-local-decider-loses-to-the-frontier-and-the-seam-stays.md), [decision 0102](0102-a-configured-decider-is-consulted-in-shadow-at-triage.md)

## In short

Besides chat models, you can add three other kinds:

- **Embedding** models turn text into numbers to compare meaning.
- **Rerankers** sort search results.
- Small **decision models** answer a fixed-form question with a probability.

A **route** is one way to reach a model: a vendor, a request format and an address, and you state its kind. The main agent (the **orchestrator**) decides when to use it. None is used unless you add it.

Words used on this page:

- A **worker** is an agent that carries out one task.
- A **contract** is one task of the plan, with the files it may write and its check.
- The **ledger** is kGraf's local record of every model call and its cost.
- An **interface** is the agreement on code that one task builds and another uses.
- The **shared prefix** is the identical text every worker's request starts with.

## Context

A chat-only provider layer cannot hold these models, though users may run them beside their chat models. Any kind of model should be addable the same way.

## Decision

- **Kinds.** `generative` (the default: prose and tool calls), `typed-decision` (`/v1/systemone`), `embedding` (`POST /embeddings`) and `rerank` (`POST /rerank`). The list is open. A new kind adds rows to a few tables, a call interface and a tool, with no edits to existing code.
- **Declaring.** `--route` and `--planner` are generative only. Other kinds are `--model-route kind=route:model` on `kgraf orchestrate` and `kgraf schedule run-now`, or `model_routes` in `run.json`. The route's usual credential applies.
- **Which routes serve which kinds** is listed per route, with the vendor page it rests on and a confidence. Embedding: `openai`, `google`, `ollama`, `llama-cpp`, `tei`, `azure-openai` and `azure-openai-responses`. Rerank: `together`, `llama-cpp`, `tei`. Typed decision: the local `systemone` route. Only embedding on `openai` is verified against a live service; see [MODEL-SUPPORT.md](../MODEL-SUPPORT.md).
- **Kinds never cross.** A wrong combination is refused, and nothing is rerouted.
- **Use.** The tools `decide`, `embed` and `rerank` appear in every worker of a run that declares such a route; a contract names them like any tool. The planning model may also call them, for at most four rounds of eight calls.
- **Accounting.** Every call takes a ledger entry and settles its input tokens. A reply without usage, or with zero usage for non-empty input, raises and leaves the entry open. Unpriced models show as unpriced, never $0, and are not refused. Model-tool spend is part of the run's spend. Rate limits apply to model routes, under keys separate from chat.
- **Bounds.** Over-long embedding input is split into requests (2,048 inputs, about 100,000 bytes; 32 inputs on `tei`; 100 texts on `google`); empty text is refused. `embed` takes at most 32 texts and returns vectors only up to 32 KB, else pairwise similarities. `rerank` takes at most 256 documents, fewer where a route says so (32 on `tei`). Ollama and Text Embeddings Inference use their native endpoints with truncation off.
- **A typed answer is well formed, not verified.** No decision model is used for the interface handshake (the comparison of what two agents expect of shared code) ([decision 0045](0045-the-local-decider-loses-to-the-frontier-and-the-seam-stays.md)).
- **One optional check.** When kGraf sorts a request as one task or a full plan, it can also ask a decision model. It records the answer without acting on it ([decision 0102](0102-a-configured-decider-is-consulted-in-shadow-at-triage.md)).

## Options rejected

- One wide code interface with a kind flag.
- A fixed list of kinds that every crate must match on.
- A catalog entry per endpoint.
- Mixing kinds into `--route`.
- Granting these tools per contract: it would split the shared prefix.
- Existing client crates: they bring their own client and usage types and offer no rerank.

## Consequences and limits

- A run with no model route is unchanged.
- `together` does not serve embeddings here (its reply reports no usage) and its rerank reply model name is not checked. `google` truncates over-long input without an error.
- Cohere's `/v2/rerank` is not served: it bills in search units.
