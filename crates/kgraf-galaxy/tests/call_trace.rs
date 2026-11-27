//! A work node's trace is found by its plan key on the drawn model, and the label
//! and card say what the rows say (the model is built headless; no GPU).

use std::collections::HashMap;

use kgraf_core::{ModelPrice, PriceTable, TokenUsage};
use kgraf_galaxy::call_trace::{labeled, trace_for};
use kgraf_galaxy::{NodeTrace, PlanNode, ProjectModel, TraceCost, TraceLine, WorkState};
use kgraf_graph::snapshot::GraphSnapshot;

fn node(key: &str) -> PlanNode {
    PlanNode {
        key: key.into(),
        state: WorkState::InFlight,
        label: format!("{key}: in flight"),
        blocked_by: Vec::new(),
        asks: 0,
        parent: None,
    }
}

fn line(cost: TraceCost, input: u64, output: u64, intent: &str) -> TraceLine {
    TraceLine {
        route: "r".into(),
        kind: Some("worker_round".into()),
        intent: Some(intent.into()),
        input_tokens: input,
        output_tokens: output,
        cost,
        started_ms: 0,
        duration_ms: Some(10),
    }
}

#[test]
fn the_trace_of_a_drawn_work_node_is_found_by_its_key_and_worded() {
    let (mut model, mut scene) = ProjectModel::build(&GraphSnapshot::default()).expect("build");
    model
        .set_plan(&mut scene, &[node("run/c1"), node("run/c2")])
        .expect("plan");
    let slot = model.plan_slot("run/c1").expect("slot");
    let mut prices = PriceTable::new();
    prices.set(
        "m",
        ModelPrice {
            uncached_input: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            output: 2_000_000,
            reasoning: 2_000_000,
        },
    );
    let priced = prices
        .cost_exact_on(
            None,
            "m",
            &TokenUsage {
                uncached_input: 100,
                text_output: 50,
                ..TokenUsage::default()
            },
        )
        .expect("price");
    let trace = NodeTrace {
        lines: vec![
            line(TraceCost::Priced(priced), 100, 50, "work on the task"),
            line(
                TraceCost::Unpriced { local: true },
                7,
                3,
                "give the final answer",
            ),
        ],
    };
    let mut traces = HashMap::new();
    traces.insert("run/c1".to_owned(), trace.clone());
    let found = trace_for(&traces, &model, slot).expect("trace");
    assert_eq!(found.lines.len(), 2);
    let label = labeled("run/c1: in flight", Some(found));
    assert!(
        label.starts_with("run/c1: in flight | 2 calls, 160 tokens, $"),
        "{label}"
    );
    assert!(label.ends_with("+ local, unpriced"), "{label}");
    let card = found.card_text();
    assert!(
        card.contains("worker_round: give the final answer"),
        "{card}"
    );
    assert!(card.contains("local, unpriced"), "{card}");
    // The node with no calls has no trace, and its label is untouched.
    let other = model.plan_slot("run/c2").expect("slot");
    assert!(trace_for(&traces, &model, other).is_none());
    assert_eq!(labeled("x", None), "x");
}
