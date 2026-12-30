# Decision 0093: What happens when a worker is refused something it needs

**Status:** Accepted
**Related:** [decision 0029](0029-agents-may-challenge-a-contract.md), [decision 0053](0053-instructions-and-skills-are-ingested-from-the-user-s-existing-agents.md), [decision 0083](0083-host-writes-never-follow-a-link-and-merge-back-holds-the-declared-writes.md), [decision 0084](0084-workers-run-an-allowlist-of-build-and-test-commands-in-the-sandbox.md), [decision 0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md) (permission modes, which set what may be granted)

## In short

A **worker** (an agent doing one task) sometimes cannot finish because a command, tool or file is refused, or its instructions are wrong. It reports this with the `report_shortfall` tool instead of guessing. By fixed rules, kGraf then grants the permission, adds to the instructions, or pauses the task and asks you.

Words used on this page:

- A **held** task is paused until you act.
- To **dispatch** a task is to start a worker on it.
- A **brief** is the written instructions a worker is given.
- A **sandbox** is a set of operating system limits on what a command can do.
- The **verifier** is the part of kGraf that checks a worker's result before merging it.

## Context

A worker may run only an allowed set of build and test commands. A task that needed another program had its command refused. The worker could only say so in text that reached nobody. A check that always passes then accepted a guessed answer.

## Decision

### Refusals and reports

- kGraf may refuse a call because of the write scope, the command rules, a skill's tool list or an approval nobody can give. The refusal then starts with the next step: do not work around it. Call `report_shortfall`, say what you need and why, then stop. A malformed tool call is reported as an invalid call, not a refusal.
- A report has a kind. **Permission** means something was refused; it also has a scope: command, file or tool. **Instructions** means the task is wrong or missing something.
- **A report must match a recorded refusal.** kGraf picks the subject from the worker's refused calls, not from its wording. With no match, the worker is told what is on record and keeps working. After two such answers, the next one ends the attempt as a failure.

### What happens

The permission mode decides what may be granted ([decision 0094](0094-permission-modes-bypass-limits-grouped-requests-and-plan-review.md)):

- A grant starts a fresh attempt with that permission named in its brief. A program grant covers that program only, never what it runs. So `env curl x` needs both `env` and `curl`. kGraf checks your deny and ask rules, then grants all the programs such a wrapped command needs together.
- Commands that no program grant can cover (`ssh HOST CMD`, `watch`, `find -exec`, a script kGraf cannot read) stay refused.
- A shell script is never granted by naming the shell. The programs inside it are granted, or the worker is told to split it into separate commands.
- An instructions report adds the text to the next attempt as quoted data, once. A second one holds.
- A file that another task owns is never granted in any mode. The worker is told whose it is and to keep to its own files, and told what check judges its attempt.
- Otherwise the task is held with a question saying what would allow it.
- At most two re-dispatches per task, and one report per attempt that reaches a decision.
- A granted command is still confined to the sandbox, and the merge still refuses changes outside the declared files.

### If the worker does not report

kGraf files the report itself, once per attempt, in these cases:

- The same command line is refused twice. A call that only writes one file is not counted; the refusal tells the worker to use `apply_patch`.
- The same path is refused by the write scope twice.

The report is labeled as filed by kGraf and follows the same path as the worker's own.

### A held shortfall is checked first

If an attempt that is about to be held changed files, it is still checked in scope. If it passes, it is merged and the refusal is recorded as a note. If it fails, it stays held, and the reason includes the failure.

### What "unverified" means

A contract is reported `unverified <id>: <reason>` when its check cannot confirm anything (`true`, `:`, `exit 0`). A real check that passed verifies the work even if the worker was refused something along the way; that refusal is printed as a `notice`.

## Why

A worker's words choose what is asked for, never whether it is granted, so a model cannot talk its way to more access. The verifier, not the worker's history, decides whether the task is met.

## Options rejected

- A separate report channel: the channel for disputing an interface already carries an identity the worker cannot forge.
- Letting the model name the grant.
- Having a model rewrite the instruction.
- A permission limit stored in a project file.
- Detecting a container automatically: a wrong guess would lift the rules on a real machine.
- Failing a finished contract because it was refused something.

## Consequences and limits

- Every orchestrated worker's prompt includes the tool.
- A run that needs an ungranted program ends blocked with the program named, instead of completing on a guess.
- A worker refused its needed program that worked around it, and whose check is weak but not empty, is reported verified with a notice.
- Whether instructions reports should go to the orchestrator first, and whether an MCP tool refused under a scope should be grantable, are open.
