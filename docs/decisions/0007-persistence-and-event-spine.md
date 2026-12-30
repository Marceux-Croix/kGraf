# Decision 0007: One database per project, with status worked out when read

**Status:** Accepted

**Related:** [0002](0002-rust-tauri-local-desktop.md), [0010](0010-galaxy-ui-stack.md)

## In short

Each project has one SQLite database file. It stores only facts. Anything the screen shows as status, such as "done" or "blocked", is worked out when read, so it cannot go stale. The database itself records every change, so the screen cannot miss an update.

## Context

- A stored status field is a second copy of the truth and will drift. Computing it makes drift impossible.
- If each code path had to announce its own changes, one would eventually be missed and the graph would look stale. Database triggers cannot miss a change.
- The graph stores file paths and line ranges, not source text, so it can never serve stale code.
- An embedded database needs no server and fits a local-only tool.

## Decision

- One embedded SQLite database per project holds the code graph, agent state, run history and messages. The code graph is the map of files, functions and the calls between them.
- Only facts are stored. Display status is derived when read.
- A code node has a file path and a line span. Source is read from disk when needed.
- Database triggers append to a **change log**. One poller reads it from a saved position and updates the interface.
- A run is one saved unit of an agent's work, with a parent run, so work handed from agent to agent forms a tree.

## Why

SQLite handles millions of nodes and edges with queries under a millisecond in a comparable code-indexing project.

## Options rejected

- **A dedicated graph database.** A server or heavier dependency for no needed speed.
- **In-memory state with snapshots.** The graph reads run state constantly, and a crash must be recoverable.
- **Events written by hand in code.** One gets missed.
- **Stored status for speed.** Drift costs more than the computation.

## Consequences and limits

- A state that cannot be derived from stored facts is not shown.
- Layout positions are cached in the database so nodes do not jump between reindexes.
- Rereading the code compares fingerprints of file contents, because a fast edit can keep the same size and time.
- A turn is saved only when every tool call in it has a result, since half-written tool state makes a transcript impossible to resume.
- Every message, including worker-to-worker, is recorded ([0004](0004-single-orchestrator.md)).
- Each event carries a number for which copy of a worker sent it. A replaced worker's events are then not mistaken for live ones.
