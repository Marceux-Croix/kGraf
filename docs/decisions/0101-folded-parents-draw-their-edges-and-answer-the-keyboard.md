# Decision 0101: Folded parents draw their children's edges, keep their fold across restarts, answer a key and open cards from a pill

**Status:** Accepted (2026-11-27)
**Deciders:** Engineering
**Related:** 0068 (large graphs fold children into parents; this record finishes four items its Consequences listed as not built, and replaces its "no keyboard shortcut" rule); `docs/STYLE_GUIDE.md` INT-4, INT-5, STG-DRAW-3, STG-DRAW-4, STG-DRAW-8, CMP-CARD-5

This record exists so the four rules below are not re-argued.

---

## Decision

**Edges between folded parents.** An edge between two code nodes with an end the fold
hides is drawn between the drawn node that carries each end (the node itself when
drawn, else its drawn ancestor). One line per pair of carriers, with the number of
edges as a count at its middle when more than one share the pair. An edge inside one
carrier is not drawn. Unfolding recomputes the carriers, so the edges return to their own
ends. The lines are an overlay painted with egui (`reroute.rs`), as the pills are: the
renderer's edge buffer is indexed by scene edge, and a line that stands for many edges has
no slot there. Lines are faint and neutral (STG-DRAW-4), cyan at 55% when one end is the
selected node, and 15% of that outside an active highlight (STG-DRAW-3). Width grows with
the count, up to 3 points. At most 3,000 pairs are painted, the largest counts first. The
set is rebuilt only when the graph, the fold or the selection changes (O(edges)). The CPU
budget draws edges for a selection only, so it draws no rerouted lines either. Only
code-to-code edges are rerouted; waits-on arrows between work nodes have their own marks.

**Keyboard fold.** `f` folds the selected node when it is expanded and expands it when it is
folded: the rule of a second click. The selected node is the focused one. It does not fire
while a text field holds the keyboard, or with any modifier held (INT-4). INT-5 lists it.
0068's "no keyboard shortcut is added" is replaced by this.

**Fold state across restarts.** The user's expand and fold choices are saved per project in
`view-state.json` in the project's state folder, by fold key, written atomically after each
choice. It is view state: nothing reads it to decide work, and deleting it returns the view
to the automatic cut. An unreadable or unknown-version file is said on the view and ignored,
and the next choice replaces it. It keeps at most 20,000 choices. Choices for nodes that no
longer exist stay until the cap, because a node may return (a branch switch). The last
automatic cut is not saved: it is recomputed from the graph.

**Pill click.** A click on a count pill (or on a failed item's small pill) selects its carrier,
as before, and the view hands the shell a request naming the plan keys of the items the pill
stands for (`ProjectView::take_card_request`). The shell maps them to the pinned cards: a failed
gate to its failure card, a contract with a waiting question to its approval card. It opens
the first one through the card flash (CMP-CARD-5). The layout can flash one card at a time, so a
pill that stands for several opens the first, failures before approvals; the others stay pinned
beside it.

## Context

0068 listed these four as not built. The overlay lines were the least visible gap: a folded
file looked disconnected from the files that call it.

## Options considered

- **Write rerouted lines into the renderer's edge buffer.** Rejected: slots are per scene
  edge, and a count line would need a second edge population in the shader path, the
  upload paths and the selection lists.
- **Insert synthetic edges into the scene.** Rejected: they would count in degree, which
  sizes the code dots (STG-DRAW-2), and in the selection's neighbors.
- **Arrow keys for fold.** Rejected: they pan and move the focus of controls; one letter key
  follows INT-5's existing list.
- **Save the fold in the graph database.** Rejected: the database is the indexer's and the
  change log's; view choices there would be read as graph facts.

## Consequences

- A project's state folder now holds `view-state.json`.
- A pill that stands for several cards opens one until the card layout can focus a set.
- Rerouted lines cost a painter shape each per frame; the cap bounds it.

## Amendment (2026-11-27): a pill flashes every card it stands for

The card layout now flashes a set of cards. A pill that stands for several cards flashes
all of them, failure cards first and then approval cards, each in the order of the pill's
plan keys. The view scrolls to the first card in that order. A pill with one card
behaves as before. The "opens one until the card layout can focus a set" consequence above
no longer holds.
