//! The overlays find their node on a model built from a really indexed tree:
//! file activity by path on the file node (and only on a file node), and the
//! context breakdown by plan key. No surface of its own: the card and label text
//! are what the stage shows.

use std::collections::HashMap;
use std::fs;

use kgraf_galaxy::{
    ActivityOverlay, ContextBreakdown, FileActivity, PlanNode, ProjectModel, ReasoningTokens,
    WorkState,
};
use kgraf_graph::snapshot::{
    GraphSnapshot, ProjectIndex, STATE_DIR, graph_db_path, open_existing, read_snapshot,
};
use kgraf_graph::{GraphStore, Indexer, NodeKind};

fn breakdown() -> ContextBreakdown {
    ContextBreakdown {
        requests: 2,
        pending: 0,
        opening: 100,
        now: 160,
        peak: 160,
        added: 60,
        removed: 0,
        output: 9,
        reasoning: ReasoningTokens::Reported(0),
        slices: None,
        tool_results: 1,
    }
}

fn snapshot_of_two_files() -> (tempfile::TempDir, GraphSnapshot) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    fs::create_dir_all(root.join("src")).expect("mkdir");
    fs::write(
        root.join("src/a.rs"),
        "pub fn alpha() { beta(); }\npub fn beta() {}\n",
    )
    .expect("a");
    fs::write(root.join("src/b.rs"), "pub fn gamma() {}\n").expect("b");
    fs::create_dir_all(root.join(STATE_DIR)).expect("state dir");
    let store = GraphStore::open(&graph_db_path(root), root).expect("store");
    Indexer::new(&store).index().expect("index");
    drop(store);
    let ProjectIndex::Ready(store) = open_existing(root).expect("open") else {
        panic!("the tree was indexed");
    };
    let snap = read_snapshot(&store).expect("snapshot");
    (dir, snap)
}

#[test]
fn file_activity_shows_on_the_file_node_only_and_the_context_on_the_work_node() {
    let (_dir, snap) = snapshot_of_two_files();
    let (mut model, mut scene) = ProjectModel::build(&snap).expect("build");
    model
        .set_plan(
            &mut scene,
            &[PlanNode {
                key: "run/c1".into(),
                state: WorkState::InFlight,
                label: "run/c1".into(),
                blocked_by: Vec::new(),
                asks: 0,
                parent: None,
            }],
        )
        .expect("plan");
    let files: Vec<(u32, String)> = model
        .code_nodes()
        .filter(|(_, _, _, k, _)| *k == NodeKind::File)
        .map(|(s, _, p, ..)| (s, p.to_owned()))
        .collect();
    let (a_slot, _) = files
        .iter()
        .find(|(_, p)| p == "src/a.rs")
        .expect("a.rs is a file node");
    let (b_slot, _) = files.iter().find(|(_, p)| p == "src/b.rs").expect("b.rs");
    let func_slot = model
        .code_nodes()
        .find(|(_, q, p, k, _)| *k != NodeKind::File && *p == "src/a.rs" && q.ends_with("alpha"))
        .map(|(s, ..)| s)
        .expect("alpha");

    let mut overlay = ActivityOverlay::default();
    overlay.files.insert(
        "src/a.rs".into(),
        FileActivity {
            reads: 2,
            edits: 1,
            solo_tokens: 500,
            solo_rounds: 1,
            shared_rounds: 0,
            agents: ["w1".to_owned()].into(),
        },
    );
    overlay.by_task = HashMap::from([("run/c1".to_owned(), breakdown())]);

    let card = overlay.card_for(&model, *a_slot).expect("file card");
    assert!(card.contains("2 reads, 1 edit, 1 agent"), "{card}");
    assert_eq!(
        overlay.file_summary(&model, *a_slot).as_deref(),
        Some("2 reads, 1 edit, 1 agent")
    );
    // A file with no activity and a function inside the busy file show nothing.
    assert!(overlay.card_for(&model, *b_slot).is_none());
    assert!(overlay.card_for(&model, func_slot).is_none());
    // The work node carries the context.
    let work = model.plan_slot("run/c1").expect("work slot");
    let card = overlay.card_for(&model, work).expect("context card");
    assert!(card.starts_with("context: 160 tokens now"), "{card}");
}
