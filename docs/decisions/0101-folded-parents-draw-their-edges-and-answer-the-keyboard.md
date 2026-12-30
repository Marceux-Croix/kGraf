# Decision 0101: Folded items on the graph keep their links and stay folded

**Status:** Accepted
**Related:** [decision 0068](0068-large-graphs-fold-children-into-parents.md)

## In short

The graph folds small items into the larger item that holds them. Lines that led to a hidden item then lead to the item holding it. Your folding choices are saved, and the `f` key folds and unfolds. Clicking a count badge (the number on a folded item) flashes the cards it stands for.

## Context

A folded file looked disconnected from the files that call it.

## Decision

- **Rerouted edges.** An edge (line) with a hidden end is drawn between the visible nodes that hold each end. There is one line per pair, with a count when several edges share it. Edges inside one node are not drawn. Only code-to-code edges are rerouted. At most 3,000 pairs are painted, largest first. The CPU rendering mode draws edges only for a selection.
- **Keyboard.** `f` folds the selected node, or unfolds it, like a second click. It does nothing while typing or with a modifier held.
- **Saved folds.** Your choices are saved per project in `view-state.json` in the project state folder (at most 20,000). It is view state only; deleting it returns to the automatic layout. An unreadable file is reported and ignored.
- **Count badges.** Clicking one selects its node and flashes every card it stands for, failures before approvals, scrolling to the first.

## Options rejected

- Writing the lines into the drawing code's edge buffer, or as fake edges: it would distort node sizes.
- Arrow keys for folding: they pan the view.
- Saving folds in the graph database: that belongs to the indexer (the part that reads your code).

## Consequences and limits

The overlay lines cost a draw call each per frame, bounded by the cap.
