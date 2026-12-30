# Decision 0041: "OpenAI-compatible" is two request formats, and a table records which vendor uses which

**Status:** Accepted
**Related:** [0006](0006-provider-layer-shape.md),
[0012](0012-heterogeneous-specialization-primary.md)

## In short

kGraf can reach a model at many vendors. OpenAI offers two request formats, and most other vendors offer only the older one. kGraf speaks both and keeps a table of which vendor uses which. So many vendors work, and cached input is priced correctly.

## Context

OpenAI's own models work best on its **Responses** API (Chat Completions can require turning
reasoning off to use tools). Almost no other OpenAI-compatible provider serves Responses; they serve
**Chat Completions**. Vendors also report cached tokens in two different shapes, and reading one with
the other's shape silently overstates input cost by up to roughly ten times.

## Decision

- Both protocols are implemented: **Responses** (`POST /responses`) and **Chat Completions**
  (`POST /chat/completions`).
- Chat Completions has two usage formats (a nested `cached_tokens` object, or a
  `prompt_cache_hit_tokens` and `prompt_cache_miss_tokens` pair). The format is configured, not
  guessed. The pair format is checked against the prompt total and raises on a mismatch.
- A single table holds vendor, base URL, protocol, capability flags, confidence and a note. It lists
  no model names; you name the models. The code for each format (the **adapter** crates) knows no vendor names.
- A local endpoint takes no credential. This is declared, so a forgotten key on a remote one still
  fails.
- A **route** is a model reached through a vendor's endpoint. At run start every local route must accept a connection, or the run fails with a message
  (KG-0501). For `ollama`, the server version and each model's required version are checked. Too old
  a server for a model fails the run, and one older than 0.34.4 gets a notice.

kGraf also has adapters for other protocols: see [0090](0090-google-adapters.md),
[0091](0091-bedrock-converse-adapter.md) and [0092](0092-azure-openai-transport.md). What has been
run against a live vendor is listed in `docs/MODEL-SUPPORT.md`.

## Why

Confidence labels stop unverified claims from looking like facts: some providers (vendors) accept a field,
ignore it and still report success. Model lists go stale, and one vendor silently maps unknown names
to a cheap tier.

## Options rejected

- **Responses only.** Leaves all but one vendor unreachable.
- **Chat Completions only.** OpenAI workers would get tools or reasoning, not both.
- **One adapter with a flag.** A wrong flag gives a believable wrong number.
- **Probing to detect formats.** Costs a call and can change.

## Consequences and limits

- Adding a Chat Completions host is a table row.
- Local models are priced from the price table like others. An unpriced model is reported as
  unpriced, never as free.
