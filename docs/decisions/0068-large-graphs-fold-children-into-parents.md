# Decision 0068: Large graphs fold detail into parent items to stay readable

**Status:** Accepted
**Related:** [decision 0014](0014-work-node-hierarchy-and-execution-control.md), [decision 0015](0015-dynamic-graph-and-local-perturbation.md), [decision 0032](0032-search-is-primary-navigation.md), [decision 0058](0058-the-galaxy-layout-stays-solver-free.md), [decision 0101](0101-folded-parents-draw-their-edges-and-answer-the-keyboard.md)

## In short

A large codebase has far too many items to draw at once. kGraf folds smaller items into the larger item that holds them, such as functions into their file. At most 1,000 are drawn unless you open more. Click a folded item to open it. Search still finds anything inside.

## Context

With tens of thousands of points, a graph view stops showing structure.

## Decision

- **Nodes fold into their structural parent:** a code chunk into its file or symbol, a file into its directory, a directory into its parent. A directory holding only one subdirectory is merged into it. A task folds into its phase or section, and larger units above them.
- **At most 64 visible children per node.** Longer lists are split into labeled groups.
- **At most 1,000 nodes drawn.** Above that, the deepest and largest branches fold first, and the drawn set is kept stable as the graph changes. A view you expanded past the budget by hand is allowed to, and says so.
- **A folded node shows a count.** A click expands it and a second click folds it. A search result is always drawn.
- **Only things that need you are badged:** a failure or an item waiting for you, counted once on the item. A folded parent shows one running count. Quiet activity and file reads do not count.

## Options rejected

- **Folding whole levels:** one new item flips everything at that level.
- **No memory of earlier folding:** a small edit at the budget edge could flip unrelated parts.
- **Counting all activity:** routine work would hide what needs you.

## Consequences and limits

The folded state depends on edit history, so a fresh reload can draw a different, equally valid view. Folding changes only what is drawn. How a folded node draws its edges and answers the keyboard is covered in [decision 0101](0101-folded-parents-draw-their-edges-and-answer-the-keyboard.md).
