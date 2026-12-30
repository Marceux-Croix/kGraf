# Decision 0030: Checks on agreements between tasks: catch faults before work starts, and judge changes by running tests

**Status:** Accepted
**Related:** [0013](0013-document-corpus-seeds-the-graph.md),
[0018](0018-continuous-merge-and-gate-nodes.md),
[0019](0019-gates-at-hierarchy-joins-and-tests-in-done.md),
[0024](0024-the-orchestrator-is-the-hypothesis.md),
[0026](0026-agent-communication-is-durable-prose.md),
[0027](0027-contracts-are-amended-or-superseded.md),
[0029](0029-agents-may-challenge-a-contract.md)

## In short

The **orchestrator** (the agent that plans the work) splits a request into **contracts**: one task each, with the files it may write and a check that says when it is done. An **interface** is a written agreement between two contracts, one that produces code and one that uses it. With the optional contract checks on, kGraf tests each interface before any code is written. It also judges a later change to one by running tests, not by asking a model. So mismatched work is caught early.

## Context

**Workers** (the model agents doing the contracts) run in parallel and cannot see each other's work. If two of them assume different
signatures or behavior, both can pass their own checks and still not fit together. The cheapest time
to find that is before they start.

A second problem is how to label a change to an interface. A compatible change can be **amended**, meaning prior work still holds. A breaking one must be **superseded** (replaced), meaning prior work is wrong. Replacing is expensive, so whoever judges the label is pushed toward "compatible". A test run has no such bias. **Dispatch** below means starting the workers.

## Decision

### Switch

Contract checks are off by default and turned on per run with `--contract-checks`. They are
experimental.

### Classifying a revision

kGraf classifies a proposed revision by running the prior tests against it, plus a type-compatibility
check where the language has one. Both pass: **amend**. Either fails: **supersede**. A third outcome,
**re-decompose**, covers a plan split that was wrong and cannot be fixed by changing the interface. An
agent may claim an amendment; kGraf verifies it first. A compile-only interface (below) is judged on compatibility alone: the old **consumers** (code that uses it) must still compile.

### Three checks before dispatch

1. **Stub-compile.** A **stub** is the **producer's** (writing contract's) code with signatures and placeholder bodies. The
   consumer's code must compile against it. kGraf also breaks files on purpose to prove
   that the command really builds them.
2. **Test can fail ("vacuity").** The interface's test must fail against the stub and pass against a **reference**, a correct implementation written by the orchestrator. A test that passes on the stub proves nothing.
3. **Handshake** (each side writes down what it expects). Each party states in writing what it will provide and consume before writing
   anything. Whether agent-written statements catch real disagreements is a hypothesis, not a proven
   mechanism ([0031](0031-closing-the-vacuity-and-handshake-holes.md),
   [0078](0078-handshake-mismatch-diagnosis-and-the-checks-default.md)).

All three run in the sandbox.

### Where the check comes from: derive first, ask the model only for judgment

For each pair where one contract uses another's code (an **edge**), kGraf first derives a check from the
repository, at no model cost:

- **Stub:** the producer's files that hold a placeholder body; otherwise its current code.
- **Consumers:** repository files that use the producer's names.
- **Command:** from the project's manifests (table below).

A derived check that passes is registered as a **compile-only interface**: no reference, no test, no
handshake. It proves the consumers build, not that the producer behaves correctly. After the producer
finishes, the same command runs with its delivered files laid over the base, so a signature change
that breaks a consumer fails the attempt. If the base itself fails to build, or the check cannot run,
there is no verdict and the producer is not failed.

| Language | Command | Only when |
| --- | --- | --- |
| Rust | `cargo test --no-run -p <packages>` | a package manifest covers the files |
| Python | `python3 -c "import <modules>"` | resolves imported names only, not call shapes |
| TypeScript | `node <tsc> --noEmit -p <dir>` | one `tsconfig.json`, the project's own compiler in `node_modules`, `node` installed |
| Go | `go vet <packages>` | one `go.mod` above every file, `go` installed |
| Java | `javac -proc:none ...` | no Maven, Gradle or Ant file, `package` lines match directories |
| C# | `dotnet build --no-restore <project>` | one `.csproj`, dependencies already restored |

Other languages get no derived check. The check runs on a copy of the base commit, so only tracked
files are present: an ignored `node_modules` or `obj/` means no check.

The orchestrator is asked to write a behavior check (a reference and a small test) only when all of these hold:

- the producer writes source files in one of these languages;
- no repository test already exercises it alone;
- a test of it alone could exist. A producer that declares no writes, only
binary outputs, or only data and notes is not asked about.

### The interface call

With checks on, the orchestrator's model is called twice: once for the contracts, once for interfaces. A wrong
interface never re-asks for the contracts.

- At most two asks. The re-ask quotes the previous answer and every refusal, and covers only what still has no accepted interface.
- A compile command that cannot run is replaced by the derived one, with a notice. This covers a
  whole command line given as one program name, an output path outside the repository, and a command
  that fails to build the files. A command naming a script nobody supplies is refused.
- A test file that only defines `test_` functions and never calls them gets the calls appended, with
  a notice. If kGraf cannot call them safely (fixtures, `async`, decorators, pytest classes), the
  interface is refused.
- An interface refused again for reasons already given is not asked for again. If the only fault is a
  missing tests file, it is kept as compile-only.
- A reasoning model is not held to the 4,096-token answer cap that applies to a non-reasoning one,
  because reasoning counts against the output limit
  ([0098](0098-one-reasoning-level-setting-covers-every-model-call.md)).
- Under a run time limit (`--time-limit`), these calls may use 30 percent of it. Optional asks past
  that budget are skipped. The contracts call is never skipped.

### Unchecked is counted, never silent

An edge with no accepted interface is recorded as **unchecked**, with the reason, counted as `not
run` in the report, and named in a notice. The run is not **held** (made to wait) because the orchestrator could not write an
interface. A missing check program (`pytest`, say) skips that interface's checks with a notice and makes no contract wait. The run's **gate** (test run on the merged work) still judges the work.

A check that fails goes back to the orchestrator once if no work has started. If contracts are still made to wait, or no re-plan is possible, the checks are dropped with a notice. The contracts run, and the edges are
counted as not run. A failed handshake is dropped at once, without a re-plan. A plan you approved, or
interfaces you supplied, keep their holds ([0031](0031-closing-the-vacuity-and-handshake-holes.md)).

### The plan is checked against the repository

Before dispatch, kGraf refuses a plan, naming the cause and a fix, when:

- the instruction names a file with placeholder bodies that no contract writes;
- an acceptance command loads a workspace member whose manifest nobody has written yet, or writes a
  package the workspace does not list (checked for Cargo, Go workspaces and Maven);
- a member manifest is written with no source file for it (Cargo);
- no contract at all declares a write. A contract that only checks, with no writes, is fine next to others.

Where a Cargo finding has a simple automatic fix (add a dependency edge, let the contract write the
manifest, add a minimal source file), kGraf applies it, at most four per plan. It says so.

A **placeholder** (an unfinished function body) is found only in code, never in comments or strings: `todo!()`,
`unimplemented!()`, `NotImplementedError`, `NotImplementedException` and raised "not implemented"
messages. A Python or Ruby abstract method that raises `NotImplementedError` is not one.

A file that only an already finished contract wrote, and no open contract writes, is handed to the contract that asks for it, with a notice. This happens in runs with no one watching. User deny and ask rules still win.

### Cut-off and malformed answers

An answer the model ended itself just after a complete value, with only closing brackets missing, is closed automatically. Any other early stop is re-asked once for free. An answer cut at the output
limit is never guessed at. Each repair is written to the **trace** (the run's log).

When a time limit stops the last possible **attempt** (one try at a contract), its files is still verified and merged if it
passes.

## Why

- Running the old tests against a new revision costs one test run and settles the question without
  argument.
- A bad split recorded as a bad interface gets a second contract with the same defect. Naming it
  **re-decompose** sends the work back to planning.
- Deriving first matters on local models. In one measured run of a multi-crate Rust workspace, deriving registered five compile-only interfaces in about 12 s, with no interface call. Asking the model had spent 433 s on three refused answers.
- A third interface ask almost never produced an accepted interface, and each ask cost minutes.

## Options rejected

- **Let the orchestrator judge amend versus supersede.** The pressure toward "compatible" is exactly
  what a test removes.
- **Two outcomes only.** A bad decomposition would be recorded as a bad interface.
- **Rely on agents challenging contracts.** Kept, but it needs an agent to notice. These checks need
  nobody to.
- **Treat the handshake as proven.** In a published study, a message of about 130 tokens recovered 82 to 98 percent of the ground lost to blind parallel work. That message carried facts the
  experimenters supplied, so it is an upper bound, not proof that agents can write it.

## Consequences and limits

- Which contract uses which is read from dependencies between contracts. A contract that uses another's names
  without declaring a dependency is not detected; a dependency kept only for ordering is counted as
  unchecked.
- A test meant to fail on the stub can fail for the wrong reason, such as a compile error.
- A compile-only interface does not tell a wrong producer from a right one.
- The derived compile commands for TypeScript, Go, Java and C# have not been run against a real
  compiler of those languages. Only the decision to use them is tested.
- Checks judge each command in a fresh build directory, so they add a cold build.
- Finding users of code by name misses reflection and macros. The orchestrator is then asked as usual.
