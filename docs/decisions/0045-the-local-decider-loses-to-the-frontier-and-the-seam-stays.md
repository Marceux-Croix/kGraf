# Decision 0045: kGraf ships no small local model for predicting which changes interfere

**Status:** Accepted. Its diagnosis is revised by
[0046](0046-the-local-decider-negative-is-a-category-error.md) and
[0047](0047-the-local-decider-question-was-answered-and-the-seam-is-rescoped.md).
**Related:** [0042](0042-a-decider-seam-cpu-first-wire-format-targeted-calibration-gated.md),
[0044](0044-an-adapter-is-verified-against-a-running-speaker.md)

## In short

Small local models were asked whether two changes would touch the same part of a file. They did no better than guessing. kGraf keeps the interface for plugging in such **decider** models (models that answer yes or no, pick one, or score), but ships none, and none answers this question.

## Context

Three versions of models from two families were run on 150 balanced cases.

| Setup | Accuracy |
| --- | --- |
| Best local model setup | 0.500 |
| Other local setups | 0.480 to 0.500 |
| Random control | 0.480 |
| Large frontier model, same inputs | 0.613 |

No setup gave a confident answer worth acting on. One family answered "conflict" for 144 of 150 cases.

## Decision

- Keep the decider interface, its accounting, its answer checks and its scoring of whether confidence matches accuracy.
- Ship no model files (weights) and no default list of models to install.
- No decider supplies this decision, not even as a hint: a confidently wrong hint is worse than none.
- Exact file **leases** (exclusive rights to write), not prediction, prevent write collisions.

## Why

Collision prediction has failed or barely worked every time kGraf has measured it.

## Options rejected

- **Delete the interface.** Other decisions may still need it.
- **Tune server settings until something passes.** That measures the tuning.

## Consequences and limits

Other typed decisions were not measured. The frontier model's 0.613 bounds what any model could do on
this input.
