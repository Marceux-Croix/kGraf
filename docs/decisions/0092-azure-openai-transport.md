# Decision 0092: Azure OpenAI works through kGraf's existing OpenAI support

**Status:** Accepted
**Related:** [decision 0041](0041-openai-compatible-is-two-protocols-and-vendors-live-in-a-catalog.md), [decision 0071](0071-transcript-secret-scrubbing.md), [decision 0089](0089-models-of-every-kind-are-routes.md), [decision 0090](0090-google-adapters.md)

## In short

Microsoft Azure hosts OpenAI models. In Azure you create a "deployment" (your own named copy of a model) and call it by that name. kGraf reuses its OpenAI code and changes only the address, the sign-in, the model check and the handling of Azure's content filter. It is built but has not been run against the live service.

## Context

The request and reply bodies are OpenAI's. Only the edges differ. These are where the request goes, how it signs in, what "model" means, and a content filter that can cut or block.

## Decision

### Routes and settings

Routes: `azure-openai` (Chat Completions) and `azure-openai-responses` (Responses); both also serve embeddings. All four variables are required: `KGRAF_AZURE_OPENAI_API_KEY`, `_RESOURCE`, `_API_VERSION` and `_DEPLOYMENTS`.

- The API version is `v1` or a dated one. Chat accepts dated versions from `2024-09-01-preview` (needed for stream usage); Responses accepts `v1` only; embeddings accept any dated version.
- Sign-in is the `api-key` header. Microsoft Entra ID tokens are not supported.
- The resource must be a plain DNS label; the host is always `openai.azure.com`. Sovereign clouds and Foundry hosts are not supported. Deployment names are restricted characters.

### The model check

`_DEPLOYMENTS` maps each deployment to the model name the service returns (`deployment=model,...`). Replies naming anything else raise, with the spend recorded. A deployment without a mapping fails at setup. Deployments that auto-update or route between models cannot be mapped and cannot be used.

### Behavior

- **Content filter.** A filtered prompt or answer, or a filter that failed to run, records the call and raises with the reason. A prompt blocked outright is an ordinary HTTP error and bills nothing.
- **Stream openings** may have an empty model name; a later chunk must name the mapped model.
- **Output limit** is sent as `max_completion_tokens`.
- **Prices** are looked up only under `<deployment>@<route>`, because a deployment name can be anything. Otherwise the cost shows as unpriced. The benchmark harness derives a price from the mapped model at the standard rate only.
- **Rate limits** are kept per deployment, and a route takes the tightest.
- **Embeddings** are split into requests within 2,048 inputs and 300,000 tokens. No rerank endpoint exists on Azure.

## Options rejected

- A separate crate: a second copy of the parser.
- The Azure SDK: large, for the sake of one header.
- Trusting the reply's model name without a mapping.
- Accepting any model that starts with the mapped name: it would accept a substitute.
- Guessing the mapping from deployment names.

## Consequences and limits

- Tests use bodies built from Microsoft's documentation. Whether the Responses API returns the model name or the deployment name is unsettled; the strict check will show both if it differs.
- Entra ID, sovereign clouds and private endpoints need a later decision.
