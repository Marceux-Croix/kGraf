# Decision 0078: How kGraf compares what two agents expect of shared code

**Status:** Accepted
**Related:** [decision 0026](0026-agent-communication-is-durable-prose.md), [decision 0030](0030-mechanical-classification-and-early-detection.md), [decision 0031](0031-closing-the-vacuity-and-handshake-holes.md), [decision 0033](0033-dependency-is-observed-not-predicted.md)

## In short

This applies to the optional interface checks, which are off unless you pass `--contract-checks`. An **interface** is the agreement on code that one task builds and another uses. Before building, each agent writes in plain text what it will provide or expects. kGraf compares the two by fixed rules, with no model. This comparison is called the **handshake**, and it must cope with how different models write.

Words used on this page:

- A **held** task is paused until you act.
- A **stub** is placeholder code that declares a function without implementing it.
- To **dispatch** a task is to start a worker on it.

## Context

In its first live test, the comparator flagged seven mismatches and six were noise. Models write fully qualified names, restate type signatures differently and describe their own parts at length.

## Decision

### Reading names and statements

- A symbol is recognized by bare name, qualified name or full signature. Signatures in Rust, Python, TypeScript, Go and C-family forms are compared by types, so parameter names do not matter. Import lines name their symbols. A method call or untyped definition names the symbol without saying how many parameters it takes.
- A name written in backticks is an **anchor** (CommonMark rules decide what counts). Claims are the anchors on either side of a symbol, except those before it in an earlier clause. The **surface** is the set of names the interface declares, and a **party** is each agent that shares it.
- A file path is set aside, unless it is itself a surface symbol (an interface made of files). Any known source or build file name counts as a path.
- The interface's own label and party IDs are not claims.
- A provider may list several symbols in one sentence; each counts.
- A sentence that only mentions a test or use of a symbol does not provide it. A provision counts only from a party that writes the symbol's stub (placeholder) file.
- Words like `callable_symbol` or `type_symbol` are kind labels, not claims, when the provider states that kind.

### What counts as disagreement

- A one-word claim in the provider's prose matches unless it is a type; types must be among the provider's anchors.
- A silent provider does not disagree with a claim the interface files themselves state.
- A negation contradicts only when it concerns the provider and the same anchors.
- Stating that you provide no symbols is not a finding.
- Two writers of one file overlap only if no dependency orders them.
- Unanchored and outside-surface sentences are warnings. Every other finding holds the run.

### Records

Each handshake statement and check event names the party's route and model, set by kGraf, never read from the model's text. Holds are kept in the run record with the stage that failed.

## Why

A comparator that understands only one writing style fails on the next provider.

## Options rejected

- A fuzzy similarity score: no clean line separates rewording from real change.
- Asking models to use bare names: the point is what they say unprompted.
- Turning checks on by default now.

## Consequences and limits

- Checks stay off: a live run with them on has not yet reached dispatch with a passing handshake, and their cost is not measured.
- Some wording is not read correctly:
  - A symbol named only as part of another is missed.
  - Some signature shapes are missed, such as a C++ return type with spaces in template arguments.
  - A type outside the interface, written before the symbol in an earlier clause, is missed.
  - "A wrapper that calls `x`" counts as not providing `x`.
- A claim the interface files state anywhere backs a silent provider.
