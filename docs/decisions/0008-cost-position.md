# Decision 0008: kGraf makes no token-savings claim

**Status:** Accepted

**Related:** [0009](0009-disjoint-state-write-discipline.md), [0080](0080-kgraf-does-not-limit-spend.md)

## In short

kGraf does not claim to save tokens or money. Expect it to use roughly 2.5 to 3 times the tokens, and cost 3 to 7 times the dollars, of one good single coding agent. These are estimates, not measurements. What you get for the price is control, visibility and a choice of providers (the companies that run the models).

## Context

- Anthropic reports multi-agent research work at about 15 times the tokens of one chat turn, and one agent at about 4 times. So multi-agent is about 3.75 times one agent (range 2.9 to 4.9). Anthropic names coding as a poor fit, because fewer coding subtasks can run in parallel.
- The closest matched comparison favors the simpler system: a non-agent pipeline solved more issues at about a third of the cost.
- No published study gives both designs the same token budget on a repository-level coding benchmark.
- Sending each agent less text, such as selected pieces (slices) of the code graph, reduces tokens. Cheaper models reduce price only. Caching favors a single long-lived agent: a short-lived worker pays about 3.3 times more per turn for the same opening text of its requests.
- Duplicated work is about 13 percent of multi-agent failures and no technique removes it.

Modeled estimates, not measurements: about 2.58 times the tokens of one agent. About 3.3 times the dollars of a single top-tier agent. About 5.1 times the dollars of a single mid-tier agent (6.7 times when the orchestrator (the planning agent) is a top-tier model). The baseline changes the answer by about a factor of two.

## Decision

- kGraf does not promise to reduce token use, in its documents or on its screens.
- A stated cost multiple names the model it is compared with.
- A benchmark of the multiple is published even when the result is bad.
- A feature is said to save something only when the saving itself was measured.

Token-saving work still happens. In order of measured effect: load tool definitions only when needed, edit old context, use graph slices, return structured results and keep the start of each request unchanged so the provider can cache it. Not used: compressing prompts inside a cached loop (measured worse), batch APIs inside an agent loop, and compaction (shortening the conversation history) on a timer.

## Why

A conditional savings claim gets quoted without its conditions, and the evidence does not support even that. Staying silent would leave you to guess, since a run reports what it used.

## Options rejected

- Claiming savings, with or without caveats.
- Saying nothing about cost.

## Consequences and limits

- The measure is cost per successful task, not per token.
- kGraf sets no spending limit ([0080](0080-kgraf-does-not-limit-spend.md)).
- **Revisit if** a matched-budget benchmark of single and multiple agents on real repositories exists, or kGraf runs one.
