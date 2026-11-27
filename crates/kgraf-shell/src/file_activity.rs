//! This run's reads and edits per file, from the worker transcripts' tool
//! calls and the ledger rows of the requests that made them. See
//! `kgraf_galaxy::file_activity` for what the token figure covers.
//!
//! A tool call is credited to a file only where the tool names the file in a
//! known field (`worker_record::touched`). A shell command that happens to
//! read a file is not credited: that would be a guess.
//!
//! A request not yet settled has no known tokens, so it adds to the read and
//! edit counts and to neither round count.

use std::collections::{BTreeSet, HashMap};

use kgraf_galaxy::FileActivity;
use kgraf_provider::CallRecord;

use crate::agent_context::is_settled;
use crate::worker_record::{Access, WorkerRecord};

/// One agent's transcript record with its ledger rows.
pub struct AgentRun<'a> {
    pub agent: &'a str,
    pub record: &'a WorkerRecord,
    /// The agent's ledger rows (any kind), looked up by call id.
    pub rows: &'a [CallRecord],
}

/// Adds one agent's activity to `out`.
pub fn add_agent(out: &mut HashMap<String, FileActivity>, run: &AgentRun<'_>) {
    let by_id: HashMap<String, &CallRecord> =
        run.rows.iter().map(|r| (r.id.to_string(), r)).collect();
    for round in &run.record.rounds {
        let files: BTreeSet<&str> = round
            .tools
            .iter()
            .flat_map(|t| t.touched.iter().map(|(p, _)| p.as_str()))
            .collect();
        if files.is_empty() {
            continue;
        }
        for tool in &round.tools {
            for (path, access) in &tool.touched {
                let entry = out.entry(path.clone()).or_default();
                match access {
                    Access::Read => entry.reads += 1,
                    Access::Edit => entry.edits += 1,
                }
                entry.agents.insert(run.agent.to_owned());
            }
        }
        let Some(row) = by_id.get(&round.call).filter(|r| is_settled(r)) else {
            continue;
        };
        // Solo: every tool of the round named exactly one and the same file.
        let solo = files.len() == 1 && round.tools.iter().all(|t| !t.touched.is_empty());
        let tokens = row.usage.total_input() + row.usage.total_output();
        for path in &files {
            let entry = out.entry((*path).to_owned()).or_default();
            if solo {
                entry.solo_rounds += 1;
                entry.solo_tokens += tokens;
            } else {
                entry.shared_rounds += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_context::fixtures::{round, usage};
    use crate::worker_record::{Round, ToolUse};
    use kgraf_provider::Ledger;

    fn tool(name: &str, path: Option<(&str, Access)>) -> ToolUse {
        ToolUse {
            tool: name.to_owned(),
            touched: path.into_iter().map(|(p, a)| (p.to_owned(), a)).collect(),
        }
    }

    /// Counts follow the tool calls; solo tokens equal the ledger rows of the
    /// solo requests; a request that named two files is counted shared and its
    /// tokens are not divided.
    #[test]
    fn counts_and_tokens_match_the_ledger() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let rows = vec![
            round(&ledger, "w1", "r/c", usage(1_000, 100, 0)),
            round(&ledger, "w1", "r/c", usage(1_200, 80, 0)),
            round(&ledger, "w1", "r/c", usage(1_500, 60, 0)),
            round(&ledger, "w1", "r/c", usage(1_700, 40, 0)),
        ];
        let id = |i: usize| rows[i].id.to_string();
        let record = WorkerRecord {
            rounds: vec![
                Round {
                    call: id(0),
                    tools: vec![tool("read_file", Some(("a.rs", Access::Read)))],
                },
                Round {
                    call: id(1),
                    tools: vec![
                        tool("read_file", Some(("a.rs", Access::Read))),
                        tool("read_file", Some(("b.rs", Access::Read))),
                    ],
                },
                Round {
                    call: id(2),
                    tools: vec![tool("replace_in_file", Some(("a.rs", Access::Edit)))],
                },
                Round {
                    call: id(3),
                    tools: vec![
                        tool("replace_in_file", Some(("a.rs", Access::Edit))),
                        tool("shell", None),
                    ],
                },
            ],
            ..WorkerRecord::default()
        };
        let mut out = HashMap::new();
        add_agent(
            &mut out,
            &AgentRun {
                agent: "w1",
                record: &record,
                rows: &rows,
            },
        );
        let a = &out["a.rs"];
        assert_eq!((a.reads, a.edits), (2, 2));
        let total = |i: usize| rows[i].usage.total_input() + rows[i].usage.total_output();
        assert_eq!(a.solo_rounds, 2);
        assert_eq!(a.solo_tokens, total(0) + total(2));
        assert_eq!(a.shared_rounds, 2, "the two-file round and the shell round");
        assert_eq!(a.agents, BTreeSet::from(["w1".to_owned()]));
        let b = &out["b.rs"];
        assert_eq!(
            (b.reads, b.edits, b.solo_rounds, b.shared_rounds),
            (1, 0, 0, 1)
        );
        assert_eq!(b.solo_tokens, 0);
    }

    #[test]
    fn an_unsettled_request_adds_counts_but_no_tokens() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let record = WorkerRecord {
            rounds: vec![Round {
                call: "gone".to_owned(),
                tools: vec![tool("read_file", Some(("a.rs", Access::Read)))],
            }],
            ..WorkerRecord::default()
        };
        let rows = ledger.calls_in_run("r").expect("rows");
        let mut out = HashMap::new();
        add_agent(
            &mut out,
            &AgentRun {
                agent: "w1",
                record: &record,
                rows: &rows,
            },
        );
        let a = &out["a.rs"];
        assert_eq!(
            (a.reads, a.solo_rounds, a.shared_rounds, a.solo_tokens),
            (1, 0, 0, 0)
        );
    }
}
