# Decision 0064: Open items in your planning documents appear on the graph

**Status:** Accepted
**Related:** [decision 0007](0007-persistence-and-event-spine.md), [decision 0013](0013-document-corpus-seeds-the-graph.md), [decision 0014](0014-work-node-hierarchy-and-execution-control.md)

## In short

kGraf reads your roadmap and task files and shows their open items on the graph before you approve any work. Such an item is marked "presumed": it comes from a document, not from a plan you approved. When a real plan covers the same item, kGraf reuses it, so you never see it twice.

Words used on this page:

- A **work node** is an item of work shown on the graph.
- To **dispatch** a task is to start a worker on it.

## Context

A fresh project has no work nodes until a plan is dispatched, so you cannot see at a glance what your own documents say remains.

## Decision

- **Sources.** Markdown files named ROADMAP, TODO, PLAN, MILESTONES, BACKLOG or TASKS, in the project root or `docs/`. `kgraf index` reads them on every run, and the desktop app reads them when it opens a project. A fixed-rule parser reads status tables and task lists; a model reads plans written as prose. Only regular files up to 4 MiB are read, and a cited path is never followed through a link out of the project.
- **A node and its origin.** It records source document, section, how it was parsed, when it first appeared and what adopted it. It stores no status.
- **Status is derived** on each read from what the document claims and whether the files and symbols it names exist. Disagreement (marked done but the file is missing, or not started but the code exists) is shown. This checks a claim against the code; it runs no tests. A damaged record shows as unknown and is not counted as remaining work. A cited path counts as missing only if it plausibly belongs to this project.
- **Re-reading is safe to repeat.** Identity comes from the document's structure. An entry that disappears is marked gone, not deleted, and returns under the same identity. A plan item that matches a presumed node adopts it, so one piece of work is never drawn twice.

## Options rejected

- **A stored status column:** it would drift from the real state.
- **A model reading every document on every run:** costs a call each time and is unstable.
- **Deleting entries a document drops:** editing a document does not make work vanish.

## Consequences and limits

A project with no planning document gets a notice, not an error. The desktop app only reads an already indexed project; it does not create or rebuild one.
