//! The time one run's checks took in earlier runs of the same project.
//!
//! The run's time limit holds back a reserve for what follows the last worker:
//! the verification of its tree, the merge and the run-wide gate
//! ([`crate::run_deadline`]). A fixed share of the limit does not fit a
//! project whose gate runs a test suite, and the first verification of a run
//! comes too late to size it. This module reads the durations the earlier
//! runs' traces recorded: a `verdict` record's `duration_ms` (the
//! verification), a `gate` record's (the gate's commands) and an `integration`
//! record's (the merge-back).
//!
//! A run's cost is the longest of each kind in it, summed: one contract's
//! verify, the slowest gate, the slowest merge. The history's value is the
//! costliest of the most recent runs, so one slow run is not forgotten at
//! once. A trace written before the fields existed, or a run that never
//! reached a check, adds nothing; with nothing measured the result is `None`
//! and the caller keeps its fixed share.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::SystemTime;

/// The `gate` id of the check probe's trace records (`orchestrator/check_probe.rs`).
pub(crate) const PROBE_GATE: &str = "check-probe";

/// How many of the most recent runs are read.
pub(crate) const RUNS_READ: usize = 10;

/// The longest duration of each kind in one trace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RunChecks {
    verify_ms: u64,
    gate_ms: u64,
    merge_ms: u64,
}

impl RunChecks {
    fn total(self) -> u64 {
        self.verify_ms
            .saturating_add(self.gate_ms)
            .saturating_add(self.merge_ms)
    }
}

/// The measured cost of the checks after a worker, in milliseconds, from the
/// traces under `runs_dir` (one folder per run, each with `trace.jsonl`),
/// leaving out the run `skip`. `None`: no earlier run measured one.
pub(crate) fn measured_checks_ms(runs_dir: &Path, skip: &str) -> Option<u64> {
    let mut runs: Vec<(SystemTime, std::path::PathBuf)> = std::fs::read_dir(runs_dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_name() != skip)
        .filter_map(|e| {
            let trace = e.path().join("trace.jsonl");
            let modified = std::fs::metadata(&trace).ok()?.modified().ok()?;
            Some((modified, trace))
        })
        .collect();
    runs.sort_by_key(|r| std::cmp::Reverse(r.0));
    runs.into_iter()
        .take(RUNS_READ)
        .filter_map(|(_, trace)| read_trace(&trace))
        .map(RunChecks::total)
        .filter(|t| *t > 0)
        .max()
}

fn read_trace(trace: &Path) -> Option<RunChecks> {
    let file = std::fs::File::open(trace).ok()?;
    let mut out = RunChecks::default();
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        // A cheap test first: most lines are none of the three, and a trace
        // can be large. It ignores spacing, so a hand-written line parses too.
        if !line.contains("duration_ms") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let Some(ms) = v.get("duration_ms").and_then(serde_json::Value::as_u64) else {
            continue;
        };
        let is =
            |key: &str, want: &str| v.get(key).and_then(serde_json::Value::as_str) == Some(want);
        if is("event", "gate") && is("gate", PROBE_GATE) {
            // The probe's record is the time of the gate commands alone: it
            // stands for the verification and the gate both
            // (`orchestrator/check_probe.rs`).
            if is("state", "measured") {
                out.verify_ms = out.verify_ms.max(ms);
                out.gate_ms = out.gate_ms.max(ms);
            }
            continue;
        }
        let slot = if is("event", "verdict") {
            &mut out.verify_ms
        } else if is("event", "gate") {
            &mut out.gate_ms
        } else if is("event", "integration") {
            &mut out.merge_ms
        } else {
            continue;
        };
        *slot = (*slot).max(ms);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(dir: &Path, run: &str, lines: &[&str]) {
        let d = dir.join(run);
        std::fs::create_dir_all(&d).expect("run dir");
        std::fs::write(d.join("trace.jsonl"), lines.join("\n")).expect("trace");
    }

    const VERDICT: &str = r#"{"event":"verdict","at_ms":1,"duration_ms":6500,"contract":"c","worker":"w","passed":true,"detail":"d"}"#;
    const GATE: &str =
        r#"{"event":"gate","at_ms":2,"duration_ms":7000,"gate":"g","state":"passed","detail":""}"#;
    const GATE_PLANNED: &str =
        r#"{"event":"gate","at_ms":2,"gate":"g","state":"planned","detail":""}"#;
    const MERGE: &str = r#"{"event":"integration","at_ms":3,"duration_ms":500,"contract":"c","outcome":"merged","detail":""}"#;

    #[test]
    fn sums_the_longest_of_each_kind() {
        let dir = tempfile::tempdir().expect("dir");
        trace(dir.path(), "r1", &[VERDICT, GATE_PLANNED, GATE, MERGE]);
        assert_eq!(measured_checks_ms(dir.path(), "now"), Some(14_000));
    }

    #[test]
    fn a_line_with_spaces_after_the_colons_still_counts() {
        let dir = tempfile::tempdir().expect("dir");
        trace(
            dir.path(),
            "r1",
            &[
                r#"{"event": "gate", "at_ms": 2, "duration_ms": 7000, "gate": "g", "state": "passed", "detail": ""}"#,
            ],
        );
        assert_eq!(measured_checks_ms(dir.path(), "now"), Some(7_000));
    }

    #[test]
    fn a_probe_record_stands_for_the_verification_and_the_gate() {
        let dir = tempfile::tempdir().expect("dir");
        let probe = |state: &str| {
            format!(
                r#"{{"event":"gate","at_ms":2,"duration_ms":3000,"gate":"check-probe","state":"{state}","detail":""}}"#
            )
        };
        trace(dir.path(), "r1", &[&probe("measured")]);
        assert_eq!(measured_checks_ms(dir.path(), "now"), Some(6_000));
        let other = tempfile::tempdir().expect("dir");
        trace(other.path(), "r1", &[&probe("unmeasured")]);
        assert_eq!(measured_checks_ms(other.path(), "now"), None);
    }

    #[test]
    fn nothing_measured_is_none() {
        let dir = tempfile::tempdir().expect("dir");
        assert_eq!(measured_checks_ms(dir.path(), "now"), None, "no runs");
        trace(dir.path(), "r1", &[GATE_PLANNED, "not json", ""]);
        assert_eq!(measured_checks_ms(dir.path(), "now"), None, "no durations");
        assert_eq!(
            measured_checks_ms(&dir.path().join("missing"), "now"),
            None,
            "no folder"
        );
    }

    #[test]
    fn the_running_run_is_left_out_and_the_costliest_recent_run_counts() {
        let dir = tempfile::tempdir().expect("dir");
        trace(dir.path(), "r1", &[VERDICT]);
        trace(dir.path(), "r2", &[GATE]);
        trace(dir.path(), "now", &[VERDICT, GATE, MERGE]);
        assert_eq!(measured_checks_ms(dir.path(), "now"), Some(7_000));
    }
}
