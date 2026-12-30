//! Renders [`glossary::GLOSSARY`] as the Markdown in `docs/ERRORS.md`.
//! `src/bin/gen_errors_doc.rs` writes this to disk; `tests/errors_doc.rs`
//! checks the committed file still matches it.

use crate::glossary::{ErrorSpec, GLOSSARY};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The shared cause and action of a plain catch-all entry. An entry with both
/// is listed in one table at the end of the doc, not as a section of its own.
const CATCH_ALL_CAUSE: &str = "Read the message.";
const CATCH_ALL_ACTION: &str =
    "Run `kgraf diag export` and share the copy. The message names what failed.";

fn is_plain_catch_all(e: &ErrorSpec) -> bool {
    e.code.ends_with("99") && e.likely_cause == CATCH_ALL_CAUSE && e.action == CATCH_ALL_ACTION
}

/// The fixed text above the entries: what the page is for, how to share the
/// diagnostics file, and the words the entries use.
const HEADER: &str = r#"# kGraf error codes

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

"#;

/// The generated Markdown, byte-for-byte what `docs/ERRORS.md` should hold.
/// Grouped by crate, each crate's entries in code order, so a diff against a
/// future glossary change stays small and readable.
pub fn render_markdown() -> String {
    let mut by_crate: BTreeMap<&str, Vec<&ErrorSpec>> = BTreeMap::new();
    let mut catch_alls: Vec<&ErrorSpec> = Vec::new();
    for e in GLOSSARY {
        if is_plain_catch_all(e) {
            catch_alls.push(e);
            continue;
        }
        by_crate.entry(e.crate_name).or_default().push(e);
    }
    for entries in by_crate.values_mut() {
        entries.sort_by_key(|e| e.code);
    }

    let mut out = String::from(HEADER);

    // "unknown" (KG-0000) first, since it is outside every crate's block, then
    // every crate block in name order (BTreeMap order).
    if let Some(entries) = by_crate.remove("unknown") {
        write_section(&mut out, "Unclassified", &entries);
    }
    for (crate_name, entries) in by_crate {
        write_section(&mut out, crate_name, &entries);
    }
    catch_alls.sort_by_key(|e| e.code);
    let _ = writeln!(out, "## Catch-all codes\n");
    let _ = writeln!(
        out,
        "Likely cause for every code below: {CATCH_ALL_CAUSE} What to do: {CATCH_ALL_ACTION}\n"
    );
    out.push_str("| Code | Name | Meaning |\n|---|---|---|\n");
    for e in catch_alls {
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            e.code,
            e.name.replace('|', "\\|"),
            e.meaning.replace('|', "\\|")
        );
    }
    out
}

fn write_section(out: &mut String, heading: &str, entries: &[&ErrorSpec]) {
    let _ = writeln!(out, "## {heading}\n");
    for e in entries {
        let _ = writeln!(out, "### {} {}\n", e.code, e.name);
        let _ = writeln!(out, "**Meaning:** {}\n", e.meaning);
        if !e.likely_cause.is_empty() {
            let _ = writeln!(out, "**Likely cause:** {}\n", e.likely_cause);
        }
        if !e.action.is_empty() {
            let _ = writeln!(out, "**What to do:** {}\n", e.action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_appears_in_the_rendered_doc() {
        let doc = render_markdown();
        for e in GLOSSARY {
            assert!(doc.contains(e.code), "{} missing from rendered doc", e.code);
        }
    }

    #[test]
    fn rendering_is_deterministic() {
        assert_eq!(render_markdown(), render_markdown());
    }
}
