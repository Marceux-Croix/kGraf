# Decision 0071: Secrets are removed from records before they are saved or shown

**Status:** Accepted
**Related:** [decision 0051](0051-single-user-and-hosted-mcp-servers-are-allowed.md), [decision 0056](0056-long-running-tasks-resume-from-a-run-state-record.md), [decision 0059](0059-the-ledger-is-an-event-sourced-hash-chain-with-an-external-tip.md), [decision 0084](0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md)

## In short

kGraf saves what each agent read and said (its transcript). Before anything is saved or shown, it replaces secrets such as API keys with a marker like `[redacted:<kind>]`. A worker that reads a `.env` file does not leave its values in kGraf's records. A secret that is split or encoded can still slip through.

Words used on this page:

- A **contract** is one task of the plan, with the files it may write and its check.
- The **ledger** is kGraf's local record of every model call and its cost.
- A **held** task is paused until you act.
- The **trace** is the recorded log of what a run did.

## Context

A tool can print a credential, and a model can repeat one. Without scrubbing it would sit on disk in clear text and appear on screen.

## Decision

### What counts as a secret

- **Pattern rules:** 43 rules ported from [gitleaks](https://github.com/gitleaks/gitleaks) (MIT) and two of kGraf's own, for credentials in URLs.
- **A registry of credentials kGraf holds:** provider keys and MCP header and environment values, matched exactly. Some values are not registered: ones that are very short or uniform, placeholders, ordinary words, dates, short numbers, paths, plain URLs and cloud regions. A notice names the kind, never the value. A real key that looks like these is not scrubbed by value.
- **Secrets files a worker reads:** `.env` and its variants, `.envrc`, `.secrets`, `.dev.vars`, `secrets.json/.yaml/.yml/.toml` and `credentials.json`, at any depth. Their credential-like values are scrubbed from records when the worker reads or names them.

### Two paths

- **What a model is sent** uses only the registry. Pattern rules once matched ordinary source code, and a patch built from scrubbed text would have written the marker into a file.
- **What is stored or shown** (transcripts, traces, approvals, agent messages, answers, held reasons) uses the registry and the pattern rules. The marker says to re-read the source for the exact text. A redaction is recorded as an event with counts and kinds.
- Text that is both model input and stored (your instruction, task text, notes, messages) is stored scrubbed. The original is held in memory only for the model, so after a restart the model sees markers.
- A settled round is written to the transcript as one whole text, so a secret split across streamed pieces is caught.
- A new event kind does not compile until the code says how each path treats it.

The ledger needs no scrubbing: it holds only token counts and call metadata. A value cleared from a stored record is also flushed out of the database log, retrying if a reader holds it.

## Why

One 1 MB tool output scanned in 1.5 ms with nothing to redact and 4.1 ms with one match, on one development machine. Each rule is tested with a true positive and a near miss.

## Options rejected

- **Scrub only what is written, show the model everything:** a secret could return later through another event.
- **The full gitleaks set (about 222 rules):** each needs tests; most are vendor tokens kGraf does not meet.
- **The `secretscan` crate:** command-line only, no library.

## Consequences and limits

- A secret is found only if it appears whole and unencoded in one string.
- The live printed stream (`kgraf worker`) can show a secret split across pieces.
- A model still reads a secret in a file it is asked to read. That is inherent in file access.
- A command that reads a secrets file without naming it (a recursive search, a script) is not seen.
- A schedule's instruction is stored as you wrote it, because a restarted run needs the real text. Interface contract code and some error reasons kGraf writes are not scrubbed.
- Records written before scrubbing are not rewritten.
