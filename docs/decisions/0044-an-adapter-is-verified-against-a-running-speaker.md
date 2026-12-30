# Decision 0044: An adapter is checked against a real server, not its own mock

**Status:** Accepted
**Related:** [0041](0041-openai-compatible-is-two-protocols-and-vendors-live-in-a-catalog.md),
[0042](0042-a-decider-seam-cpu-first-wire-format-targeted-calibration-gated.md)

## In short

An **adapter** is the code that talks one provider's request format. kGraf does not accept one until it has sent a request to a real server and got a reply. A mock (a fake server written for tests) only repeats what its author assumed.

## Context

An early adapter for small decision models (deciders) passed nine tests and was wrong in five ways. One was a missing required field, so no request it built would have worked. Every test faked the shape the code already
believed. A real server rejected it within minutes.

## Decision

Each adapter has:

1. a test that checks the request document field by field against the published schema;
2. a recorded exchange with a running implementation, naming it and its version;
3. the published field names.

Mocks stay for errors, accounting and refusals. The live exchange is recorded once, so the automated
tests stay offline. `docs/MODEL-SUPPORT.md` marks a route verified only with a recorded live exchange.

## Why

Verification must come from something the adapter's author did not write.

## Options rejected

- **Keep mock-only tests.**
- **Require live calls in the test gate.** Needs network and large models.

## Consequences and limits

A bearer key is sent when configured. No confidence is invented for a protocol that reports only a
probability. Duplicate question ids are refused before sending.
