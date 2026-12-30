# Decision 0065: Function calls are never linked across programming languages

**Status:** Accepted
**Related:** [decision 0038](0038-call-resolution-is-proximity-scoped-and-fanout-bounded.md) (which this narrows), [decision 0049](0049-file-leases-over-serialize-and-sub-file-leases-need-stable-identity.md), [decision 0050](0050-sub-file-leases-are-keyed-on-hierarchical-node-ids.md)

## In short

kGraf draws links from a function call to the function it calls. It never links a call in one language to a same-named function in another. When kGraf's rules for reading one language change, it re-reads only that language. Extra languages are read by a simpler method, and their results are marked as such.

## Context

The indexer once recorded a Python function as the caller of a same-named Rust function. One global schema version also meant a change to one language's extraction left old rows stale.

## Decision

- **Language families:** Rust; Python; TypeScript, TSX and JavaScript; C and C++; Go; Java; Ruby; C#; PHP; Markdown. A definition in another family is never a candidate, checked before proximity scoping. A call defined only elsewhere is counted as unresolved across languages.
- **Each extractor carries a stamp** from its parsing rules, call kinds and grammar. When it changes, only that language's files are re-derived, and the tool says which.
- **A "tags" tier** indexes Go, Java, C, C++, Ruby, C# and PHP from each grammar's own tagging query. These nodes are marked, because calls are matched by name only. Some queries also miss kinds of call: a bare call in PHP, a non-member call in C#, every call in C.

## Options rejected

- **Cross-language edges with lower weight:** an edge by name alone is wrong, not weak.
- **One schema version:** rebuilds everything and depends on someone remembering.
- **A hand-written table per added language:** the grammars' queries already cover it.

## Consequences and limits

- Real cross-language calls (a script calling into a native extension) are not linked.
- The grammar tables make the binaries about a third larger.
