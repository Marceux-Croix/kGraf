# Decision 0062: The product is named kGraf, and state left by the former name Haustoria keeps working

**Status:** Accepted
**Related:** [decision 0056](0056-long-running-tasks-resume-from-a-run-state-record.md), [decision 0059](0059-the-ledger-is-an-event-sourced-hash-chain-with-an-external-tip.md), [decision 0061](0061-windows-msi-via-wixl.md)

## In short

The product is **kGraf** (lowercase k, capital G); code and paths use lowercase `kgraf`. It was formerly called Haustoria. A project set up under that name is moved over on first use, so you keep its history and settings.

Words used on this page:

- A **worker** is an agent that carries out one task.
- The **ledger** is kGraf's local record of every model call and its cost.
- A **worktree** is a separate checkout of your repository where a worker edits.
- An **attempt** is one try at a task.
- A **sandbox** is a set of operating system limits on what a command can do.

## Context

"Graf" was rejected as a name. It is one letter from a popular tool that also builds code graphs for coding agents. Their commands, folders and variables would look alike, so a typo could run the wrong tool.

A project used under the former name holds costly state: the accounting ledger, run records, transcripts and git worktrees registered by absolute path.

## Decision

| Was | Is |
|---|---|
| binaries `haustoria`, `haustoria-app` | `kgraf`, `kgraf-app` |
| project state folder `.haustoria/` | `.kgraf/` |
| environment variables `HAUSTORIA_*` | `KGRAF_*` |
| keychain service `haustoria-mcp-oauth` | `kgraf-mcp-oauth` |
| settings and log folders `Haustoria` | `kGraf` (`kgraf` on Linux) |
| Debian package `haustoria` | `kgraf` (replaces the former one) |
| refs `refs/haustoria/attempts/*`, branches `haustoria/<run>` | `refs/kgraf/...`, `kgraf/<run>` |

Every move fails loudly and prints one notice.

1. **State folder.** On first use, `.haustoria/` is renamed to `.kgraf/` if the latter does not exist. A lock and pending mark beside it make exactly one of several concurrent first uses do the move. A killed move finishes on the next use.
2. **Refusals, checked before anything changes:** the move is refused in four cases. Both folders exist. A symbolic link sits where the move must write or lock, because a repository could ship one to aim a write outside the project. Git is missing or failing while registered worktrees exist. The former version is still working there.
3. **Repair.** Worktrees are repaired with git's own tools, and the git references for attempts are renamed. Absolute paths stored in the graph database and state JSON files are rewritten in place. Anything still naming the old path is listed in the notice.
4. **Both folder names are protected.** Workers cannot write to either state folder or the migration lock under any spelling variant, including in a merge back.
5. **History is not rewritten.** The ledger and its anchor file move as they are, so the hash chain still verifies. Transcripts keep their recorded paths. Integration branches belong to you and keep their names; a resumed run keeps its branch.
6. **Compatibility.** A `KGRAF_*` variable wins over its `HAUSTORIA_*` form. The former one is used alone with one warning. Former log targets, MCP placeholders, lock tags and markers are read as kGraf's.
7. **System names.** A stored login token is copied to the new keychain service, read back to confirm, then removed. The Windows installer upgrades over the former install.

## Options rejected

- Keeping both names forever.
- A symbolic link from the old folder name: a sandbox and merge hazard.
- Rewriting ledger paths: it breaks the hash chain.
- Renaming your branches.

## Consequences and limits

- A worker that was in flight cannot resume across the rename, because its system prompt names the product and the transcript no longer matches. Finish or stop running work before upgrading.
- An older process holding no worktree is not detected. On Unix it keeps writing through open files; on Windows the rename fails.
- The Windows lock path is compiled and tested in a build but not run on Windows hardware.
- macOS permission grants do not carry over, and a former app bundle stays until you remove it.
- One name in the Windows sandbox capability identifier is deliberately unchanged, because it is already part of grants on users' disks.
