# Decision 0006: Hand-written provider clients, a small core interface with optional capabilities, and accounting per protocol

**Status:** Accepted

**Related:** [0001](0001-native-agent-loop.md), [0005](0005-internal-envelope-and-protocols.md), [0041](0041-openai-compatible-is-two-protocols-and-vendors-live-in-a-catalog.md)

## In short

kGraf writes its own code to call each provider (a company or local server that runs models). It does not use a library that covers them all, because such libraries were found to lose cost data without any error. All providers share a small common interface, and extra features are opt-in. Token counts are read according to the request format used, not the company name.

## Context

**Libraries lose data without an error.** There is no official Anthropic Rust SDK. The cross-provider crates surveyed each corrupt data that cost tracking depends on. One drops the split between cache lifetimes, One joins text blocks and destroys the markers that tell a provider what to cache. One adds cache writes and reads together. A stale library does not fail. It returns a plausible wrong number, which is worse than a compile error.

**Providers count tokens two ways.** **Additive** (Anthropic, Kimi's Anthropic endpoint): input excludes cached tokens, so the total is the sum of three fields. **Inclusive** (most others): cached tokens are part of the input total. Mixing them up double counts or undercounts. Kimi offers both behind one key, so the rule must follow the protocol.

**Providers sometimes answer with something else.** DeepSeek maps an unknown model name to its cheap model with a success status. Google's OpenAI-compatible layer ignores unsupported parameters. xAI has no cache-control field, so cache markers are dropped.

## Decision

- Clients use `reqwest` and `serde`. No unified library is used for Anthropic or Kimi.
- A small required interface plus separate optional capability interfaces. Provider types never leave the adapter crate (the code for one request format). Capability flags default to off, so cache markers are never sent where they are dropped.
- Usage travels in the normal event stream.
- Token counts are converted to one shape **per protocol** (request format). The stored form is six fields: uncached input, cache read, cache write, text output, reasoning output, and the raw usage object, kept verbatim so cost can be recomputed later.
- Every adapter checks that the response names the model it asked for.
- A stream that drops before its usage report is surfaced, not discarded. If a usage object contradicts itself, the answer is kept. The call is left marked **unreconciled** (its cost is not yet settled), with a lower bound and a note. `kgraf unreconciled resolve` prices it.
- Cache control is part of the interface, with writes and reads counted separately.
- Once a run switches to a fallback model, it stays on it, including in runs started from that run.

Which vendor speaks which protocol is in [0041](0041-openai-compatible-is-two-protocols-and-vendors-live-in-a-catalog.md). Further adapters: [0090](0090-google-adapters.md), [0091](0091-bedrock-converse-adapter.md), [0092](0092-azure-openai-transport.md).

## Why

The same job done by hand took about 90 lines of serialization code, reproduced the data byte for byte after reading and writing it, and kept signatures.

## Options rejected

- **LiteLLM.** Needs Python inside a Rust app, and was shown to delete cache control silently for models outside its list.
- **A cross-provider Rust crate.** Data loss, frequent breaking releases, and audit findings.
- **OpenRouter as the only route.** Adds a fee and its own routing behavior. Kept as one option.

## Consequences and limits

- kGraf maintains HTTP, retries, streaming and rate limits for every provider.
- DeepSeek ignores the tool-error flag, so failures are also written in the tool result's text.
- Anthropic streaming usage arrives in two events and is cumulative: take the last, never add them.
