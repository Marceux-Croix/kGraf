# Decision 0090: Three ways to reach Google's models

**Status:** Accepted
**Related:** [decision 0006](0006-provider-layer-shape.md), [decision 0041](0041-openai-compatible-is-two-protocols-and-vendors-live-in-a-catalog.md)

## In short

kGraf can reach Google's models three ways: Gemini directly with an API key, Gemini on Google Cloud's Vertex AI, and Claude on Vertex AI. None of the three has yet been run against the live service: they are built and untested ([MODEL-SUPPORT.md](../MODEL-SUPPORT.md)).

## Context

The `google` route uses Gemini's OpenAI-compatible layer, which ignores parameters it does not support. Thinking control, thought summaries and cached-token counts are not reliable there.

## Decision

### Routes

| Route | Protocol | Sign-in |
|---|---|---|
| `gemini` | `generateContent` | API key `KGRAF_GOOGLE_API_KEY` |
| `vertex-gemini` | same body, Vertex address | OAuth token |
| `vertex-anthropic` | Anthropic Messages body, Vertex address | OAuth token |

Claude on Vertex reuses the Anthropic adapter; only the address, a version field, the sign-in and the model spelling differ.

### Vertex credentials and settings

OAuth uses the `gcp_auth` crate. Only the source you name is used (kGraf does not probe the metadata server or run `gcloud` unasked). The first set variable wins.

| Setting | Variables |
|---|---|
| Credentials | `KGRAF_VERTEX_CREDENTIALS` (`adc`, `metadata`, `gcloud` or a key file), then `GOOGLE_APPLICATION_CREDENTIALS` |
| Project | `KGRAF_VERTEX_PROJECT`, `GOOGLE_CLOUD_PROJECT`, `GCLOUD_PROJECT`, then the key file |
| Region | `KGRAF_VERTEX_REGION`, `GOOGLE_CLOUD_LOCATION`, `GOOGLE_CLOUD_REGION` (no default) |

Project and region are validated before they enter a host name. A user credential's quota project is sent as `x-goog-user-project`. Secrets in the credential file are registered with the secret scrubber. A failed token request sends nothing and is not billed. `external_account` files are not supported.

### Behavior that matters

- **Model check.** The reply's model must match the requested ID (or it plus a version suffix); `-latest` aliases are refused. Anything else is refused after the call is recorded.
- **Usage.** Cached tokens are separated from input, thinking tokens are counted apart, and totals that do not add up fail the call visibly.
- **Finish reasons** are listed explicitly. Blocks, refusals and policy limits record the call and raise with the reason; unknown values raise.
- **Function calling.** Gemini takes full JSON Schema and names up to 128 characters. Vertex takes the narrower OpenAPI subset and 64 characters. A schema that cannot be expressed is refused before sending, naming the tool and node.
- **Thought signatures** are tokens Gemini needs back with tool calls. They are stored in the history, tagged with the model that made them, and sent only to that model.
- **Thinking.** An effort maps to a token budget (`gemini-2.5`: 1,024, 8,192, 24,576) or a level (`gemini-3`). Unsupported levels are refused, not substituted.

## Why

One adapter per protocol; Google's service omits zero counts, so only the prompt token count proves usage arrived.

## Options rejected

- Extending the OpenAI-compatible route: it ignores parameters.
- A separate parser for Claude on Vertex.
- `google-cloud-auth`: it pulls in a second HTTP and TLS stack.
- A default region: it would decide where your data is processed.

## Consequences and limits

`kgraf providers` marks the three as unverified, cache control is not claimed, and unpriced models show as unpriced. A wrong rule fails loudly and leaves the call unreconciled.
