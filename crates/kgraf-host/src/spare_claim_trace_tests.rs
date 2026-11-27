//! Spare-worktree claims in the run's trace, through a real hosted run: each
//! worktree an attempt gets is traced by the orchestrator when it is made,
//! so the notice comes before that attempt's worker finishes, and nothing
//! is appended to the trace after the run ends. A child of `tests.rs`, for
//! its fixtures. How to run: `cargo test -p kgraf-host spare_claim_trace`.

use super::shortfall::{Script, Worker};
use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_claim_notice_comes_before_the_attempt_it_served_finishes() {
    let (_dir, mut config) = project();
    config.routes = vec!["mine:llama3".into()];
    config.verify = "true".into();
    let root = config.root.clone();
    let host = Host::open(config)
        .expect("open")
        .with_route_provider("mine", Script::new(Worker::Writes))
        .expect("a used route");
    host.prepare(RunId::new("sc"), None, &mut |_| {})
        .await
        .expect("prepare")
        .run(RunStart::Instruction("copy README.md to a.txt".into()))
        .await
        .expect("run");
    let trace = std::fs::read_to_string(root.join(".kgraf/runs/sc/trace.jsonl")).expect("trace");
    let lines: Vec<&str> = trace.lines().collect();
    let claim = lines
        .iter()
        .position(|l| l.contains(r#""event":"notice""#) && l.contains("worktree: "))
        .unwrap_or_else(|| panic!("no claim notice in the trace:\n{trace}"));
    let finished = lines
        .iter()
        .position(|l| l.contains(r#""event":"worker_finished""#))
        .unwrap_or_else(|| panic!("no finished worker in the trace:\n{trace}"));
    assert!(
        claim < finished,
        "claim at line {claim}, worker finished at line {finished}"
    );
    let claims = lines
        .iter()
        .filter(|l| l.contains(r#""event":"notice""#) && l.contains("worktree: "))
        .count();
    assert_eq!(claims, 1, "one worktree, one claim:\n{trace}");
}
