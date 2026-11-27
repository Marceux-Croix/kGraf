//! What a worker transcript says about its requests and tool calls, kept as
//! counts and paths: the ledger call id of each round, the tools it called and
//! the files they named, the slices the worker was given, and how many tool
//! results came back.
//!
//! The transcript reader feeds every event through [`WorkerRecord::observe`] as
//! it reads, so the record grows with the file and costs no second read. It
//! holds no text from the transcript beyond tool names and paths.
//!
//! Round boundaries: the worker writes one `Usage` event per request, then the
//! `Stop`, then the round's tool calls. So a tool call belongs to the round of
//! the last `Usage` event before it, and that event's call id is the ledger row.

use kgraf_runtime::WorkerEvent;

/// How a tool call used a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Edit,
}

/// One tool call: its name and the files it named. `touched` is empty for a
/// tool that names no file (a shell command, a directory listing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolUse {
    pub tool: String,
    pub touched: Vec<(String, Access)>,
}

/// One request and the tool calls it asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    /// The ledger id of the request.
    pub call: String,
    pub tools: Vec<ToolUse>,
}

/// The record of one worker transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkerRecord {
    pub rounds: Vec<Round>,
    /// `(given, left out)` from the transcript's context event.
    pub slices: Option<(usize, usize)>,
    /// Tool results seen.
    pub results: u64,
}

/// A path as the graph names it: `/` separators, no leading `./`.
pub fn normalize(path: &str) -> String {
    let p = path.replace('\\', "/");
    p.strip_prefix("./").unwrap_or(&p).to_owned()
}

/// The files `tool` named in `input`, and how it used them. Only the tools
/// that name files in a known field are read; every other tool yields none,
/// so a file is never credited on a guess.
pub fn touched(tool: &str, input: &serde_json::Value) -> Vec<(String, Access)> {
    match tool {
        "read_file" => path_field(input)
            .map(|p| (p, Access::Read))
            .into_iter()
            .collect(),
        "replace_in_file" => path_field(input)
            .map(|p| (p, Access::Edit))
            .into_iter()
            .collect(),
        "apply_patch" => {
            let patch = input
                .get("patch")
                .or_else(|| input.get("input"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let mut out: Vec<(String, Access)> = Vec::new();
            for line in patch.lines() {
                let line = line.trim_end();
                for head in [
                    "*** Add File: ",
                    "*** Update File: ",
                    "*** Delete File: ",
                    "*** Move to: ",
                ] {
                    if let Some(p) = line.strip_prefix(head) {
                        let entry = (normalize(p.trim()), Access::Edit);
                        if !out.contains(&entry) {
                            out.push(entry);
                        }
                    }
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

fn path_field(input: &serde_json::Value) -> Option<String> {
    input.get("path").and_then(|v| v.as_str()).map(normalize)
}

impl WorkerRecord {
    /// Folds one transcript event in.
    pub fn observe(&mut self, event: &WorkerEvent) {
        match event {
            WorkerEvent::Usage { call, .. } => {
                let call = call.to_string();
                // A partial-usage event after a cancel repeats no round: one
                // round per call id.
                if self.rounds.last().is_none_or(|r| r.call != call) {
                    self.rounds.push(Round {
                        call,
                        tools: Vec::new(),
                    });
                }
            }
            WorkerEvent::ToolCallStarted { tool, input, .. } => {
                if let Some(round) = self.rounds.last_mut() {
                    round.tools.push(ToolUse {
                        tool: tool.clone(),
                        touched: touched(tool, input),
                    });
                }
            }
            WorkerEvent::ToolCallFinished { .. } => self.results += 1,
            WorkerEvent::Context {
                slices,
                slices_left_out,
                ..
            } => {
                self.slices = Some((slices.len(), slices_left_out.len()));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tools_name_files_only_in_known_fields() {
        assert_eq!(
            touched("read_file", &json!({"path": "./src/a.rs"})),
            vec![("src/a.rs".to_owned(), Access::Read)]
        );
        assert_eq!(
            touched(
                "replace_in_file",
                &json!({"path": "src\\b.rs", "old": "x", "new": "y"})
            ),
            vec![("src/b.rs".to_owned(), Access::Edit)]
        );
        assert!(touched("shell", &json!({"command": "cat src/a.rs"})).is_empty());
        assert!(touched("read_file", &json!({})).is_empty());
    }

    #[test]
    fn a_patch_names_each_file_once() {
        let patch = "*** Begin Patch\n*** Update File: a.rs\n@@\n-x\n+y\n\
                     *** Add File: b.rs\n+z\n*** Update File: a.rs\n*** End Patch";
        let got = touched("apply_patch", &json!({ "patch": patch }));
        assert_eq!(
            got,
            vec![
                ("a.rs".to_owned(), Access::Edit),
                ("b.rs".to_owned(), Access::Edit)
            ]
        );
    }
}
