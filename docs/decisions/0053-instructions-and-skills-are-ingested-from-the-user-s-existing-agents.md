# Decision 0053: kGraf reads the instructions and skills you already use with other agents

**Status:** Accepted
**Related:** [decision 0043](0043-one-shared-prefix-many-private-slices.md), [decision 0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md)

## In short

kGraf reads the instruction files and skills that you already use with other coding agents, so you do not copy them by hand. A skill is a folder with a `SKILL.md` file that tells a model how to do a task. A skill may list the only tools allowed while it is active (`allowed-tools`). kGraf enforces that list itself and does not rely on the model to obey it.

Words used on this page:

- The **orchestrator** is the agent that plans your request and directs the others.
- A **worker** is an agent that carries out one task.
- A **held** task is paused until you act.
- The **shared prefix** is the identical text every worker's request starts with.
- A **brief** is the written instructions a worker is given.
- A **subagent** is a helper that a worker starts.

## Context

Users already have instructions and skills in several agents' folders. Copying them by hand loses their origin and lets copies drift.

## Decision

### Formats and discovery

1. **Skills use the Agent Skills `SKILL.md` format:** YAML frontmatter, a markdown body and optional bundled files.
2. **Instructions are markdown files** in the style of a project instruction file. They are read as ordered layers, from your global settings to the project, each with its source path.
3. **Discovery** reads the known local folders of other coding agents. `kgraf instructions` also imports any folder you point it at. The result is an inventory at `.kgraf/inventory.json`, written by `kgraf instructions scan` through a temporary file and a rename.
4. **No silent winner.** Identical skills found in several places are merged, with every source kept. Two skills with one name and different content are reported as a conflict, and the one you choose is used. Layers are never joined without recording where each part came from.
5. **Server-side instructions are not fetched.** No documented public API for reading a user's account-level instructions was found among the vendors checked, and the check was not exhaustive. Export such material to a folder and import it.

### How a worker uses a skill

- **Catalog.** Each skill's name and description go into the shared prefix, one line each, with control characters escaped so a description cannot pose as another entry. A run reads the inventory once when it is built. A missing inventory means no skills. An unreadable one fails the run. With no skill that the model may invoke, no tool is added and the prefix is unchanged.
- **Activation.** A worker calls the `skill` tool and receives the body in a `<skill_instructions>` block tagged with the name and a content hash. The tool refuses an unknown skill and one marked `disable-model-invocation`. Activated text is tagged so it is never mistaken for something you said.
- **Where.** Workers only. The orchestrator's planning calls carry no tools. A task brief that names skills is refused. The benchmark bridge (`--tbench-bridge-socket`) reads no skills and says so.
- **Unknown tool names.** When a skill is activated, every `allowed-tools` entry must name a tool the worker has, built in or from a connected MCP server. An unknown entry refuses the activation. The message names it and lists the available tools. It also suggests the real tool for common names: `Bash` is `shell`, `Read` is `read_file`, `Edit` and `Write` are `apply_patch`.

### Enforcing `allowed-tools`

- A call outside the list is refused, and the refusal names the skill. Several active skills intersect. The `skill` and `write` rules do not conflict: activating a skill declares no file writes.
- The check happens at approval and again when each call starts, so a call issued after an activation in the same round is refused too.
- A resumed worker re-activates its earlier skills at the recorded content hash. If a skill was edited, removed or made not invocable since, the resume is refused. Restore the skill or start a new run.
- A subagent inherits its parent's restrictions at the time it is spawned, kept in its spawn record. Its own activations can only narrow further. A spawn from a worker whose policy is not yet known is refused.
- A skill's refusal comes first. A permission rule may also ask about or deny the call. The message then says so, and nobody is asked about a call that cannot run.
- A refused shell call counts as a refusal of the `shell` tool, with the program kept beside it.
- `report_shortfall` (the tool a worker uses to say it lacks something) is never restricted. A worker may report that a skill refused it a tool. That report goes to the orchestrator with the skill's name, because no permission grant lifts a skill's list ([decision 0093](0093-a-worker-reports-a-shortfall-and-the-orchestrator-grants-within-the-operator-ceiling.md)).

## Why

A control that only asks the model to comply does not hold, so the runtime enforces it. An ignored tool name in a list that restricts would be a silently wrong restriction, so it is refused.

## Consequences and limits

- Supporting another agent's folder layout means adding a row to a data table.
- The importer does not check tool names, because it does not know which MCP servers a worker will have.
- A vendor that documents a public API for account-level instructions would justify adding a fetcher, verified against that running service.
