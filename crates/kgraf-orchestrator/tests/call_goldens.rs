//! Cost goldens: the provider calls and graph reads each fixed action makes,
//! pinned so a change in either fails here with a diff.
//!
//! Each action is one run against the stub providers of `support` (fake
//! planner, grounder and two worker vendors; no network). What is pinned:
//!
//! - **Provider calls**, from the accounting ledger (every call goes through
//!   it): each call's agent (its first word), kind, adapter, route (`-`
//!   when the call recorded none) and model, in ledger order, then the count
//!   of each. Only calls, never time or tokens: those vary by machine and
//!   are measured elsewhere.
//! - **Graph reads through the shared store**: every read the run made
//!   through the graph store handle in its services (the planner's context,
//!   the run record, the plan mirror, facts and every other reader of that
//!   handle), counted by kind (`GraphStore::read_counts`, test builds only).
//!   A read method that calls another counts both.
//! - **Graph reads for worker context**: each render of graph slices a
//!   worker asked for, with how many nodes it asked for, how many rendered
//!   and how many were left out. Workers render from a store of their own,
//!   so these are not in the shared-store counts.
//!
//! To accept an intended change: `KGRAF_UPDATE_GOLDENS=1 cargo test -p
//! kgraf-orchestrator --test call_goldens`, then review the golden diff.
//!
//! Method from Omnigraph's cost goldens (MIT, `ModernRelay/omnigraph`): pin
//! the count of storage calls per operation as a test contract.

mod golden_file;
mod support;

use kgraf_core::{NodeId, RunId};
use kgraf_orchestrator::{Orchestrator, RunStatus, Services};
use kgraf_runtime::{SliceError, SliceRendering, SliceSource};
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::*;

const WINDOW: u64 = 200_000;

/// One slice render: nodes asked for, rendered, left out.
type Read = (usize, usize, usize);

/// Counts the graph reads made through it, then passes them on.
struct CountingSlices {
    inner: Arc<dyn SliceSource>,
    reads: Arc<Mutex<Vec<Read>>>,
}

impl SliceSource for CountingSlices {
    fn render(&self, nodes: &[NodeId]) -> Result<SliceRendering, SliceError> {
        let out = self.inner.render(nodes)?;
        self.reads
            .lock()
            .expect("reads")
            .push((nodes.len(), out.slices.len(), out.left_out.len()));
        Ok(out)
    }
}

/// `services` with every worker route's slices counted into `reads`.
fn counted(mut services: Services, reads: &Arc<Mutex<Vec<Read>>>) -> Services {
    for route in &mut services.routes {
        let env = Arc::get_mut(&mut route.env).expect("a route's own environment");
        env.slices = Arc::new(CountingSlices {
            inner: env.slices.clone(),
            reads: reads.clone(),
        });
    }
    services
}

/// The golden text of one finished action.
fn describe(p: &Parts, reads: &[Read], shared: &BTreeMap<&'static str, u64>) -> String {
    let mut out = String::from("# provider calls, in ledger order\n");
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for call in p.ledger.calls().expect("calls") {
        let agent = call.agent_id.split(&['-', ':'][..]).next().unwrap_or("");
        let line = format!(
            "agent={agent} kind={} adapter={} route={} model={}",
            call.trace.kind.unwrap_or_default(),
            call.adapter,
            call.route.unwrap_or_else(|| "-".into()),
            call.model
        );
        writeln!(out, "call {line}").expect("write");
        *counts.entry(line).or_default() += 1;
    }
    out.push_str("# provider calls, counted\n");
    for (line, n) in &counts {
        writeln!(out, "count {n} {line}").expect("write");
    }
    out.push_str("# graph reads through the shared store, by kind\n");
    for (kind, n) in shared {
        writeln!(out, "reads {n} {kind}").expect("write");
    }
    out.push_str("# graph reads for worker context (asked, rendered, left out)\n");
    for (asked, rendered, left_out) in reads {
        writeln!(
            out,
            "slices asked={asked} rendered={rendered} left_out={left_out}"
        )
        .expect("write");
    }
    writeln!(out, "slices total={}", reads.len()).expect("write");
    out
}

/// Runs `plan` to completion over `dir` and returns its golden text.
async fn action(dir: &std::path::Path, instruction: &str, plan: String) -> String {
    let p = Parts::open(
        dir,
        move |_| plan.clone(),
        |_| SERVES.into(),
        Duration::from_millis(5),
    );
    let reads = Arc::new(Mutex::new(Vec::new()));
    // Reads made while setting up are not the action's.
    p.graph.lock().expect("graph").reset_read_counts();
    let report = Orchestrator::new(config(), counted(p.services(WINDOW), &reads))
        .expect("orchestrator")
        .start(RunId::new("r1"), instruction.into())
        .await
        .expect("run");
    assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    let reads = reads.lock().expect("reads").clone();
    let shared = p.graph.lock().expect("graph").read_counts();
    describe(&p, &reads, &shared)
}

/// One contract, no graph: plan, one worker, verify.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_contract_makes_the_pinned_calls() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[c("a", "make a", "src/a.rs", &[])]);
    let text = action(dir.path(), "make a", plan).await;
    golden_file::assert_golden("one_contract", &text);
}

/// Two contracts, the second after the first: the order of calls is fixed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dependent_pair_makes_the_pinned_calls() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = plan_json(&[
        c("a", "make a", "src/a.rs", &[]),
        c("b", "make b", "src/b.rs", &["a"]),
    ]);
    let text = action(dir.path(), "make a then b", plan).await;
    golden_file::assert_golden("dependent_pair", &text);
}

/// One contract whose brief names two indexed symbols: the worker's context
/// is read from the graph.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_contract_with_slices_makes_the_pinned_calls_and_reads() {
    let dir = tempfile::tempdir().expect("dir");
    std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
    std::fs::write(
        dir.path().join("src/rate.rs"),
        "pub fn rate() -> u32 {\n    1\n}\n",
    )
    .expect("write");
    std::fs::write(
        dir.path().join("src/other.rs"),
        "pub fn other() -> u32 {\n    2\n}\n",
    )
    .expect("write");
    {
        let g =
            kgraf_graph::GraphStore::open(&dir.path().join("graph.db"), dir.path()).expect("graph");
        kgraf_graph::Indexer::new(&g).index().expect("index");
    }
    let plan = json!({"contracts": [{
        "id": "c1",
        "instruction": "use rate WRITE src/use_rate.rs",
        "acceptance": "src/use_rate.rs exists",
        "writes": [{"path": "src/use_rate.rs"}],
        "depends_on": [],
        "slices": ["rate", "other"],
        "tools": ["write_file"],
        "attempts": 1,
    }]})
    .to_string();
    let text = action(dir.path(), "use rate", plan).await;
    golden_file::assert_golden("contract_with_slices", &text);
}

/// The golden check fails on a change and shows it: a run's text with one
/// call more is refused with a diff naming the extra line.
#[test]
fn a_changed_call_list_fails_with_a_diff() {
    if std::env::var(golden_file::UPDATE).is_ok_and(|v| v == "1") {
        return;
    }
    let golden = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/goldens/one_contract.golden"),
    )
    .expect("golden");
    let changed = golden.replacen(
        "# provider calls, counted\n",
        "call agent=extra kind=extra adapter=- route=- model=extra\n# provider calls, counted\n",
        1,
    );
    let err = std::panic::catch_unwind(|| golden_file::assert_golden("one_contract", &changed))
        .expect_err("a changed list fails");
    let msg = err.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(msg.contains("+call agent=extra"), "{msg}");
    assert!(msg.contains("KGRAF_UPDATE_GOLDENS=1"), "{msg}");
}

/// One more read of one kind through the shared store fails the golden, with
/// both counts in the diff.
#[test]
fn a_changed_read_count_fails_with_a_diff() {
    if std::env::var(golden_file::UPDATE).is_ok_and(|v| v == "1") {
        return;
    }
    let golden = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/goldens/one_contract.golden"),
    )
    .expect("golden");
    let line = golden
        .lines()
        .find(|l| l.starts_with("reads "))
        .expect("the golden pins shared-store reads");
    let mut words = line.splitn(3, ' ');
    let (_, n, kind) = (words.next(), words.next(), words.next());
    let n: u64 = n.expect("count").parse().expect("number");
    let kind = kind.expect("kind");
    let more = format!("reads {} {kind}", n + 1);
    let changed = golden.replacen(line, &more, 1);
    let err = std::panic::catch_unwind(|| golden_file::assert_golden("one_contract", &changed))
        .expect_err("a changed read count fails");
    let msg = err.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(msg.contains(&format!("-{line}")), "{msg}");
    assert!(msg.contains(&format!("+{more}")), "{msg}");
}
