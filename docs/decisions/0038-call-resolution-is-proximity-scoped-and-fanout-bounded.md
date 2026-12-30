# Decision 0038: Calls in the code graph are matched by name, by closeness, with a limit of 8

**Status:** Accepted. Since [0065](0065-calls-stay-in-their-language-extractors-are-stamped-a-tags-tier.md)
a call resolves only within its language family.
**Related:** [0007](0007-persistence-and-event-spine.md),
[0020](0020-cochange-is-the-collision-relation.md)

## In short

kGraf's code map links each function call to the function it calls by name, without looking at types. A definition in the same file wins, then the same folder, then the whole project. A name that still matches more than eight definitions gets no link, since it would say nothing useful.

## Context

Linking every same-named definition was measured on a 6,589-file, 1.39-million-line codebase:

| | edges | time |
| --- | --- | --- |
| One link per candidate | 6,847,862 | 124s |
| Scoped by closeness, at most 8 | 312,252 | 21.3s |

Names such as `new`, `len` and `get` have thousands of definitions. A link to any of three thousand
places says nothing the name did not. On the same codebase, 28,998 call sites exceeded the limit and
24,480 matched nothing indexed, mostly library calls.

## Decision

- Resolve by closeness: caller's file, then directory, then whole index.
- Above 8 candidates, record the call as unresolved and report the count each time the code is indexed.
- A surviving ambiguity is kept as weight: one match weighs 100, n matches weigh 100/n.

## Why

Scoping is cheap and usually right. The graph is used to move around code and to build the text a **worker** (model agent) reads. There, a missing link means less code is included, not a wrong answer. Keeping every candidate
elsewhere is a general rule ([0020](0020-cochange-is-the-collision-relation.md)); this is the one
exception, because a fully ambiguous call link carries no information.

## Options rejected

- **Every candidate.** 100 times the links, 5.8 times slower, no information.
- **Resolve with types.** That needs a language server (a full type-aware code analyzer), months of work per language.
- **No limit after scoping.** Common names still explode.
- **Drop all ambiguity.** Loses the useful 2-way and 3-way cases.

## Consequences and limits

- Calls above the limit cannot be recovered from the graph. Call sites are stored, so they can be
  matched again under another rule without reparsing.
- The number 8 is a starting point, not a researched value.
