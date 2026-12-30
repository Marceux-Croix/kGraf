# Decision 0069: Local-only diagnostics, and what "no telemetry" means

**Status:** Accepted
**Related:** [decision 0071](0071-transcript-secret-scrubbing.md)

## In short

kGraf sends no usage data or crash reports anywhere. It does keep a small local file of usage counts and errors. If you want help, you can export that file and share it yourself.

## Context

"No telemetry" was meant to forbid hosted analytics and automatic crash reports. Read loosely, it could also block a useful local file, or be stretched to permit something that sends data out.

## Decision

- kGraf keeps one capped local file of basic usage counts and errors, each error with a stable glossary code.
- It is never transmitted. The code that writes it has no networking code, not even an opt-in upload. You run a command to export it and share it however you like.
- The rule is: no telemetry leaves the machine; a local, user-exported diagnostics file is permitted.
- **One code per error variant**, enforced by the compiler for the main error types: a new variant without a code does not build. Internal error types surface through one of those variants, which carries the code. The glossary is generated from the code that defines it.
- **Errors shown in the app are recorded.** kGraf compares what the window shows with what was already recorded, so a new error message cannot be forgotten. Every record is scrubbed of secrets.

## Options rejected

- **Ordinary logs only:** uncapped, no shared error codes, and you must reproduce a problem with logging turned up.
- **A hosted crash reporter:** a service kGraf operates, which the rule forbids.

## Consequences and limits

Sending anything from this file anywhere would need a new decision.
