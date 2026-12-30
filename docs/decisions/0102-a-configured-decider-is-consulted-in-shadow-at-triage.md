# Decision 0102: A small decision model can be asked for comparison, but decides nothing

**Status:** Built. The design may still change.
**Related:** [decision 0045](0045-the-local-decider-loses-to-the-frontier-and-the-seam-stays.md), [decision 0047](0047-the-local-decider-question-was-answered-and-the-seam-is-rescoped.md), [decision 0089](0089-models-of-every-kind-are-routes.md), [decision 0100](0100-the-plan-is-a-living-work-graph.md)

## In short

kGraf first sorts each request: can one agent do it, or does it need a full plan? You can ask a small **decision model** (it answers a fixed-form question with a probability) the same thing. Its answer, called a **shadow** answer, is recorded and compared with the real one. Nothing acts on it until it has been measured.

Words used on this page:

- A **route** is one way to reach a model: a vendor, a request format and an address.
- The **ledger** is kGraf's local record of every model call and its cost.
- The **trace** is the recorded log of what a run did.

## Context

You can add a decider as a model route, but no part of kGraf consulted it unless a model chose the `decide` tool. It should not be trusted on a question until measured.

## Decision

- **Opt in.** Declare the route (`--model-route typed-decision=systemone:<model>`) and add `--consult triage=systemone:<model>` (or `consult` in `run.json`). Wrong or missing routes are refused when the run is built. Without it, nothing changes.
- **One point:** triage under `--plan auto`, a yes/no-shaped question about the request and named files.
- **Shadow.** The orchestrator's triage answer always decides.
- **The question is a two-option choice** (`one worker` or `a full plan`), because the publisher reports that yes/no answers can follow the labels and not the input.
- **Bounded.** The consult runs beside the triage call with its deadline, at most 5 s, then is canceled.
- **Accounted.** It has its own ledger entry, goes through the rate limiter and counts in the run's spend. A local model shows as unpriced.
- **Failures** (unreachable, refused, out of range, too large, too late) are traced with the reason and give a notice. The run proceeds on the triage answer.
- **Recorded.** Each consult traces the choice, confidence, the triage answer, whether they agree, and a running tally per route and model for your repository.

## Why

The tally is the measurement needed before any decider is allowed to decide.

## Options rejected

- Consulting every declared decider automatically.
- Letting a confident decider replace the triage call.
- Acting only on the "full plan" answer.
- Other decision points: rules or a larger prompt already answer them.

## Consequences and limits

- One extra call per triage, at most one per run.
- The reply's model name is not compared, so a server that swaps checkpoints behind an alias is undetectable. Pin a model name to keep the tally meaningful.
- Letting it decide needs measured agreement and calibration on your data, and a check of whether cheaper triage sends more requests down the small path.
