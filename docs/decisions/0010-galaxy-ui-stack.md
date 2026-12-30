# Decision 0010: The graph layout is computed once, saved, and stays in place

**Status:** Accepted. The renderer is superseded by [0054](0054-a-native-rust-shell-that-runs-without-a-gpu.md), and the layout refinement by [0058](0058-the-galaxy-layout-stays-solver-free.md).

**Superseded by:** [0054](0054-a-native-rust-shell-that-runs-without-a-gpu.md) (the renderer)

**Amended by:** [0015](0015-dynamic-graph-and-local-perturbation.md), [0058](0058-the-galaxy-layout-stays-solver-free.md)

**Related:** [0002](0002-rust-tauri-local-desktop.md), [0003](0003-graph-is-the-only-surface.md), [0007](0007-persistence-and-event-spine.md)

## In short

The graph is kGraf's on-screen map of your code and work. Each dot (node) gets its position once, from its folder and depth, and the position is saved. The window only draws it. So the picture stays put as your code changes, and you can find things where you last saw them.

## Context

- Running a physics simulation in the drawing layer becomes a tangle well before ten thousand nodes.
- Positions derived from a number computed from each folder path keep clusters apart by construction and stable when the code is read again.
- At scale, the center washes out because of edges, not nodes, and a plain brightness boost leaves blue hub nodes dim.
- If positions are recomputed on every request, agents appear to teleport.

## Decision

- Layout is computed in the Rust core and cached in the database. The window receives positions, sizes and colors.
- Each node has a fixed place: a ring per folder, and the third axis for call depth (how many calls lead to it). No physics solver runs ([0058](0058-the-galaxy-layout-stays-solver-free.md)).
- Agents get their own shapes. They do not reuse the color and size that describe code nodes.
- Lines between nodes (edges) get dimmer as their number grows. Glow is boosted by dominant color channel, not overall brightness.
- Edge opacity follows how confident kGraf is in that call, since call resolution can be a guess.
- Selecting a node shows its direct neighbors, dims the rest and moves the camera to them.
- Code or layout taken from other projects keeps their copyright notices.

## Why

Computing positions once keeps drawing cheap and positions stable. Agent links use the same edge table as code links, so selection and filtering work on them too.

## Options rejected

- **A force layout computed in the window.** Good below about 100 text-heavy nodes, not at this scale.
- **A general graph-drawing library.** Unneeded once positions are computed elsewhere.
- **Layout on a background thread in the window.** Does not fix stability.

## Consequences and limits

- The number of labels and the drawing detail are limited as the node count grows.
- Positions are computed for both code and agents in one scene.
