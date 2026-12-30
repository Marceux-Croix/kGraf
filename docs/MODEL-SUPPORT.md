# Model support: what is verified and what is not

This page is for anyone choosing a model to run with kGraf, the tool that runs AI coding
workers on your code. It tells you which connections have worked against the real service, which
have not been tried, and what is known to go wrong.

A **route** is one way to reach a model: one vendor, one request format (the **wire**) and one
address. You name a route as `--route <route id>:<model name>`. Setup and commands are in the
[usage guide](USAGE.md).

## The short version

- **Verified for orchestrator and worker models** (the orchestrator plans the work; workers do it): `anthropic`, `openai`, `kimi-anthropic`, `kimi`,
  `ollama`.
- **Verified for embeddings:** `openai`.
- **Everything else is built and untested.** It passes tests against recorded replies only and
  may fail on its first live call.
- Verified means one real exchange was recorded. It does not cover every model or feature on
  that route.
- `kgraf providers` shows the confidence of each route. `kgraf providers --verified-only`
  lists the verified ones.

## What the statuses mean

**VERIFIED.** One request and one response were exchanged with the real service, through the
same code a run uses, and recorded: the request, the reply, the model the service named, the
token usage it reported, and the matching entry in the **ledger** (kGraf's local record of
every model call). It does not cover other models on the route, features the record does not
name (streaming, caching, reasoning summaries) or later code changes.

**BUILT, UNTESTED.** The code for the route exists. Its tests use replies written from the
vendor's documentation or copied from the vendor's source. Such a test repeats the assumption
the code was written from, so it cannot show that the service answers that way.

On the first live call of an untested route, check the recorded token usage. Services have been
seen to accept a setting and ignore it with a success reply, to replace a model name without
saying so, and to report usage in a shape that differs from their documentation. kGraf refuses
some of these cases (a different model name in the reply, missing usage). The ledger then has no
settled cost for that call. `kgraf unreconciled` lists such calls, and
`kgraf unreconciled resolve <call-id>` closes one with your provider's figures.

## Model kinds

A route serves one or more **model kinds**. It serves a kind other than generative only where
the vendor documents that endpoint at the route's address.

| Kind | What it returns |
|---|---|
| generative | Text and tool calls. Runs the orchestrator and the workers. |
| typed-decision | One value from a set of allowed answers, with a probability. |
| embedding | One vector per text. |
| rerank | A relevance score for each document against a query. |

## Verified routes

Dates are UTC.

| Kind | Route id | Vendor | Wire | Status |
|---|---|---|---|---|
| generative | `anthropic` | Anthropic | `anthropic-messages` | VERIFIED, recorded live exchange, 2026-09-28 |
| generative | `openai` | OpenAI | `openai-responses` | VERIFIED, recorded live exchange, 2026-09-26 |
| generative | `kimi-anthropic` | Moonshot (Kimi) | `anthropic-messages` | VERIFIED, recorded live exchange, 2026-09-26 |
| generative | `kimi` | Moonshot (Kimi) | `openai-chat-completions` | VERIFIED, recorded live exchange, 2026-09-26 |
| generative | `ollama` | Local (Ollama) | `openai-chat-completions` | VERIFIED, recorded live exchange, 2026-09-28 |
| embedding | `openai` | OpenAI | OpenAI `/embeddings` | VERIFIED, recorded live exchange, 2026-09-29 |

## Built and untested routes

| Kind | Route id | Vendor | Wire | Status |
|---|---|---|---|---|
| generative | `deepseek` | DeepSeek | `openai-chat-completions` | BUILT, UNTESTED |
| generative | `kimi-code` | Moonshot (Kimi Code subscription) | `openai-chat-completions` | BUILT, UNTESTED |
| generative | `zai` | z.ai (GLM) | `openai-chat-completions` | BUILT, UNTESTED |
| generative | `qwen` | Alibaba (Qwen) | `openai-chat-completions` | BUILT, UNTESTED |
| generative | `grok` | xAI (Grok) | `openai-responses` | BUILT, UNTESTED |
| generative | `grok-chat` | xAI (Grok) | `openai-chat-completions` | BUILT, UNTESTED |
| generative | `google` | Google (Gemini, OpenAI-compatible layer) | `openai-chat-completions` | BUILT, UNTESTED |
| generative | `gemini` | Google (Gemini native) | Gemini `generateContent` | BUILT, UNTESTED |
| generative | `vertex-gemini` | Google Vertex AI (Gemini) | Vertex `generateContent` | BUILT, UNTESTED |
| generative | `vertex-anthropic` | Google Vertex AI (Anthropic) | Vertex `rawPredict` | BUILT, UNTESTED |
| generative | `bedrock` | AWS Bedrock | `bedrock-converse` | BUILT, UNTESTED |
| generative | `azure-openai` | Microsoft Azure OpenAI | Azure Chat Completions | BUILT, UNTESTED |
| generative | `azure-openai-responses` | Microsoft Azure OpenAI | Azure Responses | BUILT, UNTESTED |
| generative | `meta` | Meta (Meta Model API) | `openai-responses` | BUILT, UNTESTED |
| generative | `together` | Together (Llama hosting) | `openai-chat-completions` | BUILT, UNTESTED |
| generative | `llama-cpp` | Local (llama.cpp server) | `openai-chat-completions` | BUILT, UNTESTED |
| embedding | `google` | Google (Gemini, OpenAI-compatible layer) | OpenAI `/embeddings` | BUILT, UNTESTED |
| embedding | `ollama` | Local (Ollama) | Ollama native `/api/embed` | BUILT, UNTESTED |
| embedding | `llama-cpp` | Local (llama.cpp server) | OpenAI `/embeddings` | BUILT, UNTESTED |
| embedding | `tei` | Local (Text Embeddings Inference) | TEI native `/embed` | BUILT, UNTESTED |
| embedding | `azure-openai` | Microsoft Azure OpenAI | Azure embeddings | BUILT, UNTESTED |
| embedding | `azure-openai-responses` | Microsoft Azure OpenAI | Azure embeddings | BUILT, UNTESTED |
| rerank | `together` | Together (Llama hosting) | common rerank shape | BUILT, UNTESTED |
| rerank | `llama-cpp` | Local (llama.cpp server) | common rerank shape | BUILT, UNTESTED |
| rerank | `tei` | Local (Text Embeddings Inference) | TEI native `/rerank` | BUILT, UNTESTED |
| typed-decision | `systemone` | Local (`systemone` server) | `systemone` (`/v1/systemone`) | BUILT, UNTESTED |

## Notes on single routes

- `openai` embedding: the recorded exchange is one call with one text. Request batching, the
  vector width check and the recording of rate-limit headers are tested with recorded replies.
- `anthropic`: the recorded exchange covers a plain call, a streamed call, a tool round trip,
  prompt caching (a cache write, then a cache read), rate-limit headers, and a note added after
  tool results.
- `ollama`: recorded with `qwen2.5-coder:7b` and `qwen3.6:35b`. kGraf keeps the thinking text
  Ollama sends and records cached tokens as cache reads. See [Known limits](#known-limits).
- `kimi`: Moonshot refuses a tool whose schema has a node with no `type`. kGraf checks its own
  tools for this. A tool from an MCP (Model Context Protocol) server keeps that server's
  schema, so such a tool fails the call with a message that names the refusal.
- `systemone`: a local server that answers with a value from a declared set. With `--plan auto`, one
  short model call, the **triage** call, decides whether a request needs a full plan. The option
  `--consult triage=systemone:<model>` also asks `systemone` the same question. kGraf records its
  answer and never acts on it. That path is tested against a stand-in server only.
- Rate limits, all hosted routes: from a failed response, kGraf reads `retry-after-ms`, or
  `retry-after` in seconds (up to 24 hours; other forms are ignored), and stores it with the
  HTTP status in the ledger. This is tested against recorded headers only.

## Streamed calls

kGraf can stream the orchestrator's first planning call, so that work starts while the plan is
still arriving. It does this only on a route with a recorded live streamed exchange. On any other route the plan arrives as
one complete reply, and the run's trace (its log of events) says so.

| Route id | Streamed exchange |
|---|---|
| `anthropic` | Streamed call, recorded live exchange, 2026-09-28 |
| `ollama` | Streamed calls with `qwen3.6:35b`, recorded in `crates/kgraf-provider-openai/tests/fixtures/` |

The `ollama` record was made with Ollama itself. If `KGRAF_OLLAMA_BASE_URL` (or a local address
set in the desktop app) points the route at another server, the plan call does not stream.

## Known limits

Each limit comes from documentation or code and has no live confirmation, unless it says
otherwise.

### All routes

- **A call that is not streamed waits for the whole answer** (every generative route). kGraf
  waits at least as long as the largest allowed answer takes at 20 tokens per second. For 64,000
  tokens that is 3,200 seconds. No live call has waited that long.
- **A model name is not a verified model.** A VERIFIED row covers the models in its record.
  DeepSeek is known to replace an unsupported model name with a cheaper one and report success.
  kGraf compares the model name in the reply with the one it asked for to catch this.

### Vendors

- **Google embeddings cut off long text without an error** (`google`). Keep each text within
  the model's limit.
- **Google's OpenAI-compatible layer ignores parameters it does not support** (`google`,
  generative). Treat a feature there as not working until a live call proves it.
- **Vertex tool schemas and model names are unconfirmed** (`vertex-gemini`,
  `vertex-anthropic`). The schema conversion, the 64-character limit on function names and the
  model name check come from the documentation.
- **Bedrock does not name the model** in its reply, so kGraf cannot check it.
- **Azure supports only the `api-key` header.** Entra ID, sovereign clouds, Foundry project
  hosts, auto-updating deployments and model-router deployments do not work.
- **Cohere rerank is not supported.** It bills in search units, which the ledger cannot price.
- **Together embeddings are not offered.** The documented reply has no token count.
- **Text Embeddings Inference names no model** (`tei`), so kGraf cannot check it.

### Ollama

- **The `ollama` route is verified against Ollama 0.34.4.** A model that needs a newer server
  fails the run. An older server, or one that reports no version, gets a notice and the run
  goes on.
- **Some local models return tool calls as text.** `qwen2.5-coder:7b` writes its tool call as
  JSON inside the reply. kGraf reads that as a finished reply, so a worker on that model has
  nothing to run.
- **Ollama can drop a tool call it cannot parse and still report success** (seen with
  `qwen3.6:35b`). kGraf detects the lost output from the token count, tells the model that its
  reply did not arrive complete, and allows two such replies per attempt.
- **Reasoning tokens are not counted separately.** Reports show "not reported", never zero.

### Reasoning level by route

The `reasoning` setting (`off`, `low`, `medium`, `high`; see the [reference](REFERENCE.md#reasoning-level))
controls how much a model thinks before it answers. If you do not set it, kGraf sends nothing.

| Wire | `off` | `low`, `medium`, `high` |
|---|---|---|
| Chat Completions (`ollama`, `llama-cpp` and others) | Sent. A reply that still contains reasoning fails the call, after it is recorded in the ledger. | Sent. kGraf cannot tell from a reply whether the level worked, so see the table below. |
| Responses (`openai` and others) | Refused before sending. | Sent. |
| Gemini | Refused before sending. | Converted to a thinking budget or level by model family. |
| Anthropic, Bedrock | Refused before sending. | Refused before sending. |

| Route and model | `off` | `low`, `medium`, `high` |
|---|---|---|
| `ollama`, `qwen3.6:35b` | VERIFIED: turns reasoning off | No effect, so kGraf refuses these levels before any call |
| Every other route and model that the first table does not refuse | BUILT, UNTESTED | BUILT, UNTESTED: sent, and the run start says `UNVERIFIED` |

The `ollama` result was measured on 2026-10-08 with Ollama 0.34.4, three requests per setting.
`off` produced 4 completion tokens and no reasoning; the other levels changed nothing.

### Forced tool choice

When a worker ends its turn without calling a tool, and its task needs a file change, kGraf
asks the next reply to use a tool where the wire allows it.

- **Ollama drops this request** (read from the Ollama 0.34.4 source). kGraf does not send it
  there, and the worker gets a written notice that names the tool instead.
- Other Chat Completions routes and the Anthropic wire send it (BUILT, UNTESTED).
- Responses, Bedrock and Gemini have no such request.

### Prompt caching on a plan change

When you change a running plan, kGraf asks the model to revise it. The option
[`--cache-layout`](REFERENCE.md#prompt-cache-layout) orders that request so that the unchanged
part can be served from the vendor's prompt cache. **No route has shown a cache read from this
layout.**

- Anthropic wire (`anthropic`, `kimi-anthropic`): kGraf marks the plan block for caching. It
  leaves the mark out when the block is shorter than the model's minimum or when the previous
  request is older than the cache lifetime (5 minutes). The minimums it uses (4,096 tokens for
  `opus-4-5` and `haiku-4-5`, 2,048 for `haiku-3`, 1,024 for others) are **UNVERIFIED** against
  the vendor's current table.
- Responses wire (`openai`, `grok`, `meta`, `azure-openai-responses`): kGraf sends
  `prompt_cache_key`.
- Chat Completions wire: the key is sent only for routes listed under
  `prompt_cache_key_routes` in the project's run file, `.kgraf/run.json`. A server that does not know the field may refuse the request.
- Other routes take neither.

The run report shows the share of input read from the cache, or "not reported" where the vendor
reports no cache fields.

## For contributors

- A route becomes VERIFIED through one recorded live exchange.
  [CONTRIBUTING.md](../CONTRIBUTING.md#verifying-a-route) gives the steps.
- Tests read this page. `kgraf-fleet` checks the generative rows against the route catalog
  (`crates/kgraf-fleet/src/lib.rs`, `CATALOG` and `KIND_CLAIMS`), and `kgraf-provider` checks
  the "Streamed calls" table against `streamed_routes.rs`.
- Design reasons are in decisions [0006](decisions/0006-provider-layer-shape.md),
  [0089](decisions/0089-models-of-every-kind-are-routes.md),
  [0090](decisions/0090-google-adapters.md),
  [0091](decisions/0091-bedrock-converse-adapter.md) and
  [0092](decisions/0092-azure-openai-transport.md).
