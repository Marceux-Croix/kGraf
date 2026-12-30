# Decision 0042: A separate interface for small yes-or-no, choice and score decisions

**Status:** Accepted. Its premise that a calibrated local model would be useful is superseded by
[0047](0047-the-local-decider-question-was-answered-and-the-seam-is-rescoped.md).
**Related:** [0006](0006-provider-layer-shape.md), [0039](0039-accounting-is-enforced-by-an-unforgeable-call-token.md),
[0044](0044-an-adapter-is-verified-against-a-running-speaker.md),
[0089](0089-models-of-every-kind-are-routes.md),
[0102](0102-a-configured-decider-is-consulted-in-shadow-at-triage.md)

## In short

A **decider** is a model that answers a narrow question (yes or no, pick one, or a score) with a confidence, instead of writing text. kGraf has a separate interface for connecting one. No decider model is shipped, and by default none is used.

## Context

Many choices made while directing agents are small decisions with a fixed set of answers. Sending each to a large model costs money and a
network round trip, and returns prose.

## Decision

- The decider interface is separate from the provider interface (the one for large models). It takes three kinds of question, each with a fixed set of answers:
  yes or no, pick one from a bounded list, a score on a scale. Answers outside the declared space are
  rejected.
- It must work on CPU alone on macOS, Windows and Linux. A GPU is an optional speedup, and kGraf
  reports which is in use.
- kGraf targets a wire format, not one project's library, so you can point it at any server that
  speaks it.
- Its calls are recorded in the ledger (kGraf's record of model calls) like any other.
- A decider is judged by **calibration** (is its confidence right) and the accuracy of its confident
  answers, not by average accuracy. An answer is never treated as verified, and no decider is
  a safety gate.

## Why

A bare label that is right 61 percent of the time cannot be used differently case by case. If the
same model were right nineteen times in twenty on the answers it rated 0.95, it could be.

## Options rejected

- **Use a large model for every such decision.** Priced out and slow.
- **Bundle the most accurate open model.** Needs an NVIDIA GPU and a container runtime.
- **Bundle a small model now.** The interface is cheap and easy to remove; a model is a commitment.

## Consequences and limits

- Small models of this kind have about 8,000 tokens of context. Oversized input raises an error rather
  than being cut.
- It is not claimed to save tokens: cheaper decisions may be made more often.
