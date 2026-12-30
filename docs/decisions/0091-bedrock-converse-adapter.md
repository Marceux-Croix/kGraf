# Decision 0091: AWS Bedrock is reached through the Converse operations

**Status:** Accepted
**Related:** [decision 0041](0041-openai-compatible-is-two-protocols-and-vendors-live-in-a-catalog.md), [decision 0071](0071-transcript-secret-scrubbing.md)

## In short

AWS Bedrock is Amazon's service that offers models from several vendors. kGraf uses its single shared request format, called "Converse", and signs requests the way AWS requires. This support is built but has not been run against the live service.

## Context

Each vendor's native Bedrock request differs; Converse does not. The signature and stream framing are exact, so an error fails with a 403 or a corrupt stream.

## Decision

- **One adapter** for `Converse` and `ConverseStream`, catalog route `bedrock`.
- **AWS's own crates** (`aws-sigv4`, `aws-smithy-eventstream`, both Apache-2.0) sign requests and decode streams with checksum checks.
- **No AWS credential chain.** It would reach endpoints you did not configure. Credentials, in order: a Bedrock API key in `AWS_BEARER_TOKEN_BEDROCK`; then `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and `AWS_SESSION_TOKEN`; then static keys of the `AWS_PROFILE` profile. Profiles that need a network exchange (assumed role, SSO, credential process) are refused with the command that exports temporary keys. Region comes from `AWS_REGION`, `AWS_DEFAULT_REGION` or the profile. Secrets are scrubbed from records.
- **Usage.** Converse reports input without cache reads and writes, so they are added. A non-default service tier or a longer cache lifetime, which bills differently, leaves the call shown as unpriced.
- **Stop reasons** are mapped explicitly. Guardrail blocks, content filtering and malformed output raise after the call is counted.
- **Model check.** Converse names no model in its reply, so the requested ID is checked before sending and there is nothing to compare afterward.
- **Cache points and reasoning.** Cache markers are off for this route. A reasoning effort is refused, because Converse has no model-independent field for it.
- **Failures.** A stream ending before usage stays unreconciled. Error bodies are read with a time and size limit, and redirects are not followed.

## Options rejected

The official SDK (reaches unconfigured endpoints, much larger); a hand-written signer; one adapter per vendor's native shape.

## Consequences and limits

- Tests use replies built from AWS documentation and an independent signature check. None proves the service accepts the requests.
- Private endpoints need a different base URL, which cannot be set yet.
