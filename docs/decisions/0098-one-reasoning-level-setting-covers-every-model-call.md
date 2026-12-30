# Decision 0098: One reasoning-level setting covers every model call

**Status:** Accepted
**Related:** [decision 0006](0006-provider-layer-shape.md), [decision 0079](0079-a-cross-vendor-review-at-the-interface.md), [decision 0089](0089-models-of-every-kind-are-routes.md), [decision 0095](0095-a-worker-that-cannot-hand-back-is-compacted-once-by-the-runtime.md), [decision 0096](0096-the-round-budget-is-a-progress-checkpoint.md)

## In short

Some models can "reason" (think before they answer), and you can ask for more or less of it. One setting, `reasoning`, controls this for every model call in a run, with finer overrides. If a level was measured to have no effect with your model, kGraf refuses it instead of silently sending it.

Words used on this page:

- A **worker** is an agent that carries out one task.
- A **route** is one way to reach a model: a vendor, a request format and an address.
- An **attempt** is one try at a task.
- An **adapter** is the code that speaks one provider's request format.

## Context

A server that ignores a level answers normally, with its default amount of reasoning. Nothing in the answer says so.

## Decision

### The setting

- Levels: `unset`, `off`, `low`, `medium`, `high`. `unset` (the default) sends nothing, so the model's own default applies.
- Scopes, most specific wins: a call kind, then its group (`planner`, `checks`, `worker`), then `all`.
- Where to set it, highest first: a flag, `.kgraf/run.json`, `[reasoning]` in your `settings.toml`. Flags are `--reasoning LEVEL` and `--reasoning SCOPE=LEVEL` on `kgraf orchestrate` and `kgraf worker`. `--planner-reasoning` is the `planner` override; giving both is refused.

In the table, `planner` covers the orchestrator's calls.

| Group | Call kinds |
|---|---|
| `planner` | `decompose`, `interfaces`, `reground`, `answer_question`, `judge_connections`, `interpret`, `question_route`, `question_answer`, `challenge_review` |
| `checks` | `handshake`, `consumer_test`, `interface_review` |
| `worker` | `worker_round`, `worker_compaction` |

Embedding, rerank and decision calls have no reasoning control. `kgraf call` sends exactly what you type.

### What happens to a level

- `off` means no reasoning, never a lower level. It is sent only by adapters with a verified way (Chat Completions, `reasoning_effort: "none"`), every answer is checked, and other adapters refuse before sending.
- A graded level measured as **not honored** on that route and model is refused before any call, naming the fix.
- A level with **no measurement** is sent with a notice marked `UNVERIFIED`.
- kGraf never replaces your level with another. The effective setting and its source are printed at run start.
- Measurements live in one table. Today it holds one server and model: Ollama 0.34.4 with `qwen3.6:35b`, where `off` works and `low`, `medium` and `high` do not (no-reasoning calls cut completion tokens 78% on matched requests).

### Automatic fallbacks

- A turn may end with reasoning and nothing else. If the route can turn reasoning off, the rest of that attempt runs without it, with a notice. If the server ignores that, the attempt fails as an empty turn. The route is not tried that way again in the run. A level you configured as `off` that is ignored still fails.
- After a turn that only announced an action, kGraf may force a tool call. The same rule applies. It is not sent where measured as ignored (Ollama), and is sent as `UNVERIFIED` where unknown.

## Why

A per-protocol declaration cannot know whether a given server and model honor a field, so measured data keyed by route and model decides.

## Options rejected

- Refusing every unverified level: no graded level is verified anywhere, so none would be usable.
- Falling back to a lower level: a silent substitution.
- A level per route: a route is already chosen per process.
- Only one setting per call kind.

## Consequences and limits

- Measurements cover very little. A probe command to fill the table is not built.
- The desktop app keeps the `[reasoning]` table on save but has no control for it.
