//! The context breakdowns and file activity of the shown runs, read from the
//! ledger and the transcript corpus the shell already keeps current.
//!
//! One indexed range query per shown run, at most once per [`INTERVAL`], on
//! the frame that asks. The transcript records are built as the transcripts
//! are read (`worker_record`), so this does no file read. A change reaches the
//! graph within one interval plus the transcript poll, the same bound as the
//! node traces and the activity card.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kgraf_galaxy::ActivityOverlay;
use kgraf_provider::{CallRecord, Ledger};

use crate::agent_context::{WORKER_ROUND, breakdown_of, rounds_of};
use crate::file_activity::{AgentRun, add_agent};
use crate::transcripts::Corpus;

/// The least time between two reads.
pub const INTERVAL: Duration = Duration::from_secs(1);

/// The overlays of `run`, added to `out`. `rows` are the run's ledger rows.
pub fn overlay_of(run: &str, rows: &[CallRecord], corpus: &Corpus, out: &mut ActivityOverlay) {
    // Agents: those with worker rounds in the ledger, in order of first call.
    let mut agents: BTreeMap<&str, &str> = BTreeMap::new();
    for r in rows {
        if r.trace.kind.as_deref() == Some(WORKER_ROUND)
            && r.task_id.starts_with(&format!("{run}/"))
        {
            agents
                .entry(r.agent_id.as_str())
                .or_insert(r.task_id.as_str());
        }
    }
    // Per work node, the agent whose latest request is newest.
    let mut newest: HashMap<&str, (i64, &str)> = HashMap::new();
    for (&agent, &task) in &agents {
        let mine: Vec<&CallRecord> = rounds_of(rows, agent);
        let record = corpus.get(run, agent).map(|t| &t.record);
        if let Some(b) = breakdown_of(&mine, record) {
            let last = mine.iter().map(|r| r.started_ms).max().unwrap_or(0);
            if newest.get(task).is_none_or(|(t, _)| last >= *t) {
                newest.insert(task, (last, agent));
            }
            out.by_agent.insert(agent.to_owned(), b);
        }
        if let Some(t) = corpus.get(run, agent) {
            let own: Vec<CallRecord> = rows
                .iter()
                .filter(|r| r.agent_id == agent)
                .cloned()
                .collect();
            add_agent(
                &mut out.files,
                &AgentRun {
                    agent,
                    record: &t.record,
                    rows: &own,
                },
            );
        }
    }
    for (task, (_, agent)) in newest {
        if let Some(b) = out.by_agent.get(agent) {
            out.by_task.insert(task.to_owned(), b.clone());
        }
    }
}

/// Reads and remembers the overlays of the shown runs.
#[derive(Default)]
pub struct ActivityReader {
    read_at: Option<Instant>,
    last: ActivityOverlay,
}

impl ActivityReader {
    /// The overlays when they changed since the last call, else `None`. Does
    /// not read before [`INTERVAL`] has passed since the last read.
    pub fn poll(
        &mut self,
        ledger: &Arc<Ledger>,
        corpus: &Corpus,
        runs: &[&str],
    ) -> Option<ActivityOverlay> {
        if self.read_at.is_some_and(|t| t.elapsed() < INTERVAL) {
            return None;
        }
        self.read_at = Some(Instant::now());
        let mut all = ActivityOverlay::default();
        for run in runs {
            // A failed read keeps what the nodes showed; the next read retries.
            let rows = ledger.calls_in_run(run).ok()?;
            overlay_of(run, &rows, corpus, &mut all);
        }
        (all != self.last).then(|| {
            self.last = all.clone();
            all
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_context::fixtures::{round, usage};
    use crate::transcripts::Transcript;
    use crate::worker_record::{Access, Round, ToolUse, WorkerRecord};

    fn corpus_with(run: &str, worker: &str, record: WorkerRecord) -> Corpus {
        let mut t = Transcript::for_test(run, worker, "x.jsonl".into(), Vec::new());
        t.record = record;
        let mut c = Corpus::default();
        c.transcripts
            .insert((run.to_owned(), worker.to_owned()), Arc::new(t));
        c
    }

    /// Over a recorded run, every figure equals the ledger's: the breakdown per
    /// agent, the breakdown on the work node (the newest agent), and the file
    /// tokens. Other runs' rows are not read.
    #[test]
    fn a_recorded_runs_overlays_equal_the_ledger() {
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        let a = round(&ledger, "r1-c1-r0-a1", "r1/c1", usage(1_000, 100, 20));
        let b = round(&ledger, "r1-c1-r0-a1", "r1/c1", usage(1_400, 60, 0));
        round(&ledger, "r10-c1-r0-a1", "r10/c1", usage(9, 9, 0));
        let record = WorkerRecord {
            rounds: vec![
                Round {
                    call: a.id.to_string(),
                    tools: vec![ToolUse {
                        tool: "read_file".into(),
                        touched: vec![("src/lib.rs".into(), Access::Read)],
                    }],
                },
                Round {
                    call: b.id.to_string(),
                    tools: vec![ToolUse {
                        tool: "replace_in_file".into(),
                        touched: vec![("src/lib.rs".into(), Access::Edit)],
                    }],
                },
            ],
            results: 2,
            slices: Some((2, 0)),
        };
        let corpus = corpus_with("r1", "r1-c1-r0-a1", record);
        let mut reader = ActivityReader::default();
        let o = reader.poll(&ledger, &corpus, &["r1"]).expect("overlay");
        let ctx = &o.by_agent["r1-c1-r0-a1"];
        assert_eq!(ctx.opening, a.usage.total_input());
        assert_eq!(ctx.now, b.usage.total_input());
        assert_eq!(ctx.added, b.usage.total_input() - a.usage.total_input());
        assert_eq!(ctx.tool_results, 2);
        assert_eq!(o.by_task["r1/c1"], *ctx);
        assert_eq!(o.by_agent.len(), 1, "another run's agent is not read");
        let f = &o.files["src/lib.rs"];
        assert_eq!((f.reads, f.edits), (1, 1));
        let tok = |r: &CallRecord| r.usage.total_input() + r.usage.total_output();
        assert_eq!(f.solo_tokens, tok(&a) + tok(&b));
        // No change inside the interval: no second update.
        assert!(reader.poll(&ledger, &corpus, &["r1"]).is_none());
    }

    #[test]
    fn a_new_request_changes_the_overlay() {
        let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
        round(&ledger, "w", "r/c", usage(100, 1, 0));
        let corpus = Corpus::default();
        let mut reader = ActivityReader::default();
        let first = reader.poll(&ledger, &corpus, &["r"]).expect("first");
        assert_eq!(first.by_agent["w"].requests, 1);
        reader.read_at = None;
        round(&ledger, "w", "r/c", usage(150, 1, 0));
        let second = reader.poll(&ledger, &corpus, &["r"]).expect("second");
        assert_eq!(second.by_agent["w"].requests, 2);
        assert_eq!(second.by_agent["w"].now, 150);
    }
}
