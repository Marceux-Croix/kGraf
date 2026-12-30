# Decision 0066: Several projects open in one window, switched from the navigation rail

**Status:** Accepted
**Related:** [decision 0017](0017-concurrency-limits-and-settings.md), [decision 0032](0032-search-is-primary-navigation.md), [decision 0034](0034-one-text-surface.md), [decision 0054](0054-a-native-rust-shell-that-runs-without-a-gpu.md), [decision 0063](0063-one-live-activity-card-routing-back-to-the-graph.md)

## In short

One window can hold several projects. A list at the side switches between them and shows which one needs you. Projects you are not looking at keep running.

Words used on this page:

- A **route** is one way to reach a model: a vendor, a request format and an address.
- A **held** task is paused until you act.

## Context

With more than one project, you need to see which needs attention, without that view becoming a second work surface.

## Decision

- Each open project has its own scheduler, graph and runs. Only one is shown. Switching changes the display only.
- The switcher is a list in the navigation rail: name, one line of state and a status dot. A collapsed view names which projects need attention and why. Closing a busy project is queued until it is idle.
- The dot is worked out from live state and never stored. In order of priority: yellow means it needs you (an approval or a failure), and cyan means new results since you last looked. Blinking gray means working, and off means idle.
- The list of open projects is configuration (folders, order, shown one). It holds no counts of work. Two windows sharing the file do not clobber each other's edits.

## Options rejected

- A window per project.
- A tab strip: it suggests documents and has no room for a status line.
- One scheduler across projects: it would mix one project's routes and limits with another's.

## Consequences and limits

The switcher has no action buttons. Every open project costs background threads whether shown or not. A folder that is missing or cannot be opened stays listed with the problem as its state line.
