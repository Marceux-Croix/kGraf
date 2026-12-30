# kGraf error codes

Look up a `KG-nnnn` code here to see what went wrong and what to do. kGraf is a desktop app and a command line tool (`kgraf`). It directs AI models that work on your code.

## How to share the diagnostics file

kGraf saves error codes to a diagnostics file on your computer. It never sends that file anywhere.

- `kgraf diag show` prints a summary and the file's path.
- `kgraf diag export` writes a copy with private values removed, named `kgraf-diag-export-<ts>.jsonl`, in the current folder. Send that copy with your problem report.

In the entries below, "the message" is the error text kGraf showed you. The diagnostics file keeps a shorter copy of it, called the context.

## Words used on this page

- **Run:** one job, from your instruction to the finished work. It has a run id.
- **Orchestrator:** the model that plans a run and gives out the work.
- **Worker:** a model that does one task of the plan.
- **Contract:** one task of the plan.
- **Provider:** a company or local server that runs models.
- **Route:** the way to one provider. You write `route:model` to pick a model on it.
- **Adapter:** the code in kGraf that talks to one kind of provider.
- **Credential:** your API key or sign-in for a provider or server.
- **Decider:** a model that picks from a fixed set of answers.
- **Ledger:** kGraf's local record of every model call and its cost.
- **Graph:** kGraf's map of your code. `kgraf index` builds it. Its file is also called the index.
- **Worktree** or **workspace:** a separate git copy of your project where one worker edits.
- **Land:** merge a run's finished work into your branch.
- **Sandbox:** operating system limits on what a command can do.
- **Transcript:** the saved history of one worker, used to resume it.
- **Context window:** the most text a model can read at once.
- **Prompt prefix:** the fixed text at the start of every request from a worker.
- **Skill:** a file of instructions (`SKILL.md`) that a worker can turn on.
- **MCP server:** a program or web service that gives workers extra tools (Model Context Protocol).
- **TLS:** the encryption that protects network connections.
- **OAuth:** a common way to sign in to a web service without giving the program your password.

## About the codes

Codes are grouped by crate, the part of kGraf that reported the error. A code that ends in 99 covers errors of that crate with no code of their own. Most of those are in one table at the end.

This page is generated from `crates/kgraf-diag/src/glossary.rs`. To change it, edit that file and run `cargo run -p kgraf-diag --bin gen-errors-doc`.

## Unclassified

### KG-0000 Unclassified

**Meaning:** An error occurred, and kGraf did not record which part it came from.

**Likely cause:** The error came from code that this list does not cover.

**What to do:** Read the message. If the error returns, run `kgraf diag export` and share the copy.

## kgraf-capacity

### KG-2001 Descriptor Limit Unreadable

**Meaning:** kGraf could not read the limit on open files for its process.

**Likely cause:** The system refused the request.

**What to do:** Nothing. kGraf uses a safe low default.

## kgraf-cli

### KG-1001 Log Filter Invalid

**Meaning:** `KGRAF_LOG` has a part that kGraf cannot read.

**Likely cause:** A typo in the variable.

**What to do:** Fix or unset `KGRAF_LOG`.

### KG-1002 Built-in Log Filter Invalid

**Meaning:** kGraf's own default log filter is not valid.

**Likely cause:** A defect in this build.

**What to do:** Run `kgraf diag export` and share the copy.

## kgraf-core

### KG-0101 Price Missing

**Meaning:** kGraf has no price for a model, so it cannot work out what its calls cost. The call still runs and goes into the ledger. Its spend shows as unpriced.

**Likely cause:** The model is new or renamed and is not in your prices file.

**What to do:** Add the model to the file you pass with `--prices` (the app reads `.kgraf/prices.json`), or use a listed model.

## kgraf-decide

### KG-1501 Decider Unreachable

**Meaning:** kGraf could not reach the decider (a model that picks from fixed answers).

**Likely cause:** The route is down, or its API key is wrong.

**What to do:** Check the server and API key of the `--model-route typed-decision=route:model` route.

### KG-1502 Decider Reply Undecodable

**Meaning:** kGraf cannot read the decider's reply.

**Likely cause:** The model answered in the wrong format.

**What to do:** Retry, or name another model in `--model-route typed-decision=route:model`.

### KG-1503 Answer Outside Space

**Meaning:** The decider gave an answer that is not on the allowed list.

**Likely cause:** The model ignored the list.

**What to do:** Retry, or name another model in `--model-route typed-decision=route:model`.

### KG-1504 Answer Count Mismatch

**Meaning:** The decider returned more or fewer answers than there were questions.

**Likely cause:** The model skipped or added answers.

**What to do:** Retry, or name another model in `--model-route typed-decision=route:model`.

### KG-1505 Duplicate Question Id

**Meaning:** One group of questions uses the same question id twice.

**Likely cause:** A defect in kGraf.

**What to do:** Run `kgraf diag export` and share the copy.

### KG-1506 Missing Answer

**Meaning:** The decider did not answer one of the questions.

**Likely cause:** The model dropped it.

**What to do:** Retry, or name another model in `--model-route typed-decision=route:model`.

### KG-1507 State Too Large

**Meaning:** The information sent to the decider is over its size limit.

**Likely cause:** A large graph on a decider with a small context window.

**What to do:** Use a decider with a larger window in `--model-route`.

### KG-1508 Decider Accounting Failed

**Meaning:** kGraf could not record a decider call in the ledger.

**Likely cause:** The ledger file is locked or not writable.

**What to do:** Check `.kgraf/ledger.db` and your free disk space.

## kgraf-diag

### KG-9901 Diag Internal

**Meaning:** kGraf could not prepare or write a diagnostics record.

**Likely cause:** A full disk, or a permission problem in the diagnostics folder.

**What to do:** Run `kgraf diag show` to see the file path. Free disk space or fix permissions. Records resume when writing works.

### KG-9902 Diag File Open Failed

**Meaning:** kGraf could not open the diagnostics file.

**Likely cause:** The folder is missing, or you lack permission.

**What to do:** Run `kgraf diag show` to see the file path. Fix that folder's permissions, or set `KGRAF_DIAG_PATH` to a file you can write.

### KG-9903 Diag File Write Failed

**Meaning:** kGraf could not write the diagnostics file.

**Likely cause:** A full disk or a permission problem.

**What to do:** Run `kgraf diag show` to see the file path. Free disk space or fix permissions.

### KG-9904 Diag File Read Failed

**Meaning:** kGraf could not read the diagnostics file.

**Likely cause:** The file is unreadable or was removed.

**What to do:** Run `kgraf diag show` to see the file path. Check the file's permissions.

### KG-9905 Diag File Lock Failed

**Meaning:** kGraf could not lock the diagnostics file.

**Likely cause:** Another process holds it, or the file system has no file locks.

**What to do:** Retry. If it fails again, set `KGRAF_DIAG_PATH` to a file on a local disk.

## kgraf-fleet

### KG-1601 Prompt Cache Key Wire

**Meaning:** A provider is listed with a prompt cache key that its API style cannot take.

**Likely cause:** A wrong entry in kGraf's provider list.

**What to do:** Run `kgraf diag export` and share the copy.

### KG-1602 Unknown Provider

**Meaning:** A provider id is not in kGraf's provider list.

**Likely cause:** A typo, or your kGraf version lacks the provider.

**What to do:** Use an id from `kgraf providers` or from the message.

### KG-1603 Fleet Credential Missing

**Meaning:** A provider has no credential.

**Likely cause:** The API key variable is not set where kGraf runs.

**What to do:** Set `KGRAF_<ROUTE>_API_KEY` in your own shell. The message names the variable.

### KG-1604 Fleet Credential Unusable

**Meaning:** kGraf cannot use a provider's credential.

**Likely cause:** The key is empty or malformed.

**What to do:** Set a valid key in the variable that the message names.

### KG-1605 Provider Setup Failed

**Meaning:** kGraf could not set up a provider.

**Likely cause:** A wrong setting. The message gives the cause.

**What to do:** Fix the setting that the message names.

### KG-1606 Model Kind Invalid

**Meaning:** A route's model kind (such as `embedding` or `rerank`) is not valid.

**Likely cause:** The provider does not accept that kind.

**What to do:** Fix the `kind=` part of `--model-route`.

### KG-1607 Base URL Invalid

**Meaning:** A custom server address does not start with http or https.

**Likely cause:** A typo in the address variable.

**What to do:** Fix `KGRAF_<ROUTE>_BASE_URL`.

### KG-1608 Decider Setup Failed

**Meaning:** kGraf could not set up a decider.

**Likely cause:** A wrong setting. The message gives the cause.

**What to do:** Fix the setting that the message names.

## kgraf-galaxy

### KG-1901 Scene Too Large

**Meaning:** The graph is too large for the graphics card to draw at once.

**Likely cause:** A very large repository shown in full detail.

**What to do:** Collapse parts of the graph. On Linux or Windows you can also start `kgraf-app --force-software` to draw on the CPU.

### KG-1902 Invalid Scene

**Meaning:** The graph view received data it cannot draw.

**Likely cause:** The nodes and links of the graph part do not match.

**What to do:** Reopen the project. If the error returns, run `kgraf diag export` and share the copy.

### KG-1903 Invalid Render Target

**Meaning:** The drawing area has size zero or is larger than the graphics card allows.

**Likely cause:** A window resized to nothing, or a very large display.

**What to do:** Resize the window. If the error stays on Linux or Windows, start `kgraf-app --force-software`.

### KG-1904 Frame Readback Failed

**Meaning:** kGraf could not copy a drawn frame back from the graphics card.

**Likely cause:** The graphics card stopped responding or ran out of memory.

**What to do:** Restart the app. If the error returns on Linux or Windows, start `kgraf-app --force-software`.

## kgraf-graph

### KG-0201 Graph IO

**Meaning:** kGraf could not read the graph database or a source file, or the file is not UTF-8 text.

**Likely cause:** A file was moved or deleted, or is binary where kGraf expected text.

**What to do:** Run `kgraf index` again. If the error returns, check the permissions and encoding of the file in the message.

### KG-0202 Unknown Symbol

**Meaning:** No item in the graph has this symbol name.

**Likely cause:** The name is misspelled, or your files changed since the last `kgraf index`.

**What to do:** Check the spelling. Run `kgraf index`, then retry.

### KG-0203 Bad Query

**Meaning:** kGraf could not read a graph query pattern.

**Likely cause:** A typo, or a kind or relation name that the graph does not use.

**What to do:** Run `kgraf query --help` for the pattern syntax.

### KG-0204 Schema Mismatch

**Meaning:** The graph database has a different layout from the one this kGraf expects.

**Likely cause:** An older or newer kGraf version built the graph.

**What to do:** Delete `.kgraf/graph.db`, then run `kgraf index`.

### KG-0205 No Index

**Meaning:** A command that reads the graph found no graph file for the project.

**Likely cause:** The project was never indexed, or you are pointing at another folder.

**What to do:** Run `kgraf index` in the project first.

### KG-0206 Ambiguous Symbol

**Meaning:** More than one item has this symbol name, and none matches it as a full name.

**Likely cause:** Several files or scopes define the short name.

**What to do:** Retry with a full name from the list in the message.

### KG-0207 Stale File

**Meaning:** A file changed after kGraf indexed it, so the saved line numbers may point to other text.

**Likely cause:** You edited the file since the last `kgraf index`.

**What to do:** Run `kgraf index`, then retry.

### KG-0208 WAL Residue Pending

**Meaning:** A removed project record may still be on disk, in the database's write-ahead log (a side file of changes).

**Likely cause:** Another program read the index for the whole retry time, so kGraf could not clear the log.

**What to do:** Close that program, such as a viewer or a stuck process. kGraf clears the log later, at the latest when the index is closed.

## kgraf-host

### KG-0501 Route Not Ready

**Meaning:** A route is not ready: it has no credential, is not a known route, or its local server does not answer.

**Likely cause:** Setup is incomplete, or a local server (Ollama, llama.cpp, System One, TEI) is not running.

**What to do:** Run `kgraf providers` and fix what it names. For a local server, start it (for example `ollama serve`), set `KGRAF_<ROUTE>_BASE_URL` to its address (such as `KGRAF_OLLAMA_BASE_URL`), or remove the route.

### KG-0502 Run Not Found

**Meaning:** kGraf has no saved record for this run id.

**Likely cause:** The run id is misspelled, or its saved files were removed.

**What to do:** Check the run id, or start a new run without `--resume`.

### KG-0503 Run Configuration Invalid

**Meaning:** A route is not written as `route:model`, or a setting is not valid.

**Likely cause:** A typo.

**What to do:** Fix the route or setting that the message names.

### KG-0504 Settings Error

**Meaning:** A setting is wrong.

**Likely cause:** A bad `.kgraf/worker.json`, no git commit identity, an invalid `package.json`, or a provider kGraf cannot set up.

**What to do:** Fix what the message names. The same settings fail the same way again.

### KG-0505 Route Credential Missing At Build

**Meaning:** A route's credential is not set when the run is set up.

**Likely cause:** The API key variable is not set.

**What to do:** Set the variable that the message names in your own shell.

### KG-0506 Run Step Failed

**Meaning:** A step of the run failed.

**Likely cause:** The message names the step, then its cause.

**What to do:** Read the message and fix that cause.

### KG-0507 Dependencies Not Ready

**Meaning:** The project's dependencies (outside packages) are missing on this computer, and kGraf did not or could not download them.

**Likely cause:** Downloading was not allowed, or the package server could not be reached.

**What to do:** Install them yourself, or allow downloads with `--fetch-deps` or `kgraf deps allow`.

## kgraf-ingest

### KG-1101 File Too Large

**Meaning:** kGraf skipped a document that is too large. The limit is 64 MiB, or 2 MiB for plain-text and source files. No setting changes it.

**Likely cause:** A large PDF, DOCX or text file, or a log or data dump.

**What to do:** Add the file to `.gitignore`, move it out of the project, or split it into smaller files.

### KG-1102 Unreadable Document

**Meaning:** kGraf could not read a PDF or DOCX file.

**Likely cause:** The file is damaged, encrypted or non-standard, or the reader crashed on it.

**What to do:** Open the file in its own application to check it. Save a clean copy, then retry.

## kgraf-instructions

### KG-1701 Instructions File Unreadable

**Meaning:** kGraf cannot read an instructions file.

**Likely cause:** The file is missing or you may not read it.

**What to do:** Check the path in the message and its permissions.

### KG-1702 Instructions Config Invalid

**Meaning:** kGraf cannot read the content of an instructions file.

**Likely cause:** A syntax error.

**What to do:** Fix the file that the message names.

## kgraf-interpret

### KG-1201 Nothing To Interpret

**Meaning:** The folder given to `--corpus` has no documents or code, and you gave no instruction.

**Likely cause:** The folder is empty or is the wrong one.

**What to do:** Point `-C` at a folder with documents or code, or add `--instruction FILE`.

### KG-1202 No Roadmap Found

**Meaning:** `kgraf plan --from-roadmap` found no roadmap document.

**Likely cause:** The project root and `docs/` have no ROADMAP, TODO, PLAN, MILESTONES, BACKLOG or TASKS file.

**What to do:** Name your roadmap file with `--source FILE`.

## kgraf-mcp

### KG-0801 MCP OAuth Failed

**Meaning:** The OAuth sign-in to a hosted MCP server did not complete.

**Likely cause:** The server or its sign-in service refused, or could not be reached.

**What to do:** Check the server's `url` in `.kgraf/worker.json`. If the server accepts a token, use a header instead (see KG-0825).

### KG-0802 Keychain Unreachable

**Meaning:** kGraf could not reach the system keychain that stores an MCP server's OAuth sign-in.

**Likely cause:** The keychain is locked or missing, or it denied access.

**What to do:** Unlock the keychain, allow kGraf access, then retry.

### KG-0803 OAuth Credentials Corrupt

**Meaning:** kGraf cannot read the saved OAuth sign-in for an MCP server.

**Likely cause:** The keychain entry was edited, or another version wrote it.

**What to do:** Delete the keychain entry under `kgraf-mcp-oauth` for that server. Then use a token header (see KG-0825).

### KG-0804 OAuth URL Unusable

**Meaning:** kGraf cannot use this MCP server URL for OAuth.

**Likely cause:** The URL has no host, or does not start with http or https.

**What to do:** Fix the server's `url` in `.kgraf/worker.json`.

### KG-0805 MCP Tool Registration Failed

**Meaning:** kGraf could not add an MCP tool to its tool list.

**Likely cause:** Two tools have the same name, or the tool's definition was refused.

**What to do:** Remove the duplicate server from `.kgraf/worker.json`, or rename the tool on the server.

### KG-0806 MCP Tool Schema Not An Object

**Meaning:** An MCP tool describes its input with something other than a JSON object schema.

**Likely cause:** The server publishes a broken tool definition.

**What to do:** Update the server, or remove it from `.kgraf/worker.json`.

### KG-0807 MCP Tool Schema Too Large

**Meaning:** An MCP tool's input schema is over the size limit.

**Likely cause:** The server publishes a tool definition that is too large.

**What to do:** Update the server, or remove it from `.kgraf/worker.json`.

### KG-0810 MCP Config Unreadable

**Meaning:** kGraf cannot read the MCP server settings.

**Likely cause:** A syntax error or an unknown field.

**What to do:** Fix `mcp_servers` in the file that the message names (usually `.kgraf/worker.json`).

### KG-0811 MCP Server Name Invalid

**Meaning:** An MCP server name is not allowed.

**Likely cause:** The name is empty, or has characters that a tool name cannot hold.

**What to do:** Rename the server under `mcp_servers` in `.kgraf/worker.json`.

### KG-0812 Duplicate MCP Server

**Meaning:** Two MCP servers have the same name. Upper and lower case count as equal.

**Likely cause:** The same server was added twice.

**What to do:** Remove or rename one entry in `.kgraf/worker.json`.

### KG-0813 MCP Command Empty

**Meaning:** An MCP server has an empty command.

**Likely cause:** A `stdio` server (a local program) has no program to start.

**What to do:** Set `command` for that server in `.kgraf/worker.json`.

### KG-0814 MCP Environment Invalid

**Meaning:** An MCP server has an environment variable that cannot be used.

**Likely cause:** The variable name is empty or contains `=`.

**What to do:** Fix `env` for that server in `.kgraf/worker.json`.

### KG-0815 MCP URL Unusable

**Meaning:** kGraf cannot use an MCP server URL.

**Likely cause:** The URL is malformed, or does not start with http or https.

**What to do:** Fix the server's `url` in `.kgraf/worker.json`.

### KG-0816 MCP Header Invalid

**Meaning:** An MCP server has a header that cannot be sent.

**Likely cause:** The header name has characters that are not allowed.

**What to do:** Fix `headers` for that server in `.kgraf/worker.json`.

### KG-0817 MCP Timeout Zero

**Meaning:** An MCP server has a timeout of zero.

**Likely cause:** The timeout is set to 0.

**What to do:** Set `timeout_ms` to a number above zero in `.kgraf/worker.json`.

### KG-0820 MCP Wrong Transport

**Meaning:** kGraf tried to connect to an MCP server in a way it is not set up for.

**Likely cause:** A local (`stdio`) server was opened as HTTP, or the reverse.

**What to do:** Fix the server's `type` in `.kgraf/worker.json`.

### KG-0821 MCP Header Not Sendable

**Meaning:** A header set for an MCP server cannot be sent.

**Likely cause:** The header value has control characters, such as a line break.

**What to do:** Fix the header, or the environment variable it reads.

### KG-0822 MCP Connection Setup Failed

**Meaning:** kGraf could not start the connection to an MCP server.

**Likely cause:** The program is missing, or the HTTP client could not be built.

**What to do:** Check the server's `command` or `url` in `.kgraf/worker.json`.

### KG-0823 MCP Connect Failed

**Meaning:** kGraf could not connect to an MCP server.

**Likely cause:** The server is down, the program exited, or the first exchange failed.

**What to do:** Start the server, or check its `command` or `url` in `.kgraf/worker.json`.

### KG-0824 MCP Server Failed

**Meaning:** An MCP server failed after it connected.

**Likely cause:** The server crashed or closed the connection.

**What to do:** Check the server's own log, then start the run again.

### KG-0825 MCP Authorization Required

**Meaning:** An MCP server requires sign-in.

**Likely cause:** The server answered 401 (not authorized) and kGraf has no valid saved sign-in.

**What to do:** kGraf has no command or screen for sign-in. If the server accepts a token, set `"oauth": false` and add an `Authorization` header read from an environment variable in `.kgraf/worker.json`.

### KG-0826 MCP Header Variable Unusable

**Meaning:** A header reads an environment variable that is not set or cannot be used.

**Likely cause:** kGraf did not get the variable that the header names.

**What to do:** Set the variable, then start kGraf again.

### KG-0827 MCP HTTP Status

**Meaning:** An MCP server answered with an HTTP error status.

**Likely cause:** The URL is wrong, or the server rejected the request.

**What to do:** Check the server's `url` and its log.

### KG-0828 MCP Session Expired

**Meaning:** An MCP server ended the session.

**Likely cause:** The server restarted, or dropped the session id.

**What to do:** Retry. kGraf starts a new session when it reconnects.

### KG-0829 MCP Protocol Version Unsupported

**Meaning:** An MCP server uses a protocol version that kGraf does not accept.

**Likely cause:** The server is much older or newer than your kGraf.

**What to do:** Update the server or kGraf.

### KG-0830 MCP Server Error

**Meaning:** An MCP server returned a protocol error.

**Likely cause:** The server refused the request or failed inside.

**What to do:** Read the message and check the server's log.

### KG-0831 MCP HTTP Transport Failed

**Meaning:** The HTTP connection to an MCP server failed.

**Likely cause:** The connection dropped, or the server sent broken data.

**What to do:** Retry. Check the network path to the server.

## kgraf-orchestrator

### KG-0401 No Routes Configured

**Meaning:** A run was started with no route.

**Likely cause:** You did not give `--route route:model`.

**What to do:** Give at least one `--route route:model`.

### KG-0402 Run Already Exists

**Meaning:** A run with this id already exists, so it cannot start as new.

**Likely cause:** You reused the id, often by repeating a command instead of using `--resume`.

**What to do:** Use `--resume RUN` to continue it, or give a new id with `--run`.

### KG-0403 Spend Not Recorded

**Meaning:** kGraf could not record what a model call spent, so the orchestrator stopped that step. kGraf sets no spend limit.

**Likely cause:** The call that reads your instruction returned no ledger entry, so its spend is unknown.

**What to do:** Run `kgraf ledger verify` and check that the route records its calls. If the error returns, run `kgraf diag export` and share the copy.

### KG-0404 Duplicate Route

**Meaning:** One run lists the same route twice.

**Likely cause:** You gave one `route:model` pair twice.

**What to do:** Remove the extra `--route`.

### KG-0405 Run Busy

**Meaning:** Another process is running this run, so kGraf did not run it twice.

**Likely cause:** A second kGraf process, or a crashed one whose claim has not yet expired.

**What to do:** Stop the other process, or wait until the time shown in the message.

### KG-0406 Run Store Failed

**Meaning:** kGraf could not read or write the run's saved state.

**Likely cause:** A full disk, a permission problem or a damaged record.

**What to do:** Check your free disk space and the project's `.kgraf/` folder.

### KG-0407 No Run Record

**Meaning:** There is no saved record for this run id.

**Likely cause:** The id is wrong, or the saved files were removed.

**What to do:** Check the run id.

### KG-0408 Run Already Completed

**Meaning:** The run has finished, so there is nothing to resume.

**Likely cause:** You used `--resume` on a finished run.

**What to do:** Start a new run without `--resume`.

### KG-0409 Decomposition Failed

**Meaning:** kGraf could not turn the instruction into a plan.

**Likely cause:** The model's plan was not valid, or the call failed.

**What to do:** Read the message, then retry or reword the instruction.

### KG-0410 Trace Write Failed

**Meaning:** kGraf could not write the run's trace (its log of events).

**Likely cause:** A full disk or a permission problem.

**What to do:** Check your free disk space and the permissions of `.kgraf/runs/`.

### KG-0411 Orchestrator Graph Error

**Meaning:** A graph step failed during the run.

**Likely cause:** The index is missing, out of date or locked.

**What to do:** Run `kgraf index`, then retry.

### KG-0412 Orchestrator Ledger Error

**Meaning:** kGraf could not read or write the ledger during the run.

**Likely cause:** The ledger file is locked, damaged or on a full disk.

**What to do:** Run `kgraf ledger verify` and check your free disk space.

### KG-0413 Worker Message Write Failed

**Meaning:** kGraf could not write a message from one worker to another.

**Likely cause:** A full disk or a permission problem.

**What to do:** Check your free disk space and the permissions of `.kgraf/`.

### KG-0414 Interface Contracts Failed

**Meaning:** kGraf could not make or save the run's interface contracts (checks between parts of the plan).

**Likely cause:** A model call or a file write failed.

**What to do:** Read the message and retry, or run without `--contract-checks`.

### KG-0415 Interpretation Failed

**Meaning:** kGraf could not read your instruction or project documents.

**Likely cause:** An unreadable document, or a failed model call.

**What to do:** Read the message and fix the file it names.

### KG-0416 Templates Or Demand Records Failed

**Meaning:** kGraf could not read or write workflow templates, or the records behind `kgraf demand`.

**Likely cause:** A damaged file or a full disk.

**What to do:** Check the file in the message, `.kgraf/` and your free disk space.

### KG-0417 Demand Record Write Failed

**Meaning:** A run failed, and kGraf could not save its `kgraf demand` record either.

**Likely cause:** A full disk or a permission problem, on top of the first error.

**What to do:** Fix the first error in the message, then check the disk.

### KG-0418 Run Build Failed

**Meaning:** kGraf could not set up the run.

**Likely cause:** A setup step failed. The message says which.

**What to do:** Read the message and fix the cause it names.

### KG-0419 Orchestrator Credential Missing

**Meaning:** A route has no credential when the run is set up.

**Likely cause:** The API key variable is not set where kGraf runs.

**What to do:** Set the variable that the message names.

### KG-0420 Orchestrator Invariant Violated

**Meaning:** An internal check failed.

**Likely cause:** A defect in kGraf.

**What to do:** Run `kgraf diag export` and share the copy.

### KG-0421 Plan Review Without A Reviewer

**Meaning:** Plan review is on, but nobody can approve the plan.

**Likely cause:** A scheduled or command-line run with plan review on.

**What to do:** Start the run from the app's orchestrator box, drop `--plan-review`, or add `--approve-plan`.

### KG-0422 Reopen Refused

**Meaning:** kGraf refused to reopen a run while its work was being landed (merged into your branch). Nothing changed.

**Likely cause:** A land of that run is in progress.

**What to do:** Wait for the land to finish, then reopen.

### KG-0423 Edit Changes Nothing

**Meaning:** Your edit changed no line of the instruction, so nothing was sent.

**Likely cause:** The edit was empty or the same as before.

**What to do:** Change the instruction, then send it.

## kgraf-provider

### KG-0301 Missing Credential

**Meaning:** A route has no API key or other credential.

**Likely cause:** The environment variable for the key (`KGRAF_<ROUTE>_API_KEY`) is not set.

**What to do:** Set the variable that the message names, or remove the route.

### KG-0302 Provider HTTP Error

**Meaning:** A provider returned an HTTP error, or model output that kGraf could not read.

**Likely cause:** A wrong or expired API key, a bad request, a provider outage, or a broken model reply.

**What to do:** Read the message and check your API key. Retry if the provider reports an outage.

### KG-0303 Rate Limited

**Meaning:** The provider, or kGraf's own rate limit, refused a call.

**Likely cause:** Too many calls in too short a time.

**What to do:** Wait and retry. If the provider allows more calls, raise the limit with `--rate-limit ROUTE=RPM`.

### KG-0304 Model Unsupported

**Meaning:** The route cannot serve the model you asked for.

**Likely cause:** A typo in the model name, or the provider retired the model.

**What to do:** Check the model name against the provider's list, then fix `--route` or `--model`.

### KG-0305 Usage Missing

**Meaning:** The provider's reply had no token counts, so kGraf cannot record the call's use in the ledger.

**Likely cause:** The provider changed its API, or your own server sends a non-standard reply.

**What to do:** Make your own server return token counts. For a hosted provider, run `kgraf diag export` and report the problem.

### KG-0306 Turn Not Usable

**Meaning:** The provider ended the reply without a usable answer, for example a refusal or a full context window. The call was billed and recorded.

**Likely cause:** The model refused, or the conversation no longer fits the context window.

**What to do:** Read the stop reason in the message. Shorten or reword the instruction, then retry.

### KG-0307 Model Substituted

**Meaning:** A different model answered than the one you asked for. kGraf does not accept a substitute.

**Likely cause:** The provider sent the call to another model.

**What to do:** Use a route that serves the model you asked for.

### KG-0308 Capability Not Honored

**Meaning:** The provider ignores a feature that you asked for.

**Likely cause:** A setting that the provider does not support.

**What to do:** Remove the setting that the message names, or use another route.

### KG-0309 Request Not Sent

**Meaning:** A request never left this computer.

**Likely cause:** A bad address, a missing proxy or no network.

**What to do:** Check your network and the route's address.

### KG-0310 Provider Transport Failed

**Meaning:** The connection to a provider broke.

**Likely cause:** A lost network, or the server reset the connection.

**What to do:** Retry. kGraf avoids the route for a short time.

### KG-0311 Provider Response Undecodable

**Meaning:** kGraf could not read a provider's reply.

**Likely cause:** The provider changed its API, or your server is non-standard.

**What to do:** Check that your server speaks the API the route expects. Then run `kgraf diag export` and share the copy.

### KG-0312 Stream Truncated

**Meaning:** A streamed reply ended too early.

**Likely cause:** The connection dropped in the middle of the answer.

**What to do:** Retry. kGraf saw only part of the token counts.

### KG-0313 Reasoning Not Off

**Meaning:** A model sent reasoning (thinking) text although you turned reasoning off.

**Likely cause:** The model cannot turn reasoning off.

**What to do:** Use another model, or remove the `off` level from `--reasoning`.

### KG-0314 Usage Not Normalizable

**Meaning:** kGraf could not convert a provider's token counts into its own form.

**Likely cause:** The counts have an unexpected shape.

**What to do:** Run `kgraf diag export` and share the copy.

### KG-0315 Provider Accounting Failed

**Meaning:** kGraf could not record a call in the ledger.

**Likely cause:** The ledger is locked, full or not writable.

**What to do:** Check `.kgraf/ledger.db` and your free disk space.

### KG-0316 Provider Call Cancelled

**Meaning:** A call to a provider was cancelled.

**Likely cause:** The run was stopped.

**What to do:** Nothing, if you stopped it.

### KG-0317 Rate Limit Store Unavailable

**Meaning:** Processes cannot share the saved rate limit counts.

**Likely cause:** The file is locked or not writable.

**What to do:** Read the message. It says if each process now limits calls on its own. Check the file's permissions.

## kgraf-runtime

### KG-1301 Worker Cancelled

**Meaning:** A worker was cancelled before it finished.

**Likely cause:** The run was stopped.

**What to do:** Nothing, if you stopped it. To continue, use `--resume RUN`.

### KG-1302 Worker Has No Reader

**Meaning:** Nothing is left to receive a worker's output.

**Likely cause:** The part of kGraf that started the worker let go of it too early.

**What to do:** If you did not stop the run, run `kgraf diag export` and share the copy.

### KG-1303 Worker Vanished

**Meaning:** A worker ended without a result.

**Likely cause:** The worker crashed or was aborted.

**What to do:** Retry the run. If the error returns, run `kgraf diag export` and share the copy.

### KG-1304 Stream Buffer Overflow

**Meaning:** A model's streamed reply grew past kGraf's buffer. The run failed rather than cut the reply.

**Likely cause:** The model produced far more text than expected.

**What to do:** Retry with a lower `--max-tokens`.

### KG-1310 Worker Brief Invalid

**Meaning:** A worker's brief (its task instructions) is not valid.

**Likely cause:** A field is missing or malformed.

**What to do:** Read the message for the field. For `kgraf worker`, fix the `--brief` file. Otherwise, run `kgraf diag export` and share the copy.

### KG-1311 Worker Prefix Invalid

**Meaning:** A worker's saved prompt prefix (the fixed start of each request) is not valid.

**Likely cause:** The prefix does not match the worker's list of tools.

**What to do:** Retry. kGraf rebuilds the prefix.

### KG-1312 Worker Model Mismatch

**Meaning:** The brief and the prompt prefix name different models.

**Likely cause:** The route changed while kGraf prepared the worker.

**What to do:** Retry the run.

### KG-1313 Worker Tools Not In Prefix

**Meaning:** The tools in the saved prompt prefix differ from the worker's tools.

**Likely cause:** Two different tool lists used one prefix.

**What to do:** Run `kgraf diag export` and share the copy.

### KG-1314 Streaming Unavailable

**Meaning:** kGraf is set to stream replies, but the route cannot stream.

**Likely cause:** The route's adapter has no streaming mode.

**What to do:** Use `--mode complete`, or choose another route.

### KG-1315 Skills In Brief

**Meaning:** A brief tried to turn on skills. Only a worker can do that.

**Likely cause:** A brief was built with a list of skills.

**What to do:** Run `kgraf diag export` and share the copy.

### KG-1316 Skills Do Not Match Prefix

**Meaning:** The worker's skills differ from those in its prompt prefix.

**Likely cause:** A skill was added or removed after kGraf built the prefix.

**What to do:** Retry. kGraf rebuilds the prefix.

### KG-1317 Skill Replay Failed

**Meaning:** kGraf cannot turn on again a skill that the transcript had turned on.

**Likely cause:** The skill was removed or changed since.

**What to do:** Restore the skill as it was, or start a new run.

### KG-1318 Inherited Skill Restrictions Failed

**Meaning:** kGraf cannot apply the skill limits that a worker takes from its parent.

**Likely cause:** A limit names a skill or tool that the new worker does not have.

**What to do:** Run `kgraf diag export` and share the copy.

### KG-1319 Slice Failed

**Meaning:** kGraf could not build a graph slice (the part of the graph given to a worker).

**Likely cause:** The graph is missing or out of date.

**What to do:** Run `kgraf index`, then retry.

### KG-1320 Resume Failed

**Meaning:** kGraf could not resume a worker from its transcript.

**Likely cause:** The transcript is cut off, locked or unreadable.

**What to do:** Start a new run. If the transcript file looks complete, run `kgraf diag export` and share the copy.

### KG-1321 Resume Mismatch

**Meaning:** The model, tools or prefix differ from those in the transcript, so kGraf did not resume.

**Likely cause:** A setting changed since the transcript was written.

**What to do:** Resume with the same settings, or start a new run.

### KG-1322 Resume From Before Rename

**Meaning:** kGraf cannot resume a transcript written under its former name, Haustoria.

**Likely cause:** The saved fingerprint of the worker's prompt includes the old name.

**What to do:** Start a new run.

### KG-1323 Slice Task Failed

**Meaning:** kGraf failed while it wrote out a worker's graph slices.

**Likely cause:** That step crashed or was cancelled.

**What to do:** Retry. If the error returns, run `kgraf diag export` and share the copy.

### KG-1324 Spawn Injection Failed

**Meaning:** kGraf could not pass extra input to a new worker.

**Likely cause:** The input channel is closed.

**What to do:** Retry the run.

### KG-1325 Pinned Context Too Large

**Meaning:** The fixed text a worker must keep in view fills the model's context window.

**Likely cause:** A long instruction, prefix or graph slices on a model with a small window.

**What to do:** Shorten the instruction, or use a model with a larger window and set `--window`.

## kgraf-sandbox

### KG-0601 Workspace Busy

**Meaning:** A worktree is in use, so kGraf cannot reopen or remove it now.

**Likely cause:** Another process is still working in it.

**What to do:** Wait for that process to end, or stop it, then retry.

### KG-0602 Isolation Unavailable

**Meaning:** kGraf could not set up the sandbox, so it did not run the command.

**Likely cause:** The system lacks a feature, is not supported, or you lack a permission.

**What to do:** Read the message for the missing feature, and use a system that has it. kGraf does not run commands without the sandbox.

### KG-0603 Git Failed

**Meaning:** A `git` command failed, or git is not installed.

**Likely cause:** git is not on your PATH, the folder is not a git repository, or the repository is in an unexpected state.

**What to do:** Install or update git. Run the command in the message yourself to see git's error.

### KG-0604 Workspace Name Invalid

**Meaning:** A workspace (worktree) name has characters that are not allowed.

**Likely cause:** A name with spaces or symbols.

**What to do:** Use only ASCII letters, digits, `-`, `_` or `.`.

### KG-0605 Workspace Name Unportable

**Meaning:** A workspace name cannot be a folder name on every operating system.

**Likely cause:** A reserved name, or a dot or space at the end.

**What to do:** Choose another name.

### KG-0606 Unsafe Workspace Base Directory

**Meaning:** The folder that holds workspaces is not safe to use.

**Likely cause:** It is a link, or other users can write to it, or it may hold your own files.

**What to do:** Make `.kgraf/` a normal folder that only you can write to.

### KG-0607 Workspace Already Exists

**Meaning:** A workspace with this name already exists.

**Likely cause:** The name was used before.

**What to do:** Choose another name, or run `kgraf clean NAME` to remove the old one.

### KG-0608 Workspace Lock Unreadable

**Meaning:** kGraf cannot tell who holds the lock on a workspace, so it changed nothing.

**Likely cause:** A damaged lock.

**What to do:** Check that no process uses the workspace, then run `kgraf clean NAME`.

### KG-0609 Workspace Missing After Create

**Meaning:** Git reported success, but the workspace folder is not there.

**Likely cause:** Something removed the folder at once, or the disk failed.

**What to do:** Check the disk, then retry.

### KG-0610 Workspace Removal Incomplete

**Meaning:** A workspace is still there after kGraf tried to remove it.

**Likely cause:** A process holds a file in it.

**What to do:** Close that process, then run `kgraf clean NAME`.

### KG-0611 Workspace Gitlink Altered

**Meaning:** The `.git` file that links a workspace to the repository was changed.

**Likely cause:** Something outside kGraf edited the workspace.

**What to do:** Save any work you need from it, then run `kgraf clean NAME`.

### KG-0612 Workspace Not Reopenable

**Meaning:** kGraf cannot reopen a workspace, and changed nothing.

**Likely cause:** It is gone, or its git state is not what kGraf recorded.

**What to do:** Read the reason in the message, then start the run again.

### KG-0613 Workspace Already Merged

**Meaning:** This workspace's work was already merged, so kGraf removed it and did not reopen it.

**Likely cause:** The process stopped after the merge.

**What to do:** Nothing. Start a new run for more work.

### KG-0614 Workspace Guard Poisoned

**Meaning:** An internal lock on a workspace became unusable after a crash.

**Likely cause:** A defect in kGraf.

**What to do:** Restart kGraf, then run `kgraf diag export` and share the copy.

### KG-0615 Repository Lock Failed

**Meaning:** kGraf could not lock the repository.

**Likely cause:** A file system without file locks, or a permission problem.

**What to do:** Check the permissions of the repository's `.kgraf/` folder, and use a local disk.

### KG-0616 Repository Lock Timed Out

**Meaning:** A lock did not become free in time.

**Likely cause:** Another process holds it.

**What to do:** Wait for the other process, or stop it, then retry.

### KG-0617 Command Run Failed

**Meaning:** A helper program did not finish in time, or could not be run.

**Likely cause:** The program is stuck, missing or cannot start.

**What to do:** Read the message, check that the program it names runs in your shell, then retry.

### KG-0618 Workspace I/O Failed

**Meaning:** A file operation on a workspace failed.

**Likely cause:** A permission problem or a full disk.

**What to do:** Check the path in the message and your free disk space.

### KG-0619 Sandbox Policy Not Enforceable

**Meaning:** The sandbox on this system cannot enforce one of its rules, so the command did not run.

**Likely cause:** The system lacks a needed protection.

**What to do:** Read the message for the rule, and use a system that can enforce it.

### KG-0620 Sandbox Policy Invalid

**Meaning:** The sandbox rules are not valid, so the command did not run.

**Likely cause:** No folder to write in, or a folder path that is not absolute or does not exist.

**What to do:** Check that the folders in the message exist, then retry.

### KG-0621 Sandbox Launcher Missing

**Meaning:** The system's sandbox program is missing.

**Likely cause:** On macOS, `/usr/bin/sandbox-exec` is gone.

**What to do:** Repair macOS to restore it. kGraf does not run commands without the sandbox.

### KG-0622 Partial Isolation Not Accepted

**Meaning:** The sandbox here can enforce only some rules, so the command did not run.

**Likely cause:** Windows without sandbox setup, or a Linux system that lacks a protection.

**What to do:** On Windows, run `kgraf sandbox setup`. On Linux, read the missing protection in the message and use a system that has it.

### KG-0623 Sandbox Child Setup Failed

**Meaning:** Sandbox setup failed, so the command did not run.

**Likely cause:** The system refused a call while it set up the new process.

**What to do:** Read the reason in the message and fix it.

### KG-0624 Sandbox Platform Setup Failed

**Meaning:** A system call that builds the sandbox failed.

**Likely cause:** The system refused to create part of the sandbox.

**What to do:** Read the step in the message. On Windows, run `kgraf sandbox status`.

### KG-0625 Worktree Hold Timed Out

**Meaning:** kGraf waited too long to use a worktree.

**Likely cause:** Another action, such as remove, reopen or pause, was using it.

**What to do:** Retry after that action ends.

### KG-0626 Sandbox Spawn Failed

**Meaning:** The command could not start inside the sandbox.

**Likely cause:** The program is missing or not executable.

**What to do:** Check that the program is installed and executable.

### KG-0627 Sandbox I/O Failed

**Meaning:** A file operation failed while kGraf ran a command in the sandbox.

**Likely cause:** A permission problem or a full disk.

**What to do:** Check the path in the message and your free disk space.

## kgraf-schedule

### KG-0701 Invalid Time Zone

**Meaning:** A schedule names a time zone that does not exist.

**Likely cause:** A typo, or an offset (`+05:00`) instead of a zone name.

**What to do:** Pass a zone name to `--zone`, for example `America/New_York`.

### KG-0702 Stale Claim

**Meaning:** Another process already took this scheduled run, or the right to run it expired.

**Likely cause:** Two processes tried to start the same run, or one waited too long.

**What to do:** Usually nothing: the run started elsewhere or is retried at the next check. See `kgraf schedule list`.

## kgraf-session

### KG-1801 Transcript Store Failed

**Meaning:** kGraf could not save or load transcripts.

**Likely cause:** A disk or file lock problem. The message gives the cause.

**What to do:** Check your free disk space. If the error returns, run `kgraf diag export` and share the copy.

### KG-1802 Unknown Skill

**Meaning:** No skill has this name.

**Likely cause:** A typo, or the skill was removed.

**What to do:** Check the name with `kgraf instructions show`.

### KG-1803 Duplicate Skill

**Meaning:** A skill name appears twice.

**Likely cause:** Two skill folders use one name.

**What to do:** Rename one skill, then run `kgraf instructions scan`.

### KG-1804 Skill Not Model-Invocable

**Meaning:** The model is not allowed to start this skill.

**Likely cause:** The skill sets `disable-model-invocation`.

**What to do:** To let the model use it, remove that line from its `SKILL.md`, then run `kgraf instructions scan`.

### KG-1805 Skill Not User-Invocable

**Meaning:** A user is not allowed to start this skill.

**Likely cause:** The skill sets `user-invocable: false`.

**What to do:** Let the model start it.

### KG-1806 Skill Allowed-Tools Unreadable

**Meaning:** kGraf cannot read an entry in a skill's `allowed-tools` list.

**Likely cause:** A malformed entry.

**What to do:** Fix `allowed-tools` in the skill's `SKILL.md`.

### KG-1807 Skill Allowed-Tools Unknown

**Meaning:** A skill lists tools that this worker does not have.

**Likely cause:** The skill was written for another set of tools.

**What to do:** Fix `allowed-tools` in the skill's `SKILL.md`, using the tool names in the message.

### KG-1808 Tool Refused By Skill

**Meaning:** The active skill does not allow this tool call.

**Likely cause:** The model called a tool that the skill's `allowed-tools` leaves out.

**What to do:** Nothing, to keep the limit. Otherwise add the tool to `allowed-tools` in `SKILL.md`.

### KG-1809 Skill Inventory Unreadable

**Meaning:** kGraf cannot read the list of skills.

**Likely cause:** A skills folder is missing or unreadable.

**What to do:** Check the folder in the message, then run `kgraf instructions scan`.

### KG-1810 No Skill Policy

**Meaning:** kGraf cannot turn on a skill because the worker has no rules for skills.

**Likely cause:** A defect in kGraf.

**What to do:** Run `kgraf diag export` and share the copy.

### KG-1811 Skill Version Changed

**Meaning:** A skill changed after the transcript turned it on.

**Likely cause:** The skill file was edited.

**What to do:** Restore the old version, or start a new run.

### KG-1812 Skill Version Unrecorded

**Meaning:** The transcript does not say which version of a skill it used.

**Likely cause:** An older kGraf wrote the transcript.

**What to do:** Start a new run.

### KG-1813 Session Tool Failed

**Meaning:** A tool failed during a worker's work.

**Likely cause:** The message gives the cause.

**What to do:** Read the cause in the message and fix it.

### KG-1814 Transcript Torn Line

**Meaning:** The last line of a transcript is cut off.

**Likely cause:** A crash stopped a write.

**What to do:** Delete the cut-off last line of the file in the message, then resume. Or start a new run.

### KG-1815 Transcript Corrupt Line

**Meaning:** A line in a transcript is damaged.

**Likely cause:** The file was edited or damaged.

**What to do:** Start a new run.

### KG-1816 Transcript I/O Failed

**Meaning:** kGraf could not read or write a transcript.

**Likely cause:** A disk or permission problem.

**What to do:** Check your free disk space and the file's permissions.

### KG-1817 Approval Store Failed

**Meaning:** kGraf could not read or write its saved approvals.

**Likely cause:** A disk, file lock or file format problem.

**What to do:** Check `.kgraf/allow-rules.json` and your free disk space. If the error returns, run `kgraf diag export` and share the copy.

### KG-1818 Transcript Poisoned

**Meaning:** A transcript write failed, and kGraf could not undo it.

**Likely cause:** A disk fault.

**What to do:** Check the disk, then start a new run.

### KG-1819 Transcript Sequence Mismatch

**Meaning:** A transcript entry has the wrong sequence number.

**Likely cause:** The file was edited or merged.

**What to do:** Start a new run.

### KG-1820 Transcript Not UTF-8

**Meaning:** A transcript has bytes that are not UTF-8 text.

**Likely cause:** The file was damaged.

**What to do:** Start a new run.

### KG-1821 Transcript Locked

**Meaning:** A transcript is already open for writing.

**Likely cause:** Two runs use one transcript.

**What to do:** Stop the other run.

### KG-1822 Transcript Partial Write

**Meaning:** Only part of a transcript entry was written, and kGraf undid it.

**Likely cause:** A full disk or an interrupted write.

**What to do:** Free disk space, then retry.

## kgraf-shell

### KG-0901 No Adapter

**Meaning:** The desktop app found no graphics device it can draw with.

**Likely cause:** This computer has no suitable graphics driver.

**What to do:** Run `kgraf-app --probe` to list what the app sees. Then update or install a graphics driver.

### KG-0902 Settings File Invalid

**Meaning:** kGraf cannot read the settings file.

**Likely cause:** A hand edit broke its syntax, or another kGraf version wrote it.

**What to do:** Fix or delete `settings.toml`. The app creates a new one with default values.

### KG-0903 Compaction Point Out Of Range

**Meaning:** The compaction point (when a long conversation is shortened) is out of range.

**Likely cause:** The settings file was edited by hand.

**What to do:** Set `compaction_percent` in `settings.toml` to a value in the range that the message gives.

### KG-0904 Cap Out Of Range

**Meaning:** A limit in the settings is out of range.

**Likely cause:** The settings file was edited by hand.

**What to do:** Set the value that the message names in `settings.toml`, inside the range it gives.

### KG-0905 Icon Invalid

**Meaning:** kGraf cannot read the app's icon image.

**Likely cause:** The installed app is damaged.

**What to do:** Reinstall kGraf.

### KG-0906 Tray Icon Failed

**Meaning:** The app could not create its tray icon.

**Likely cause:** Your desktop has no tray, or refused the icon.

**What to do:** Start `kgraf-app --no-tray`.

### KG-0907 Window Failed To Start

**Meaning:** The window or the graph drawing failed to start.

**Likely cause:** A missing or broken graphics driver.

**What to do:** Update the driver. On Linux or Windows you can also start `kgraf-app --force-software`.

### KG-0908 State Migration Failed

**Meaning:** kGraf could not move the project's saved state from `.haustoria` (its old name) to `.kgraf`.

**Likely cause:** Both folders exist.

**What to do:** Remove or merge one of the two folders by hand.

### KG-0909 Settings File I/O Failed

**Meaning:** kGraf could not read or write the settings file.

**Likely cause:** A permission problem or a full disk.

**What to do:** Fix the permissions of `settings.toml` and its folder, or free disk space.

### KG-0910 In-App Notice

**Meaning:** A line at the top of the desktop app's graph view reported a failure, such as a failed save or a refused credential.

**Likely cause:** The line's text gives the cause.

**What to do:** Read the message and fix the cause it names.

### KG-0911 Failure Card

**Meaning:** A failure card appeared for a project: a run, a gate (check command) or a scheduled run failed, or a folder is missing.

**Likely cause:** The card's text gives the cause.

**What to do:** Open the card, then fix the cause or dismiss the card.

### KG-0912 Settings Not Saved

**Meaning:** The app could not save your settings. The settings window shows the error.

**Likely cause:** A permission problem or a full disk in kGraf's settings folder.

**What to do:** Fix permissions or free disk space. The app saves again at your next change.

### KG-0913 Schedule Error

**Meaning:** The schedule panel shows an error instead of your schedules.

**Likely cause:** kGraf could not read the saved schedules, or another process took a run.

**What to do:** Read the message. The scheduler retries by itself.

### KG-0914 Update Failed

**Meaning:** The update check or download failed. The bell icon shows it.

**Likely cause:** No network, or the download could not be verified.

**What to do:** Check your network and retry later. The app keeps working.

### KG-0915 Orchestrator Box Error

**Meaning:** The orchestrator box (where you type to the app) showed an error: a command or run failed to start, or a background read failed.

**Likely cause:** The line's text gives the cause.

**What to do:** Read the message, fix the cause, then send the command again.

## kgraf-tls

### KG-2101 TLS Provider Not Post-Quantum

**Meaning:** kGraf's encryption library does not offer `X25519MLKEM768` (a key exchange safe from quantum computers) first. kGraf made no network client.

**Likely cause:** The build uses another library, or another order of key exchanges.

**What to do:** Use an unchanged build: `cargo build --locked --release`. If the error returns, run `kgraf diag export` and share the copy.

### KG-2102 TLS Group Not Approved

**Meaning:** The encryption library offers a key exchange that kGraf does not allow. kGraf made no network client.

**Likely cause:** The library still offers `secp256r1` or another group.

**What to do:** Use an unchanged build: `cargo build --locked --release`. If the error returns, run `kgraf diag export` and share the copy.

### KG-2103 TLS 1.2 Suite Enabled

**Meaning:** The encryption library includes an old TLS 1.2 cipher. kGraf made no network client.

**Likely cause:** The library uses its own defaults instead of kGraf's settings.

**What to do:** Use an unchanged build: `cargo build --locked --release`. If the error returns, run `kgraf diag export` and share the copy.

### KG-2104 TLS Cipher Suite Not Approved

**Meaning:** The encryption library does not offer `TLS13_AES_256_GCM_SHA384` first. kGraf made no network client.

**Likely cause:** The list of ciphers changed.

**What to do:** Use an unchanged build: `cargo build --locked --release`. If the error returns, run `kgraf diag export` and share the copy.

### KG-2105 TLS Configuration Refused

**Meaning:** The TLS library refused kGraf's encryption settings.

**Likely cause:** The library has no cipher for TLS 1.3.

**What to do:** Run `kgraf diag export` and share the copy.

### KG-2106 Platform Certificate Verifier Unavailable

**Meaning:** kGraf could not use the system's certificate checker for an MCP connection.

**Likely cause:** The system's list of trusted certificates could not be read.

**What to do:** Check the system's certificate store, restart, and retry.

### KG-2111 TLS Host Not Resolved

**Meaning:** At the start of a run, kGraf could not find a route's host name. The run went on.

**Likely cause:** No network, a DNS failure or a mistyped address.

**What to do:** Check your network and the route's address.

### KG-2112 TLS Host Refused Connection

**Meaning:** At the start of a run, a route's host refused the test connection. The run went on.

**Likely cause:** The host is down, or a firewall blocks it.

**What to do:** Check your network and firewall.

### KG-2113 TLS Handshake Timed Out

**Meaning:** At the start of a run, a route's host did not finish the TLS greeting in time. The run went on.

**Likely cause:** A slow or unreachable host.

**What to do:** Nothing. Start the run again to test again.

### KG-2114 Server Lacks TLS 1.3

**Meaning:** A route's server cannot use TLS 1.3. kGraf connects only with TLS 1.3.

**Likely cause:** An old server, or a proxy that uses TLS 1.2.

**What to do:** Use another route, or ask the server's operator to enable TLS 1.3.

### KG-2115 No Common TLS Profile

**Meaning:** A route's server accepts none of the ciphers or key exchanges that kGraf offers.

**Likely cause:** The server lacks AES-256-GCM, or has only key exchanges kGraf does not allow.

**What to do:** Use another route, or ask the server's operator to enable `TLS13_AES_256_GCM_SHA384`.

### KG-2116 TLS Handshake Failed

**Meaning:** The TLS greeting with a route's host failed for another reason.

**Likely cause:** A bad certificate, or the connection closed early.

**What to do:** Read the message, then check the route's address and your system clock.

### KG-2117 TLS Check Not Built

**Meaning:** kGraf could not prepare its TLS test at the start of a run.

**Likely cause:** One of the problems in KG-2101 to KG-2106.

**What to do:** Run `kgraf diag export` and share the copy.

## kgraf-tools

### KG-1401 Tool Access Refused

**Meaning:** A tool call was refused the access it asked for.

**Likely cause:** The call asked for a path outside the project folder, or for a hard-linked file.

**What to do:** Ask for a file inside the project folder. The sandbox allows no other paths.

### KG-1402 Tool Timed Out

**Meaning:** A tool call did not finish within its time limit.

**Likely cause:** A slow or stuck command, or a limit too low for the task.

**What to do:** Retry. For a slow shell command, raise `--shell-timeout` or `shell_timeout_secs` in `.kgraf/worker.json`.

### KG-1403 Tool Input Invalid

**Meaning:** A tool call had input that the tool cannot use.

**Likely cause:** The model sent a wrong argument.

**What to do:** Usually nothing: the model retries. If it keeps failing, reword the instruction.

### KG-1404 Tool Cancelled

**Meaning:** A tool call was cancelled.

**Likely cause:** The run was stopped.

**What to do:** Nothing, if you stopped it.

### KG-1405 Unknown Tool

**Meaning:** The model named a tool that does not exist.

**Likely cause:** A wrong tool name.

**What to do:** Nothing. kGraf tells the model, and it retries.

### KG-1406 Tool Not Discovered

**Meaning:** The model used a tool before it looked the tool up.

**Likely cause:** Calls in the wrong order.

**What to do:** Nothing. kGraf tells the model to look it up first.

### KG-1407 Tool Failed

**Meaning:** A tool failed while it ran.

**Likely cause:** The reason is in the message.

**What to do:** Read the reason and fix it.

## Catch-all codes

Likely cause for every code below: Read the message. What to do: Run `kgraf diag export` and share the copy. The message names what failed.

| Code | Name | Meaning |
|---|---|---|
| KG-0199 | Core (Other) | An error in kgraf-core (cost, token counts, price list sync) that has no code of its own. |
| KG-0299 | Graph (Other) | An error in kgraf-graph (layout, ranking, version history, facts) that has no code of its own. |
| KG-0399 | Provider (Other) | An error in kgraf-provider (network, reading replies, billing, cancel) that has no code of its own. |
| KG-0499 | Orchestrator (Other) | An error in kgraf-orchestrator (planning, contracts, steering, compaction) that has no code of its own. |
| KG-0599 | Host (Other) | An error in kgraf-host (the code that drives a run for the app and command line) that has no code of its own. |
| KG-0699 | Sandbox (Other) | An error in kgraf-sandbox (worktrees and the sandbox) that has no code of its own. |
| KG-0799 | Schedule (Other) | An error in kgraf-schedule that has no code of its own. |
| KG-0899 | MCP (Other) | An error in kgraf-mcp (connecting, settings, tool setup) that has no code of its own. |
| KG-0999 | Shell (Other) | An error in kgraf-shell (window, tray icon, project state) that has no code of its own. |
| KG-1099 | CLI (Other) | An error in the `kgraf` command line that has no code of its own. |
| KG-1199 | Ingest (Other) | An error in kgraf-ingest (reading documents) that has no code of its own. |
| KG-1299 | Interpret (Other) | An error in kgraf-interpret (reading documents, plans, model calls) that has no code of its own. |
| KG-1399 | Runtime (Other) | An error in kgraf-runtime (the worker's work cycle, briefs, events) that has no code of its own. |
| KG-1499 | Tools (Other) | An error in kgraf-tools (tool list, access, approvals) that has no code of its own. |
| KG-1599 | Decide (Other) | An error in kgraf-decide (deciders) that has no code of its own. |
| KG-1699 | Fleet (Other) | An error in kgraf-fleet (the list of providers) that has no code of its own. |
| KG-1799 | Instructions (Other) | An error in kgraf-instructions (reading skills and instruction files) that has no code of its own. |
| KG-1899 | Session (Other) | An error in kgraf-session (skills, approvals, transcripts) that has no code of its own. |
| KG-1999 | Galaxy (Other) | An error in kgraf-galaxy (drawing the graph view) that has no code of its own. |
| KG-2099 | Capacity (Other) | An error in kgraf-capacity (limits of this computer) that has no code of its own. |
| KG-2199 | TLS (Other) | An error in kgraf-tls (encrypted connections) that has no code of its own. |
| KG-9999 | Diag (Other) | An error in kgraf-diag (the diagnostics file) that has no code of its own. |
