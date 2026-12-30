//! The error glossary: the single source of truth for every
//! `KG-nnnn` code. `docs/ERRORS.md` is *generated* from [`GLOSSARY`] by
//! `src/bin/gen_errors_doc.rs`; `tests/errors_doc.rs` fails the build if the
//! committed doc and the table have drifted, so the two can never quietly
//! diverge.
//!
//! **Numbering.** Each crate with a `thiserror` type owns a hundred-block
//! (`KG-01xx` is `kgraf-core`, `KG-02xx` is `kgraf-graph`, and so on, see the
//! `crate_name` field for the mapping used here). `KG-xx99` in every block is
//! that crate's catch-all: everything the block does not name a specific code
//! for still gets a code, just not its own glossary entry.
//! `KG-0000` is the one code outside any block, used only when a caller cannot
//! even identify the owning crate.
//!
//! **Coverage.** This starts with the error variants a user is most likely to
//! hit directly (a missing credential, a bad path, a busy workspace, a refused
//! cap) across every crate that has an `error.rs` today, plus a catch-all for
//! the rest of that crate's variants and for crates instrumented later. A
//! variant not yet given its own code still reaches the file, under its
//! crate's catch-all; promoting it to a named code is additive and never
//! breaks a caller (see `crate_name` doc comment on why the block, not the
//! individual code, is the thing crates commit to).

/// One glossary entry. Every field is `&'static str` (no allocation, no
/// `Display` formatting): the point of a glossary is a fixed vocabulary, not
/// live text, so a caller can always find a code in this table with `==`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorSpec {
    pub code: &'static str,
    pub name: &'static str,
    /// The crate this code belongs to, for the doc's grouping and for the
    /// per-crate catch-all lookup (`catch_all_for`).
    pub crate_name: &'static str,
    pub meaning: &'static str,
    pub likely_cause: &'static str,
    pub action: &'static str,
}

/// The catch-all code for `crate_name`, or [`UNKNOWN`] when the crate has none
/// registered yet (a crate this instrumentation has not reached). Every
/// production call site should be able to do at least this well: name its own
/// crate, even where mapping the specific error variant is not yet worth the
/// entry.
pub fn catch_all_for(crate_name: &str) -> &'static ErrorSpec {
    GLOSSARY
        .iter()
        .find(|e| e.crate_name == crate_name && e.code.ends_with("99"))
        .unwrap_or(&UNKNOWN)
}

pub const UNKNOWN: ErrorSpec = ErrorSpec {
    code: "KG-0000",
    name: "Unclassified",
    crate_name: "unknown",
    meaning: "An error occurred, and kGraf did not record which part it came from.",
    likely_cause: "The error came from code that this list does not cover.",
    action: "Read the message. If the error returns, run `kgraf diag export` and share the copy.",
};

macro_rules! spec {
    ($code:literal, $name:literal, $crate_name:literal, $meaning:literal, $cause:literal, $action:literal) => {
        ErrorSpec {
            code: $code,
            name: $name,
            crate_name: $crate_name,
            meaning: $meaning,
            likely_cause: $cause,
            action: $action,
        }
    };
}

pub const GLOSSARY: &[ErrorSpec] = &[
    UNKNOWN,
    // KG-01xx: kgraf-core (price tables, usage normalization, cost).
    spec!(
        "KG-0101",
        "Price Missing",
        "kgraf-core",
        "kGraf has no price for a model, so it cannot work out what its calls cost. The call still runs and goes into the ledger. Its spend shows as unpriced.",
        "The model is new or renamed and is not in your prices file.",
        "Add the model to the file you pass with `--prices` (the app reads `.kgraf/prices.json`), or use a listed model."
    ),
    spec!(
        "KG-0199",
        "Core (Other)",
        "kgraf-core",
        "An error in kgraf-core (cost, token counts, price list sync) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-02xx: kgraf-graph (index, query, layout, ranking).
    spec!(
        "KG-0201",
        "Graph IO",
        "kgraf-graph",
        "kGraf could not read the graph database or a source file, or the file is not UTF-8 text.",
        "A file was moved or deleted, or is binary where kGraf expected text.",
        "Run `kgraf index` again. If the error returns, check the permissions and encoding of the file in the message."
    ),
    spec!(
        "KG-0202",
        "Unknown Symbol",
        "kgraf-graph",
        "No item in the graph has this symbol name.",
        "The name is misspelled, or your files changed since the last `kgraf index`.",
        "Check the spelling. Run `kgraf index`, then retry."
    ),
    spec!(
        "KG-0203",
        "Bad Query",
        "kgraf-graph",
        "kGraf could not read a graph query pattern.",
        "A typo, or a kind or relation name that the graph does not use.",
        "Run `kgraf query --help` for the pattern syntax."
    ),
    spec!(
        "KG-0204",
        "Schema Mismatch",
        "kgraf-graph",
        "The graph database has a different layout from the one this kGraf expects.",
        "An older or newer kGraf version built the graph.",
        "Delete `.kgraf/graph.db`, then run `kgraf index`."
    ),
    spec!(
        "KG-0205",
        "No Index",
        "kgraf-graph",
        "A command that reads the graph found no graph file for the project.",
        "The project was never indexed, or you are pointing at another folder.",
        "Run `kgraf index` in the project first."
    ),
    spec!(
        "KG-0206",
        "Ambiguous Symbol",
        "kgraf-graph",
        "More than one item has this symbol name, and none matches it as a full name.",
        "Several files or scopes define the short name.",
        "Retry with a full name from the list in the message."
    ),
    spec!(
        "KG-0207",
        "Stale File",
        "kgraf-graph",
        "A file changed after kGraf indexed it, so the saved line numbers may point to other text.",
        "You edited the file since the last `kgraf index`.",
        "Run `kgraf index`, then retry."
    ),
    spec!(
        "KG-0208",
        "WAL Residue Pending",
        "kgraf-graph",
        "A removed project record may still be on disk, in the database's write-ahead log (a side file of changes).",
        "Another program read the index for the whole retry time, so kGraf could not clear the log.",
        "Close that program, such as a viewer or a stuck process. kGraf clears the log later, at the latest when the index is closed."
    ),
    spec!(
        "KG-0299",
        "Graph (Other)",
        "kgraf-graph",
        "An error in kgraf-graph (layout, ranking, version history, facts) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-03xx: kgraf-provider (adapters, accounting, rate limits).
    spec!(
        "KG-0301",
        "Missing Credential",
        "kgraf-provider",
        "A route has no API key or other credential.",
        "The environment variable for the key (`KGRAF_<ROUTE>_API_KEY`) is not set.",
        "Set the variable that the message names, or remove the route."
    ),
    spec!(
        "KG-0302",
        "Provider HTTP Error",
        "kgraf-provider",
        "A provider returned an HTTP error, or model output that kGraf could not read.",
        "A wrong or expired API key, a bad request, a provider outage, or a broken model reply.",
        "Read the message and check your API key. Retry if the provider reports an outage."
    ),
    spec!(
        "KG-0303",
        "Rate Limited",
        "kgraf-provider",
        "The provider, or kGraf's own rate limit, refused a call.",
        "Too many calls in too short a time.",
        "Wait and retry. If the provider allows more calls, raise the limit with `--rate-limit ROUTE=RPM`."
    ),
    spec!(
        "KG-0304",
        "Model Unsupported",
        "kgraf-provider",
        "The route cannot serve the model you asked for.",
        "A typo in the model name, or the provider retired the model.",
        "Check the model name against the provider's list, then fix `--route` or `--model`."
    ),
    spec!(
        "KG-0305",
        "Usage Missing",
        "kgraf-provider",
        "The provider's reply had no token counts, so kGraf cannot record the call's use in the ledger.",
        "The provider changed its API, or your own server sends a non-standard reply.",
        "Make your own server return token counts. For a hosted provider, run `kgraf diag export` and report the problem."
    ),
    spec!(
        "KG-0306",
        "Turn Not Usable",
        "kgraf-provider",
        "The provider ended the reply without a usable answer, for example a refusal or a full context window. The call was billed and recorded.",
        "The model refused, or the conversation no longer fits the context window.",
        "Read the stop reason in the message. Shorten or reword the instruction, then retry."
    ),
    spec!(
        "KG-0399",
        "Provider (Other)",
        "kgraf-provider",
        "An error in kgraf-provider (network, reading replies, billing, cancel) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-04xx: kgraf-orchestrator (dispatch, contracts, steering, compaction).
    spec!(
        "KG-0401",
        "No Routes Configured",
        "kgraf-orchestrator",
        "A run was started with no route.",
        "You did not give `--route route:model`.",
        "Give at least one `--route route:model`."
    ),
    spec!(
        "KG-0402",
        "Run Already Exists",
        "kgraf-orchestrator",
        "A run with this id already exists, so it cannot start as new.",
        "You reused the id, often by repeating a command instead of using `--resume`.",
        "Use `--resume RUN` to continue it, or give a new id with `--run`."
    ),
    spec!(
        "KG-0403",
        "Spend Not Recorded",
        "kgraf-orchestrator",
        "kGraf could not record what a model call spent, so the orchestrator stopped that step. kGraf sets no spend limit.",
        "The call that reads your instruction returned no ledger entry, so its spend is unknown.",
        "Run `kgraf ledger verify` and check that the route records its calls. If the error returns, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-0499",
        "Orchestrator (Other)",
        "kgraf-orchestrator",
        "An error in kgraf-orchestrator (planning, contracts, steering, compaction) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-05xx: kgraf-host (the shared run driver behind the CLI and the shell).
    spec!(
        "KG-0501",
        "Route Not Ready",
        "kgraf-host",
        "A route is not ready: it has no credential, is not a known route, or its local server does not answer.",
        "Setup is incomplete, or a local server (Ollama, llama.cpp, System One, TEI) is not running.",
        "Run `kgraf providers` and fix what it names. For a local server, start it (for example `ollama serve`), set `KGRAF_<ROUTE>_BASE_URL` to its address (such as `KGRAF_OLLAMA_BASE_URL`), or remove the route."
    ),
    spec!(
        "KG-0502",
        "Run Not Found",
        "kgraf-host",
        "kGraf has no saved record for this run id.",
        "The run id is misspelled, or its saved files were removed.",
        "Check the run id, or start a new run without `--resume`."
    ),
    spec!(
        "KG-0599",
        "Host (Other)",
        "kgraf-host",
        "An error in kgraf-host (the code that drives a run for the app and command line) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-06xx: kgraf-sandbox (worktrees, kernel isolation).
    spec!(
        "KG-0601",
        "Workspace Busy",
        "kgraf-sandbox",
        "A worktree is in use, so kGraf cannot reopen or remove it now.",
        "Another process is still working in it.",
        "Wait for that process to end, or stop it, then retry."
    ),
    spec!(
        "KG-0602",
        "Isolation Unavailable",
        "kgraf-sandbox",
        "kGraf could not set up the sandbox, so it did not run the command.",
        "The system lacks a feature, is not supported, or you lack a permission.",
        "Read the message for the missing feature, and use a system that has it. kGraf does not run commands without the sandbox."
    ),
    spec!(
        "KG-0603",
        "Git Failed",
        "kgraf-sandbox",
        "A `git` command failed, or git is not installed.",
        "git is not on your PATH, the folder is not a git repository, or the repository is in an unexpected state.",
        "Install or update git. Run the command in the message yourself to see git's error."
    ),
    spec!(
        "KG-0699",
        "Sandbox (Other)",
        "kgraf-sandbox",
        "An error in kgraf-sandbox (worktrees and the sandbox) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-07xx: kgraf-schedule.
    spec!(
        "KG-0701",
        "Invalid Time Zone",
        "kgraf-schedule",
        "A schedule names a time zone that does not exist.",
        "A typo, or an offset (`+05:00`) instead of a zone name.",
        "Pass a zone name to `--zone`, for example `America/New_York`."
    ),
    spec!(
        "KG-0702",
        "Stale Claim",
        "kgraf-schedule",
        "Another process already took this scheduled run, or the right to run it expired.",
        "Two processes tried to start the same run, or one waited too long.",
        "Usually nothing: the run started elsewhere or is retried at the next check. See `kgraf schedule list`."
    ),
    spec!(
        "KG-0799",
        "Schedule (Other)",
        "kgraf-schedule",
        "An error in kgraf-schedule that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-08xx: kgraf-mcp.
    spec!(
        "KG-0801",
        "MCP OAuth Failed",
        "kgraf-mcp",
        "The OAuth sign-in to a hosted MCP server did not complete.",
        "The server or its sign-in service refused, or could not be reached.",
        "Check the server's `url` in `.kgraf/worker.json`. If the server accepts a token, use a header instead (see KG-0825)."
    ),
    spec!(
        "KG-0899",
        "MCP (Other)",
        "kgraf-mcp",
        "An error in kgraf-mcp (connecting, settings, tool setup) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-09xx: kgraf-shell.
    spec!(
        "KG-0901",
        "No Adapter",
        "kgraf-shell",
        "The desktop app found no graphics device it can draw with.",
        "This computer has no suitable graphics driver.",
        "Run `kgraf-app --probe` to list what the app sees. Then update or install a graphics driver."
    ),
    spec!(
        "KG-0902",
        "Settings File Invalid",
        "kgraf-shell",
        "kGraf cannot read the settings file.",
        "A hand edit broke its syntax, or another kGraf version wrote it.",
        "Fix or delete `settings.toml`. The app creates a new one with default values."
    ),
    spec!(
        "KG-0999",
        "Shell (Other)",
        "kgraf-shell",
        "An error in kgraf-shell (window, tray icon, project state) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-10xx: kgraf-cli.
    spec!(
        "KG-1099",
        "CLI (Other)",
        "kgraf-cli",
        "An error in the `kgraf` command line that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-11xx: kgraf-ingest.
    spec!(
        "KG-1101",
        "File Too Large",
        "kgraf-ingest",
        "kGraf skipped a document that is too large. The limit is 64 MiB, or 2 MiB for plain-text and source files. No setting changes it.",
        "A large PDF, DOCX or text file, or a log or data dump.",
        "Add the file to `.gitignore`, move it out of the project, or split it into smaller files."
    ),
    spec!(
        "KG-1102",
        "Unreadable Document",
        "kgraf-ingest",
        "kGraf could not read a PDF or DOCX file.",
        "The file is damaged, encrypted or non-standard, or the reader crashed on it.",
        "Open the file in its own application to check it. Save a clean copy, then retry."
    ),
    spec!(
        "KG-1199",
        "Ingest (Other)",
        "kgraf-ingest",
        "An error in kgraf-ingest (reading documents) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-12xx: kgraf-interpret.
    spec!(
        "KG-1201",
        "Nothing To Interpret",
        "kgraf-interpret",
        "The folder given to `--corpus` has no documents or code, and you gave no instruction.",
        "The folder is empty or is the wrong one.",
        "Point `-C` at a folder with documents or code, or add `--instruction FILE`."
    ),
    spec!(
        "KG-1202",
        "No Roadmap Found",
        "kgraf-interpret",
        "`kgraf plan --from-roadmap` found no roadmap document.",
        "The project root and `docs/` have no ROADMAP, TODO, PLAN, MILESTONES, BACKLOG or TASKS file.",
        "Name your roadmap file with `--source FILE`."
    ),
    spec!(
        "KG-1299",
        "Interpret (Other)",
        "kgraf-interpret",
        "An error in kgraf-interpret (reading documents, plans, model calls) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-13xx: kgraf-runtime.
    spec!(
        "KG-1399",
        "Runtime (Other)",
        "kgraf-runtime",
        "An error in kgraf-runtime (the worker's work cycle, briefs, events) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-14xx: kgraf-tools.
    spec!(
        "KG-1401",
        "Tool Access Refused",
        "kgraf-tools",
        "A tool call was refused the access it asked for.",
        "The call asked for a path outside the project folder, or for a hard-linked file.",
        "Ask for a file inside the project folder. The sandbox allows no other paths."
    ),
    spec!(
        "KG-1402",
        "Tool Timed Out",
        "kgraf-tools",
        "A tool call did not finish within its time limit.",
        "A slow or stuck command, or a limit too low for the task.",
        "Retry. For a slow shell command, raise `--shell-timeout` or `shell_timeout_secs` in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-1499",
        "Tools (Other)",
        "kgraf-tools",
        "An error in kgraf-tools (tool list, access, approvals) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-15xx: kgraf-decide.
    spec!(
        "KG-1599",
        "Decide (Other)",
        "kgraf-decide",
        "An error in kgraf-decide (deciders) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-16xx: kgraf-fleet.
    spec!(
        "KG-1699",
        "Fleet (Other)",
        "kgraf-fleet",
        "An error in kgraf-fleet (the list of providers) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-17xx: kgraf-instructions.
    spec!(
        "KG-1799",
        "Instructions (Other)",
        "kgraf-instructions",
        "An error in kgraf-instructions (reading skills and instruction files) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-18xx: kgraf-session.
    spec!(
        "KG-1899",
        "Session (Other)",
        "kgraf-session",
        "An error in kgraf-session (skills, approvals, transcripts) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-19xx: kgraf-galaxy.
    spec!(
        "KG-1901",
        "Scene Too Large",
        "kgraf-galaxy",
        "The graph is too large for the graphics card to draw at once.",
        "A very large repository shown in full detail.",
        "Collapse parts of the graph. On Linux or Windows you can also start `kgraf-app --force-software` to draw on the CPU."
    ),
    spec!(
        "KG-1999",
        "Galaxy (Other)",
        "kgraf-galaxy",
        "An error in kgraf-galaxy (drawing the graph view) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // Per-variant codes added for the remaining error enums and the shell's in-app errors.
    spec!(
        "KG-1902",
        "Invalid Scene",
        "kgraf-galaxy",
        "The graph view received data it cannot draw.",
        "The nodes and links of the graph part do not match.",
        "Reopen the project. If the error returns, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1903",
        "Invalid Render Target",
        "kgraf-galaxy",
        "The drawing area has size zero or is larger than the graphics card allows.",
        "A window resized to nothing, or a very large display.",
        "Resize the window. If the error stays on Linux or Windows, start `kgraf-app --force-software`."
    ),
    spec!(
        "KG-1904",
        "Frame Readback Failed",
        "kgraf-galaxy",
        "kGraf could not copy a drawn frame back from the graphics card.",
        "The graphics card stopped responding or ran out of memory.",
        "Restart the app. If the error returns on Linux or Windows, start `kgraf-app --force-software`."
    ),
    spec!(
        "KG-0802",
        "Keychain Unreachable",
        "kgraf-mcp",
        "kGraf could not reach the system keychain that stores an MCP server's OAuth sign-in.",
        "The keychain is locked or missing, or it denied access.",
        "Unlock the keychain, allow kGraf access, then retry."
    ),
    spec!(
        "KG-0803",
        "OAuth Credentials Corrupt",
        "kgraf-mcp",
        "kGraf cannot read the saved OAuth sign-in for an MCP server.",
        "The keychain entry was edited, or another version wrote it.",
        "Delete the keychain entry under `kgraf-mcp-oauth` for that server. Then use a token header (see KG-0825)."
    ),
    spec!(
        "KG-0804",
        "OAuth URL Unusable",
        "kgraf-mcp",
        "kGraf cannot use this MCP server URL for OAuth.",
        "The URL has no host, or does not start with http or https.",
        "Fix the server's `url` in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0805",
        "MCP Tool Registration Failed",
        "kgraf-mcp",
        "kGraf could not add an MCP tool to its tool list.",
        "Two tools have the same name, or the tool's definition was refused.",
        "Remove the duplicate server from `.kgraf/worker.json`, or rename the tool on the server."
    ),
    spec!(
        "KG-0806",
        "MCP Tool Schema Not An Object",
        "kgraf-mcp",
        "An MCP tool describes its input with something other than a JSON object schema.",
        "The server publishes a broken tool definition.",
        "Update the server, or remove it from `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0807",
        "MCP Tool Schema Too Large",
        "kgraf-mcp",
        "An MCP tool's input schema is over the size limit.",
        "The server publishes a tool definition that is too large.",
        "Update the server, or remove it from `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0810",
        "MCP Config Unreadable",
        "kgraf-mcp",
        "kGraf cannot read the MCP server settings.",
        "A syntax error or an unknown field.",
        "Fix `mcp_servers` in the file that the message names (usually `.kgraf/worker.json`)."
    ),
    spec!(
        "KG-0811",
        "MCP Server Name Invalid",
        "kgraf-mcp",
        "An MCP server name is not allowed.",
        "The name is empty, or has characters that a tool name cannot hold.",
        "Rename the server under `mcp_servers` in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0812",
        "Duplicate MCP Server",
        "kgraf-mcp",
        "Two MCP servers have the same name. Upper and lower case count as equal.",
        "The same server was added twice.",
        "Remove or rename one entry in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0813",
        "MCP Command Empty",
        "kgraf-mcp",
        "An MCP server has an empty command.",
        "A `stdio` server (a local program) has no program to start.",
        "Set `command` for that server in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0814",
        "MCP Environment Invalid",
        "kgraf-mcp",
        "An MCP server has an environment variable that cannot be used.",
        "The variable name is empty or contains `=`.",
        "Fix `env` for that server in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0815",
        "MCP URL Unusable",
        "kgraf-mcp",
        "kGraf cannot use an MCP server URL.",
        "The URL is malformed, or does not start with http or https.",
        "Fix the server's `url` in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0816",
        "MCP Header Invalid",
        "kgraf-mcp",
        "An MCP server has a header that cannot be sent.",
        "The header name has characters that are not allowed.",
        "Fix `headers` for that server in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0817",
        "MCP Timeout Zero",
        "kgraf-mcp",
        "An MCP server has a timeout of zero.",
        "The timeout is set to 0.",
        "Set `timeout_ms` to a number above zero in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0820",
        "MCP Wrong Transport",
        "kgraf-mcp",
        "kGraf tried to connect to an MCP server in a way it is not set up for.",
        "A local (`stdio`) server was opened as HTTP, or the reverse.",
        "Fix the server's `type` in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0821",
        "MCP Header Not Sendable",
        "kgraf-mcp",
        "A header set for an MCP server cannot be sent.",
        "The header value has control characters, such as a line break.",
        "Fix the header, or the environment variable it reads."
    ),
    spec!(
        "KG-0822",
        "MCP Connection Setup Failed",
        "kgraf-mcp",
        "kGraf could not start the connection to an MCP server.",
        "The program is missing, or the HTTP client could not be built.",
        "Check the server's `command` or `url` in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0823",
        "MCP Connect Failed",
        "kgraf-mcp",
        "kGraf could not connect to an MCP server.",
        "The server is down, the program exited, or the first exchange failed.",
        "Start the server, or check its `command` or `url` in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0824",
        "MCP Server Failed",
        "kgraf-mcp",
        "An MCP server failed after it connected.",
        "The server crashed or closed the connection.",
        "Check the server's own log, then start the run again."
    ),
    spec!(
        "KG-0825",
        "MCP Authorization Required",
        "kgraf-mcp",
        "An MCP server requires sign-in.",
        "The server answered 401 (not authorized) and kGraf has no valid saved sign-in.",
        "kGraf has no command or screen for sign-in. If the server accepts a token, set `\"oauth\": false` and add an `Authorization` header read from an environment variable in `.kgraf/worker.json`."
    ),
    spec!(
        "KG-0826",
        "MCP Header Variable Unusable",
        "kgraf-mcp",
        "A header reads an environment variable that is not set or cannot be used.",
        "kGraf did not get the variable that the header names.",
        "Set the variable, then start kGraf again."
    ),
    spec!(
        "KG-0827",
        "MCP HTTP Status",
        "kgraf-mcp",
        "An MCP server answered with an HTTP error status.",
        "The URL is wrong, or the server rejected the request.",
        "Check the server's `url` and its log."
    ),
    spec!(
        "KG-0828",
        "MCP Session Expired",
        "kgraf-mcp",
        "An MCP server ended the session.",
        "The server restarted, or dropped the session id.",
        "Retry. kGraf starts a new session when it reconnects."
    ),
    spec!(
        "KG-0829",
        "MCP Protocol Version Unsupported",
        "kgraf-mcp",
        "An MCP server uses a protocol version that kGraf does not accept.",
        "The server is much older or newer than your kGraf.",
        "Update the server or kGraf."
    ),
    spec!(
        "KG-0830",
        "MCP Server Error",
        "kgraf-mcp",
        "An MCP server returned a protocol error.",
        "The server refused the request or failed inside.",
        "Read the message and check the server's log."
    ),
    spec!(
        "KG-0831",
        "MCP HTTP Transport Failed",
        "kgraf-mcp",
        "The HTTP connection to an MCP server failed.",
        "The connection dropped, or the server sent broken data.",
        "Retry. Check the network path to the server."
    ),
    spec!(
        "KG-1301",
        "Worker Cancelled",
        "kgraf-runtime",
        "A worker was cancelled before it finished.",
        "The run was stopped.",
        "Nothing, if you stopped it. To continue, use `--resume RUN`."
    ),
    spec!(
        "KG-1302",
        "Worker Has No Reader",
        "kgraf-runtime",
        "Nothing is left to receive a worker's output.",
        "The part of kGraf that started the worker let go of it too early.",
        "If you did not stop the run, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1303",
        "Worker Vanished",
        "kgraf-runtime",
        "A worker ended without a result.",
        "The worker crashed or was aborted.",
        "Retry the run. If the error returns, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1304",
        "Stream Buffer Overflow",
        "kgraf-runtime",
        "A model's streamed reply grew past kGraf's buffer. The run failed rather than cut the reply.",
        "The model produced far more text than expected.",
        "Retry with a lower `--max-tokens`."
    ),
    spec!(
        "KG-1310",
        "Worker Brief Invalid",
        "kgraf-runtime",
        "A worker's brief (its task instructions) is not valid.",
        "A field is missing or malformed.",
        "Read the message for the field. For `kgraf worker`, fix the `--brief` file. Otherwise, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1311",
        "Worker Prefix Invalid",
        "kgraf-runtime",
        "A worker's saved prompt prefix (the fixed start of each request) is not valid.",
        "The prefix does not match the worker's list of tools.",
        "Retry. kGraf rebuilds the prefix."
    ),
    spec!(
        "KG-1312",
        "Worker Model Mismatch",
        "kgraf-runtime",
        "The brief and the prompt prefix name different models.",
        "The route changed while kGraf prepared the worker.",
        "Retry the run."
    ),
    spec!(
        "KG-1313",
        "Worker Tools Not In Prefix",
        "kgraf-runtime",
        "The tools in the saved prompt prefix differ from the worker's tools.",
        "Two different tool lists used one prefix.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1314",
        "Streaming Unavailable",
        "kgraf-runtime",
        "kGraf is set to stream replies, but the route cannot stream.",
        "The route's adapter has no streaming mode.",
        "Use `--mode complete`, or choose another route."
    ),
    spec!(
        "KG-1315",
        "Skills In Brief",
        "kgraf-runtime",
        "A brief tried to turn on skills. Only a worker can do that.",
        "A brief was built with a list of skills.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1316",
        "Skills Do Not Match Prefix",
        "kgraf-runtime",
        "The worker's skills differ from those in its prompt prefix.",
        "A skill was added or removed after kGraf built the prefix.",
        "Retry. kGraf rebuilds the prefix."
    ),
    spec!(
        "KG-1317",
        "Skill Replay Failed",
        "kgraf-runtime",
        "kGraf cannot turn on again a skill that the transcript had turned on.",
        "The skill was removed or changed since.",
        "Restore the skill as it was, or start a new run."
    ),
    spec!(
        "KG-1318",
        "Inherited Skill Restrictions Failed",
        "kgraf-runtime",
        "kGraf cannot apply the skill limits that a worker takes from its parent.",
        "A limit names a skill or tool that the new worker does not have.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1319",
        "Slice Failed",
        "kgraf-runtime",
        "kGraf could not build a graph slice (the part of the graph given to a worker).",
        "The graph is missing or out of date.",
        "Run `kgraf index`, then retry."
    ),
    spec!(
        "KG-1320",
        "Resume Failed",
        "kgraf-runtime",
        "kGraf could not resume a worker from its transcript.",
        "The transcript is cut off, locked or unreadable.",
        "Start a new run. If the transcript file looks complete, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1321",
        "Resume Mismatch",
        "kgraf-runtime",
        "The model, tools or prefix differ from those in the transcript, so kGraf did not resume.",
        "A setting changed since the transcript was written.",
        "Resume with the same settings, or start a new run."
    ),
    spec!(
        "KG-1322",
        "Resume From Before Rename",
        "kgraf-runtime",
        "kGraf cannot resume a transcript written under its former name, Haustoria.",
        "The saved fingerprint of the worker's prompt includes the old name.",
        "Start a new run."
    ),
    spec!(
        "KG-1323",
        "Slice Task Failed",
        "kgraf-runtime",
        "kGraf failed while it wrote out a worker's graph slices.",
        "That step crashed or was cancelled.",
        "Retry. If the error returns, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1324",
        "Spawn Injection Failed",
        "kgraf-runtime",
        "kGraf could not pass extra input to a new worker.",
        "The input channel is closed.",
        "Retry the run."
    ),
    spec!(
        "KG-1325",
        "Pinned Context Too Large",
        "kgraf-runtime",
        "The fixed text a worker must keep in view fills the model's context window.",
        "A long instruction, prefix or graph slices on a model with a small window.",
        "Shorten the instruction, or use a model with a larger window and set `--window`."
    ),
    spec!(
        "KG-1501",
        "Decider Unreachable",
        "kgraf-decide",
        "kGraf could not reach the decider (a model that picks from fixed answers).",
        "The route is down, or its API key is wrong.",
        "Check the server and API key of the `--model-route typed-decision=route:model` route."
    ),
    spec!(
        "KG-1502",
        "Decider Reply Undecodable",
        "kgraf-decide",
        "kGraf cannot read the decider's reply.",
        "The model answered in the wrong format.",
        "Retry, or name another model in `--model-route typed-decision=route:model`."
    ),
    spec!(
        "KG-1503",
        "Answer Outside Space",
        "kgraf-decide",
        "The decider gave an answer that is not on the allowed list.",
        "The model ignored the list.",
        "Retry, or name another model in `--model-route typed-decision=route:model`."
    ),
    spec!(
        "KG-1504",
        "Answer Count Mismatch",
        "kgraf-decide",
        "The decider returned more or fewer answers than there were questions.",
        "The model skipped or added answers.",
        "Retry, or name another model in `--model-route typed-decision=route:model`."
    ),
    spec!(
        "KG-1505",
        "Duplicate Question Id",
        "kgraf-decide",
        "One group of questions uses the same question id twice.",
        "A defect in kGraf.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1506",
        "Missing Answer",
        "kgraf-decide",
        "The decider did not answer one of the questions.",
        "The model dropped it.",
        "Retry, or name another model in `--model-route typed-decision=route:model`."
    ),
    spec!(
        "KG-1507",
        "State Too Large",
        "kgraf-decide",
        "The information sent to the decider is over its size limit.",
        "A large graph on a decider with a small context window.",
        "Use a decider with a larger window in `--model-route`."
    ),
    spec!(
        "KG-1508",
        "Decider Accounting Failed",
        "kgraf-decide",
        "kGraf could not record a decider call in the ledger.",
        "The ledger file is locked or not writable.",
        "Check `.kgraf/ledger.db` and your free disk space."
    ),
    spec!(
        "KG-1601",
        "Prompt Cache Key Wire",
        "kgraf-fleet",
        "A provider is listed with a prompt cache key that its API style cannot take.",
        "A wrong entry in kGraf's provider list.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1602",
        "Unknown Provider",
        "kgraf-fleet",
        "A provider id is not in kGraf's provider list.",
        "A typo, or your kGraf version lacks the provider.",
        "Use an id from `kgraf providers` or from the message."
    ),
    spec!(
        "KG-1603",
        "Fleet Credential Missing",
        "kgraf-fleet",
        "A provider has no credential.",
        "The API key variable is not set where kGraf runs.",
        "Set `KGRAF_<ROUTE>_API_KEY` in your own shell. The message names the variable."
    ),
    spec!(
        "KG-1604",
        "Fleet Credential Unusable",
        "kgraf-fleet",
        "kGraf cannot use a provider's credential.",
        "The key is empty or malformed.",
        "Set a valid key in the variable that the message names."
    ),
    spec!(
        "KG-1605",
        "Provider Setup Failed",
        "kgraf-fleet",
        "kGraf could not set up a provider.",
        "A wrong setting. The message gives the cause.",
        "Fix the setting that the message names."
    ),
    spec!(
        "KG-1606",
        "Model Kind Invalid",
        "kgraf-fleet",
        "A route's model kind (such as `embedding` or `rerank`) is not valid.",
        "The provider does not accept that kind.",
        "Fix the `kind=` part of `--model-route`."
    ),
    spec!(
        "KG-1607",
        "Base URL Invalid",
        "kgraf-fleet",
        "A custom server address does not start with http or https.",
        "A typo in the address variable.",
        "Fix `KGRAF_<ROUTE>_BASE_URL`."
    ),
    spec!(
        "KG-1608",
        "Decider Setup Failed",
        "kgraf-fleet",
        "kGraf could not set up a decider.",
        "A wrong setting. The message gives the cause.",
        "Fix the setting that the message names."
    ),
    spec!(
        "KG-1701",
        "Instructions File Unreadable",
        "kgraf-instructions",
        "kGraf cannot read an instructions file.",
        "The file is missing or you may not read it.",
        "Check the path in the message and its permissions."
    ),
    spec!(
        "KG-1702",
        "Instructions Config Invalid",
        "kgraf-instructions",
        "kGraf cannot read the content of an instructions file.",
        "A syntax error.",
        "Fix the file that the message names."
    ),
    spec!(
        "KG-1801",
        "Transcript Store Failed",
        "kgraf-session",
        "kGraf could not save or load transcripts.",
        "A disk or file lock problem. The message gives the cause.",
        "Check your free disk space. If the error returns, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1802",
        "Unknown Skill",
        "kgraf-session",
        "No skill has this name.",
        "A typo, or the skill was removed.",
        "Check the name with `kgraf instructions show`."
    ),
    spec!(
        "KG-1803",
        "Duplicate Skill",
        "kgraf-session",
        "A skill name appears twice.",
        "Two skill folders use one name.",
        "Rename one skill, then run `kgraf instructions scan`."
    ),
    spec!(
        "KG-1804",
        "Skill Not Model-Invocable",
        "kgraf-session",
        "The model is not allowed to start this skill.",
        "The skill sets `disable-model-invocation`.",
        "To let the model use it, remove that line from its `SKILL.md`, then run `kgraf instructions scan`."
    ),
    spec!(
        "KG-1805",
        "Skill Not User-Invocable",
        "kgraf-session",
        "A user is not allowed to start this skill.",
        "The skill sets `user-invocable: false`.",
        "Let the model start it."
    ),
    spec!(
        "KG-1806",
        "Skill Allowed-Tools Unreadable",
        "kgraf-session",
        "kGraf cannot read an entry in a skill's `allowed-tools` list.",
        "A malformed entry.",
        "Fix `allowed-tools` in the skill's `SKILL.md`."
    ),
    spec!(
        "KG-1807",
        "Skill Allowed-Tools Unknown",
        "kgraf-session",
        "A skill lists tools that this worker does not have.",
        "The skill was written for another set of tools.",
        "Fix `allowed-tools` in the skill's `SKILL.md`, using the tool names in the message."
    ),
    spec!(
        "KG-1808",
        "Tool Refused By Skill",
        "kgraf-session",
        "The active skill does not allow this tool call.",
        "The model called a tool that the skill's `allowed-tools` leaves out.",
        "Nothing, to keep the limit. Otherwise add the tool to `allowed-tools` in `SKILL.md`."
    ),
    spec!(
        "KG-1809",
        "Skill Inventory Unreadable",
        "kgraf-session",
        "kGraf cannot read the list of skills.",
        "A skills folder is missing or unreadable.",
        "Check the folder in the message, then run `kgraf instructions scan`."
    ),
    spec!(
        "KG-1810",
        "No Skill Policy",
        "kgraf-session",
        "kGraf cannot turn on a skill because the worker has no rules for skills.",
        "A defect in kGraf.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1811",
        "Skill Version Changed",
        "kgraf-session",
        "A skill changed after the transcript turned it on.",
        "The skill file was edited.",
        "Restore the old version, or start a new run."
    ),
    spec!(
        "KG-1812",
        "Skill Version Unrecorded",
        "kgraf-session",
        "The transcript does not say which version of a skill it used.",
        "An older kGraf wrote the transcript.",
        "Start a new run."
    ),
    spec!(
        "KG-1813",
        "Session Tool Failed",
        "kgraf-session",
        "A tool failed during a worker's work.",
        "The message gives the cause.",
        "Read the cause in the message and fix it."
    ),
    spec!(
        "KG-1814",
        "Transcript Torn Line",
        "kgraf-session",
        "The last line of a transcript is cut off.",
        "A crash stopped a write.",
        "Delete the cut-off last line of the file in the message, then resume. Or start a new run."
    ),
    spec!(
        "KG-1815",
        "Transcript Corrupt Line",
        "kgraf-session",
        "A line in a transcript is damaged.",
        "The file was edited or damaged.",
        "Start a new run."
    ),
    spec!(
        "KG-1816",
        "Transcript I/O Failed",
        "kgraf-session",
        "kGraf could not read or write a transcript.",
        "A disk or permission problem.",
        "Check your free disk space and the file's permissions."
    ),
    spec!(
        "KG-1817",
        "Approval Store Failed",
        "kgraf-session",
        "kGraf could not read or write its saved approvals.",
        "A disk, file lock or file format problem.",
        "Check `.kgraf/allow-rules.json` and your free disk space. If the error returns, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-1818",
        "Transcript Poisoned",
        "kgraf-session",
        "A transcript write failed, and kGraf could not undo it.",
        "A disk fault.",
        "Check the disk, then start a new run."
    ),
    spec!(
        "KG-1819",
        "Transcript Sequence Mismatch",
        "kgraf-session",
        "A transcript entry has the wrong sequence number.",
        "The file was edited or merged.",
        "Start a new run."
    ),
    spec!(
        "KG-1820",
        "Transcript Not UTF-8",
        "kgraf-session",
        "A transcript has bytes that are not UTF-8 text.",
        "The file was damaged.",
        "Start a new run."
    ),
    spec!(
        "KG-1821",
        "Transcript Locked",
        "kgraf-session",
        "A transcript is already open for writing.",
        "Two runs use one transcript.",
        "Stop the other run."
    ),
    spec!(
        "KG-1822",
        "Transcript Partial Write",
        "kgraf-session",
        "Only part of a transcript entry was written, and kGraf undid it.",
        "A full disk or an interrupted write.",
        "Free disk space, then retry."
    ),
    spec!(
        "KG-1001",
        "Log Filter Invalid",
        "kgraf-cli",
        "`KGRAF_LOG` has a part that kGraf cannot read.",
        "A typo in the variable.",
        "Fix or unset `KGRAF_LOG`."
    ),
    spec!(
        "KG-1002",
        "Built-in Log Filter Invalid",
        "kgraf-cli",
        "kGraf's own default log filter is not valid.",
        "A defect in this build.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-2001",
        "Descriptor Limit Unreadable",
        "kgraf-capacity",
        "kGraf could not read the limit on open files for its process.",
        "The system refused the request.",
        "Nothing. kGraf uses a safe low default."
    ),
    spec!(
        "KG-9902",
        "Diag File Open Failed",
        "kgraf-diag",
        "kGraf could not open the diagnostics file.",
        "The folder is missing, or you lack permission.",
        "Run `kgraf diag show` to see the file path. Fix that folder's permissions, or set `KGRAF_DIAG_PATH` to a file you can write."
    ),
    spec!(
        "KG-9903",
        "Diag File Write Failed",
        "kgraf-diag",
        "kGraf could not write the diagnostics file.",
        "A full disk or a permission problem.",
        "Run `kgraf diag show` to see the file path. Free disk space or fix permissions."
    ),
    spec!(
        "KG-9904",
        "Diag File Read Failed",
        "kgraf-diag",
        "kGraf could not read the diagnostics file.",
        "The file is unreadable or was removed.",
        "Run `kgraf diag show` to see the file path. Check the file's permissions."
    ),
    spec!(
        "KG-9905",
        "Diag File Lock Failed",
        "kgraf-diag",
        "kGraf could not lock the diagnostics file.",
        "Another process holds it, or the file system has no file locks.",
        "Retry. If it fails again, set `KGRAF_DIAG_PATH` to a file on a local disk."
    ),
    spec!(
        "KG-0903",
        "Compaction Point Out Of Range",
        "kgraf-shell",
        "The compaction point (when a long conversation is shortened) is out of range.",
        "The settings file was edited by hand.",
        "Set `compaction_percent` in `settings.toml` to a value in the range that the message gives."
    ),
    spec!(
        "KG-0904",
        "Cap Out Of Range",
        "kgraf-shell",
        "A limit in the settings is out of range.",
        "The settings file was edited by hand.",
        "Set the value that the message names in `settings.toml`, inside the range it gives."
    ),
    spec!(
        "KG-0905",
        "Icon Invalid",
        "kgraf-shell",
        "kGraf cannot read the app's icon image.",
        "The installed app is damaged.",
        "Reinstall kGraf."
    ),
    spec!(
        "KG-0906",
        "Tray Icon Failed",
        "kgraf-shell",
        "The app could not create its tray icon.",
        "Your desktop has no tray, or refused the icon.",
        "Start `kgraf-app --no-tray`."
    ),
    spec!(
        "KG-0907",
        "Window Failed To Start",
        "kgraf-shell",
        "The window or the graph drawing failed to start.",
        "A missing or broken graphics driver.",
        "Update the driver. On Linux or Windows you can also start `kgraf-app --force-software`."
    ),
    spec!(
        "KG-0908",
        "State Migration Failed",
        "kgraf-shell",
        "kGraf could not move the project's saved state from `.haustoria` (its old name) to `.kgraf`.",
        "Both folders exist.",
        "Remove or merge one of the two folders by hand."
    ),
    spec!(
        "KG-0909",
        "Settings File I/O Failed",
        "kgraf-shell",
        "kGraf could not read or write the settings file.",
        "A permission problem or a full disk.",
        "Fix the permissions of `settings.toml` and its folder, or free disk space."
    ),
    spec!(
        "KG-0910",
        "In-App Notice",
        "kgraf-shell",
        "A line at the top of the desktop app's graph view reported a failure, such as a failed save or a refused credential.",
        "The line's text gives the cause.",
        "Read the message and fix the cause it names."
    ),
    spec!(
        "KG-0911",
        "Failure Card",
        "kgraf-shell",
        "A failure card appeared for a project: a run, a gate (check command) or a scheduled run failed, or a folder is missing.",
        "The card's text gives the cause.",
        "Open the card, then fix the cause or dismiss the card."
    ),
    spec!(
        "KG-0912",
        "Settings Not Saved",
        "kgraf-shell",
        "The app could not save your settings. The settings window shows the error.",
        "A permission problem or a full disk in kGraf's settings folder.",
        "Fix permissions or free disk space. The app saves again at your next change."
    ),
    spec!(
        "KG-0913",
        "Schedule Error",
        "kgraf-shell",
        "The schedule panel shows an error instead of your schedules.",
        "kGraf could not read the saved schedules, or another process took a run.",
        "Read the message. The scheduler retries by itself."
    ),
    spec!(
        "KG-0914",
        "Update Failed",
        "kgraf-shell",
        "The update check or download failed. The bell icon shows it.",
        "No network, or the download could not be verified.",
        "Check your network and retry later. The app keeps working."
    ),
    spec!(
        "KG-0915",
        "Orchestrator Box Error",
        "kgraf-shell",
        "The orchestrator box (where you type to the app) showed an error: a command or run failed to start, or a background read failed.",
        "The line's text gives the cause.",
        "Read the message, fix the cause, then send the command again."
    ),
    spec!(
        "KG-2099",
        "Capacity (Other)",
        "kgraf-capacity",
        "An error in kgraf-capacity (limits of this computer) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // Per-variant codes for the enums first mapped with a catch-all.
    spec!(
        "KG-0404",
        "Duplicate Route",
        "kgraf-orchestrator",
        "One run lists the same route twice.",
        "You gave one `route:model` pair twice.",
        "Remove the extra `--route`."
    ),
    spec!(
        "KG-0405",
        "Run Busy",
        "kgraf-orchestrator",
        "Another process is running this run, so kGraf did not run it twice.",
        "A second kGraf process, or a crashed one whose claim has not yet expired.",
        "Stop the other process, or wait until the time shown in the message."
    ),
    spec!(
        "KG-0406",
        "Run Store Failed",
        "kgraf-orchestrator",
        "kGraf could not read or write the run's saved state.",
        "A full disk, a permission problem or a damaged record.",
        "Check your free disk space and the project's `.kgraf/` folder."
    ),
    spec!(
        "KG-0407",
        "No Run Record",
        "kgraf-orchestrator",
        "There is no saved record for this run id.",
        "The id is wrong, or the saved files were removed.",
        "Check the run id."
    ),
    spec!(
        "KG-0408",
        "Run Already Completed",
        "kgraf-orchestrator",
        "The run has finished, so there is nothing to resume.",
        "You used `--resume` on a finished run.",
        "Start a new run without `--resume`."
    ),
    spec!(
        "KG-0409",
        "Decomposition Failed",
        "kgraf-orchestrator",
        "kGraf could not turn the instruction into a plan.",
        "The model's plan was not valid, or the call failed.",
        "Read the message, then retry or reword the instruction."
    ),
    spec!(
        "KG-0410",
        "Trace Write Failed",
        "kgraf-orchestrator",
        "kGraf could not write the run's trace (its log of events).",
        "A full disk or a permission problem.",
        "Check your free disk space and the permissions of `.kgraf/runs/`."
    ),
    spec!(
        "KG-0411",
        "Orchestrator Graph Error",
        "kgraf-orchestrator",
        "A graph step failed during the run.",
        "The index is missing, out of date or locked.",
        "Run `kgraf index`, then retry."
    ),
    spec!(
        "KG-0412",
        "Orchestrator Ledger Error",
        "kgraf-orchestrator",
        "kGraf could not read or write the ledger during the run.",
        "The ledger file is locked, damaged or on a full disk.",
        "Run `kgraf ledger verify` and check your free disk space."
    ),
    spec!(
        "KG-0413",
        "Worker Message Write Failed",
        "kgraf-orchestrator",
        "kGraf could not write a message from one worker to another.",
        "A full disk or a permission problem.",
        "Check your free disk space and the permissions of `.kgraf/`."
    ),
    spec!(
        "KG-0414",
        "Interface Contracts Failed",
        "kgraf-orchestrator",
        "kGraf could not make or save the run's interface contracts (checks between parts of the plan).",
        "A model call or a file write failed.",
        "Read the message and retry, or run without `--contract-checks`."
    ),
    spec!(
        "KG-0415",
        "Interpretation Failed",
        "kgraf-orchestrator",
        "kGraf could not read your instruction or project documents.",
        "An unreadable document, or a failed model call.",
        "Read the message and fix the file it names."
    ),
    spec!(
        "KG-0416",
        "Templates Or Demand Records Failed",
        "kgraf-orchestrator",
        "kGraf could not read or write workflow templates, or the records behind `kgraf demand`.",
        "A damaged file or a full disk.",
        "Check the file in the message, `.kgraf/` and your free disk space."
    ),
    spec!(
        "KG-0417",
        "Demand Record Write Failed",
        "kgraf-orchestrator",
        "A run failed, and kGraf could not save its `kgraf demand` record either.",
        "A full disk or a permission problem, on top of the first error.",
        "Fix the first error in the message, then check the disk."
    ),
    spec!(
        "KG-0418",
        "Run Build Failed",
        "kgraf-orchestrator",
        "kGraf could not set up the run.",
        "A setup step failed. The message says which.",
        "Read the message and fix the cause it names."
    ),
    spec!(
        "KG-0419",
        "Orchestrator Credential Missing",
        "kgraf-orchestrator",
        "A route has no credential when the run is set up.",
        "The API key variable is not set where kGraf runs.",
        "Set the variable that the message names."
    ),
    spec!(
        "KG-0420",
        "Orchestrator Invariant Violated",
        "kgraf-orchestrator",
        "An internal check failed.",
        "A defect in kGraf.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-0421",
        "Plan Review Without A Reviewer",
        "kgraf-orchestrator",
        "Plan review is on, but nobody can approve the plan.",
        "A scheduled or command-line run with plan review on.",
        "Start the run from the app's orchestrator box, drop `--plan-review`, or add `--approve-plan`."
    ),
    spec!(
        "KG-0422",
        "Reopen Refused",
        "kgraf-orchestrator",
        "kGraf refused to reopen a run while its work was being landed (merged into your branch). Nothing changed.",
        "A land of that run is in progress.",
        "Wait for the land to finish, then reopen."
    ),
    spec!(
        "KG-0423",
        "Edit Changes Nothing",
        "kgraf-orchestrator",
        "Your edit changed no line of the instruction, so nothing was sent.",
        "The edit was empty or the same as before.",
        "Change the instruction, then send it."
    ),
    spec!(
        "KG-0604",
        "Workspace Name Invalid",
        "kgraf-sandbox",
        "A workspace (worktree) name has characters that are not allowed.",
        "A name with spaces or symbols.",
        "Use only ASCII letters, digits, `-`, `_` or `.`."
    ),
    spec!(
        "KG-0605",
        "Workspace Name Unportable",
        "kgraf-sandbox",
        "A workspace name cannot be a folder name on every operating system.",
        "A reserved name, or a dot or space at the end.",
        "Choose another name."
    ),
    spec!(
        "KG-0606",
        "Unsafe Workspace Base Directory",
        "kgraf-sandbox",
        "The folder that holds workspaces is not safe to use.",
        "It is a link, or other users can write to it, or it may hold your own files.",
        "Make `.kgraf/` a normal folder that only you can write to."
    ),
    spec!(
        "KG-0607",
        "Workspace Already Exists",
        "kgraf-sandbox",
        "A workspace with this name already exists.",
        "The name was used before.",
        "Choose another name, or run `kgraf clean NAME` to remove the old one."
    ),
    spec!(
        "KG-0608",
        "Workspace Lock Unreadable",
        "kgraf-sandbox",
        "kGraf cannot tell who holds the lock on a workspace, so it changed nothing.",
        "A damaged lock.",
        "Check that no process uses the workspace, then run `kgraf clean NAME`."
    ),
    spec!(
        "KG-0609",
        "Workspace Missing After Create",
        "kgraf-sandbox",
        "Git reported success, but the workspace folder is not there.",
        "Something removed the folder at once, or the disk failed.",
        "Check the disk, then retry."
    ),
    spec!(
        "KG-0610",
        "Workspace Removal Incomplete",
        "kgraf-sandbox",
        "A workspace is still there after kGraf tried to remove it.",
        "A process holds a file in it.",
        "Close that process, then run `kgraf clean NAME`."
    ),
    spec!(
        "KG-0611",
        "Workspace Gitlink Altered",
        "kgraf-sandbox",
        "The `.git` file that links a workspace to the repository was changed.",
        "Something outside kGraf edited the workspace.",
        "Save any work you need from it, then run `kgraf clean NAME`."
    ),
    spec!(
        "KG-0612",
        "Workspace Not Reopenable",
        "kgraf-sandbox",
        "kGraf cannot reopen a workspace, and changed nothing.",
        "It is gone, or its git state is not what kGraf recorded.",
        "Read the reason in the message, then start the run again."
    ),
    spec!(
        "KG-0613",
        "Workspace Already Merged",
        "kgraf-sandbox",
        "This workspace's work was already merged, so kGraf removed it and did not reopen it.",
        "The process stopped after the merge.",
        "Nothing. Start a new run for more work."
    ),
    spec!(
        "KG-0614",
        "Workspace Guard Poisoned",
        "kgraf-sandbox",
        "An internal lock on a workspace became unusable after a crash.",
        "A defect in kGraf.",
        "Restart kGraf, then run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-0615",
        "Repository Lock Failed",
        "kgraf-sandbox",
        "kGraf could not lock the repository.",
        "A file system without file locks, or a permission problem.",
        "Check the permissions of the repository's `.kgraf/` folder, and use a local disk."
    ),
    spec!(
        "KG-0616",
        "Repository Lock Timed Out",
        "kgraf-sandbox",
        "A lock did not become free in time.",
        "Another process holds it.",
        "Wait for the other process, or stop it, then retry."
    ),
    spec!(
        "KG-0617",
        "Command Run Failed",
        "kgraf-sandbox",
        "A helper program did not finish in time, or could not be run.",
        "The program is stuck, missing or cannot start.",
        "Read the message, check that the program it names runs in your shell, then retry."
    ),
    spec!(
        "KG-0618",
        "Workspace I/O Failed",
        "kgraf-sandbox",
        "A file operation on a workspace failed.",
        "A permission problem or a full disk.",
        "Check the path in the message and your free disk space."
    ),
    spec!(
        "KG-0619",
        "Sandbox Policy Not Enforceable",
        "kgraf-sandbox",
        "The sandbox on this system cannot enforce one of its rules, so the command did not run.",
        "The system lacks a needed protection.",
        "Read the message for the rule, and use a system that can enforce it."
    ),
    spec!(
        "KG-0620",
        "Sandbox Policy Invalid",
        "kgraf-sandbox",
        "The sandbox rules are not valid, so the command did not run.",
        "No folder to write in, or a folder path that is not absolute or does not exist.",
        "Check that the folders in the message exist, then retry."
    ),
    spec!(
        "KG-0621",
        "Sandbox Launcher Missing",
        "kgraf-sandbox",
        "The system's sandbox program is missing.",
        "On macOS, `/usr/bin/sandbox-exec` is gone.",
        "Repair macOS to restore it. kGraf does not run commands without the sandbox."
    ),
    spec!(
        "KG-0622",
        "Partial Isolation Not Accepted",
        "kgraf-sandbox",
        "The sandbox here can enforce only some rules, so the command did not run.",
        "Windows without sandbox setup, or a Linux system that lacks a protection.",
        "On Windows, run `kgraf sandbox setup`. On Linux, read the missing protection in the message and use a system that has it."
    ),
    spec!(
        "KG-0623",
        "Sandbox Child Setup Failed",
        "kgraf-sandbox",
        "Sandbox setup failed, so the command did not run.",
        "The system refused a call while it set up the new process.",
        "Read the reason in the message and fix it."
    ),
    spec!(
        "KG-0624",
        "Sandbox Platform Setup Failed",
        "kgraf-sandbox",
        "A system call that builds the sandbox failed.",
        "The system refused to create part of the sandbox.",
        "Read the step in the message. On Windows, run `kgraf sandbox status`."
    ),
    spec!(
        "KG-0625",
        "Worktree Hold Timed Out",
        "kgraf-sandbox",
        "kGraf waited too long to use a worktree.",
        "Another action, such as remove, reopen or pause, was using it.",
        "Retry after that action ends."
    ),
    spec!(
        "KG-0626",
        "Sandbox Spawn Failed",
        "kgraf-sandbox",
        "The command could not start inside the sandbox.",
        "The program is missing or not executable.",
        "Check that the program is installed and executable."
    ),
    spec!(
        "KG-0627",
        "Sandbox I/O Failed",
        "kgraf-sandbox",
        "A file operation failed while kGraf ran a command in the sandbox.",
        "A permission problem or a full disk.",
        "Check the path in the message and your free disk space."
    ),
    spec!(
        "KG-0307",
        "Model Substituted",
        "kgraf-provider",
        "A different model answered than the one you asked for. kGraf does not accept a substitute.",
        "The provider sent the call to another model.",
        "Use a route that serves the model you asked for."
    ),
    spec!(
        "KG-0308",
        "Capability Not Honored",
        "kgraf-provider",
        "The provider ignores a feature that you asked for.",
        "A setting that the provider does not support.",
        "Remove the setting that the message names, or use another route."
    ),
    spec!(
        "KG-0309",
        "Request Not Sent",
        "kgraf-provider",
        "A request never left this computer.",
        "A bad address, a missing proxy or no network.",
        "Check your network and the route's address."
    ),
    spec!(
        "KG-0310",
        "Provider Transport Failed",
        "kgraf-provider",
        "The connection to a provider broke.",
        "A lost network, or the server reset the connection.",
        "Retry. kGraf avoids the route for a short time."
    ),
    spec!(
        "KG-0311",
        "Provider Response Undecodable",
        "kgraf-provider",
        "kGraf could not read a provider's reply.",
        "The provider changed its API, or your server is non-standard.",
        "Check that your server speaks the API the route expects. Then run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-0312",
        "Stream Truncated",
        "kgraf-provider",
        "A streamed reply ended too early.",
        "The connection dropped in the middle of the answer.",
        "Retry. kGraf saw only part of the token counts."
    ),
    spec!(
        "KG-0313",
        "Reasoning Not Off",
        "kgraf-provider",
        "A model sent reasoning (thinking) text although you turned reasoning off.",
        "The model cannot turn reasoning off.",
        "Use another model, or remove the `off` level from `--reasoning`."
    ),
    spec!(
        "KG-0314",
        "Usage Not Normalizable",
        "kgraf-provider",
        "kGraf could not convert a provider's token counts into its own form.",
        "The counts have an unexpected shape.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-0315",
        "Provider Accounting Failed",
        "kgraf-provider",
        "kGraf could not record a call in the ledger.",
        "The ledger is locked, full or not writable.",
        "Check `.kgraf/ledger.db` and your free disk space."
    ),
    spec!(
        "KG-0316",
        "Provider Call Cancelled",
        "kgraf-provider",
        "A call to a provider was cancelled.",
        "The run was stopped.",
        "Nothing, if you stopped it."
    ),
    spec!(
        "KG-0317",
        "Rate Limit Store Unavailable",
        "kgraf-provider",
        "Processes cannot share the saved rate limit counts.",
        "The file is locked or not writable.",
        "Read the message. It says if each process now limits calls on its own. Check the file's permissions."
    ),
    spec!(
        "KG-1403",
        "Tool Input Invalid",
        "kgraf-tools",
        "A tool call had input that the tool cannot use.",
        "The model sent a wrong argument.",
        "Usually nothing: the model retries. If it keeps failing, reword the instruction."
    ),
    spec!(
        "KG-1404",
        "Tool Cancelled",
        "kgraf-tools",
        "A tool call was cancelled.",
        "The run was stopped.",
        "Nothing, if you stopped it."
    ),
    spec!(
        "KG-1405",
        "Unknown Tool",
        "kgraf-tools",
        "The model named a tool that does not exist.",
        "A wrong tool name.",
        "Nothing. kGraf tells the model, and it retries."
    ),
    spec!(
        "KG-1406",
        "Tool Not Discovered",
        "kgraf-tools",
        "The model used a tool before it looked the tool up.",
        "Calls in the wrong order.",
        "Nothing. kGraf tells the model to look it up first."
    ),
    spec!(
        "KG-1407",
        "Tool Failed",
        "kgraf-tools",
        "A tool failed while it ran.",
        "The reason is in the message.",
        "Read the reason and fix it."
    ),
    spec!(
        "KG-0503",
        "Run Configuration Invalid",
        "kgraf-host",
        "A route is not written as `route:model`, or a setting is not valid.",
        "A typo.",
        "Fix the route or setting that the message names."
    ),
    spec!(
        "KG-0504",
        "Settings Error",
        "kgraf-host",
        "A setting is wrong.",
        "A bad `.kgraf/worker.json`, no git commit identity, an invalid `package.json`, or a provider kGraf cannot set up.",
        "Fix what the message names. The same settings fail the same way again."
    ),
    spec!(
        "KG-0505",
        "Route Credential Missing At Build",
        "kgraf-host",
        "A route's credential is not set when the run is set up.",
        "The API key variable is not set.",
        "Set the variable that the message names in your own shell."
    ),
    spec!(
        "KG-0506",
        "Run Step Failed",
        "kgraf-host",
        "A step of the run failed.",
        "The message names the step, then its cause.",
        "Read the message and fix that cause."
    ),
    spec!(
        "KG-0507",
        "Dependencies Not Ready",
        "kgraf-host",
        "The project's dependencies (outside packages) are missing on this computer, and kGraf did not or could not download them.",
        "Downloading was not allowed, or the package server could not be reached.",
        "Install them yourself, or allow downloads with `--fetch-deps` or `kgraf deps allow`."
    ),
    // KG-21xx: kgraf-tls (the TLS client profile and the handshake check).
    spec!(
        "KG-2101",
        "TLS Provider Not Post-Quantum",
        "kgraf-tls",
        "kGraf's encryption library does not offer `X25519MLKEM768` (a key exchange safe from quantum computers) first. kGraf made no network client.",
        "The build uses another library, or another order of key exchanges.",
        "Use an unchanged build: `cargo build --locked --release`. If the error returns, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-2102",
        "TLS Group Not Approved",
        "kgraf-tls",
        "The encryption library offers a key exchange that kGraf does not allow. kGraf made no network client.",
        "The library still offers `secp256r1` or another group.",
        "Use an unchanged build: `cargo build --locked --release`. If the error returns, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-2103",
        "TLS 1.2 Suite Enabled",
        "kgraf-tls",
        "The encryption library includes an old TLS 1.2 cipher. kGraf made no network client.",
        "The library uses its own defaults instead of kGraf's settings.",
        "Use an unchanged build: `cargo build --locked --release`. If the error returns, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-2104",
        "TLS Cipher Suite Not Approved",
        "kgraf-tls",
        "The encryption library does not offer `TLS13_AES_256_GCM_SHA384` first. kGraf made no network client.",
        "The list of ciphers changed.",
        "Use an unchanged build: `cargo build --locked --release`. If the error returns, run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-2105",
        "TLS Configuration Refused",
        "kgraf-tls",
        "The TLS library refused kGraf's encryption settings.",
        "The library has no cipher for TLS 1.3.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-2106",
        "Platform Certificate Verifier Unavailable",
        "kgraf-tls",
        "kGraf could not use the system's certificate checker for an MCP connection.",
        "The system's list of trusted certificates could not be read.",
        "Check the system's certificate store, restart, and retry."
    ),
    spec!(
        "KG-2111",
        "TLS Host Not Resolved",
        "kgraf-tls",
        "At the start of a run, kGraf could not find a route's host name. The run went on.",
        "No network, a DNS failure or a mistyped address.",
        "Check your network and the route's address."
    ),
    spec!(
        "KG-2112",
        "TLS Host Refused Connection",
        "kgraf-tls",
        "At the start of a run, a route's host refused the test connection. The run went on.",
        "The host is down, or a firewall blocks it.",
        "Check your network and firewall."
    ),
    spec!(
        "KG-2113",
        "TLS Handshake Timed Out",
        "kgraf-tls",
        "At the start of a run, a route's host did not finish the TLS greeting in time. The run went on.",
        "A slow or unreachable host.",
        "Nothing. Start the run again to test again."
    ),
    spec!(
        "KG-2114",
        "Server Lacks TLS 1.3",
        "kgraf-tls",
        "A route's server cannot use TLS 1.3. kGraf connects only with TLS 1.3.",
        "An old server, or a proxy that uses TLS 1.2.",
        "Use another route, or ask the server's operator to enable TLS 1.3."
    ),
    spec!(
        "KG-2115",
        "No Common TLS Profile",
        "kgraf-tls",
        "A route's server accepts none of the ciphers or key exchanges that kGraf offers.",
        "The server lacks AES-256-GCM, or has only key exchanges kGraf does not allow.",
        "Use another route, or ask the server's operator to enable `TLS13_AES_256_GCM_SHA384`."
    ),
    spec!(
        "KG-2116",
        "TLS Handshake Failed",
        "kgraf-tls",
        "The TLS greeting with a route's host failed for another reason.",
        "A bad certificate, or the connection closed early.",
        "Read the message, then check the route's address and your system clock."
    ),
    spec!(
        "KG-2117",
        "TLS Check Not Built",
        "kgraf-tls",
        "kGraf could not prepare its TLS test at the start of a run.",
        "One of the problems in KG-2101 to KG-2106.",
        "Run `kgraf diag export` and share the copy."
    ),
    spec!(
        "KG-2199",
        "TLS (Other)",
        "kgraf-tls",
        "An error in kgraf-tls (encrypted connections) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
    // KG-99xx: kgraf-diag itself.
    spec!(
        "KG-9901",
        "Diag Internal",
        "kgraf-diag",
        "kGraf could not prepare or write a diagnostics record.",
        "A full disk, or a permission problem in the diagnostics folder.",
        "Run `kgraf diag show` to see the file path. Free disk space or fix permissions. Records resume when writing works."
    ),
    spec!(
        "KG-9999",
        "Diag (Other)",
        "kgraf-diag",
        "An error in kgraf-diag (the diagnostics file) that has no code of its own.",
        "Read the message.",
        "Run `kgraf diag export` and share the copy. The message names what failed."
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn codes_are_unique() {
        let mut seen = HashSet::new();
        for e in GLOSSARY {
            assert!(seen.insert(e.code), "duplicate code: {}", e.code);
        }
    }

    #[test]
    fn codes_follow_kg_nnnn() {
        for e in GLOSSARY {
            assert!(e.code.starts_with("KG-"), "{} missing KG- prefix", e.code);
            let digits = &e.code[3..];
            assert_eq!(digits.len(), 4, "{} is not KG-nnnn", e.code);
            assert!(
                digits.chars().all(|c| c.is_ascii_digit()),
                "{} has non-digit suffix",
                e.code
            );
        }
    }

    #[test]
    fn every_crate_block_has_a_catch_all() {
        let crates: HashSet<&str> = GLOSSARY.iter().map(|e| e.crate_name).collect();
        for crate_name in crates {
            if crate_name == "unknown" {
                continue;
            }
            assert!(
                GLOSSARY
                    .iter()
                    .any(|e| e.crate_name == crate_name && e.code.ends_with("99")),
                "{crate_name} has no xx99 catch-all"
            );
        }
    }

    #[test]
    fn catch_all_for_falls_back_to_unknown() {
        assert_eq!(catch_all_for("no-such-crate"), &UNKNOWN);
        assert_eq!(catch_all_for("kgraf-graph").code, "KG-0299");
    }
}
