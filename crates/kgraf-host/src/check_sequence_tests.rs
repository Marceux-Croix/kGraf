//! The checks the verifier runs in sequence against one attempt share one
//! build folder (`GateFolder`), cloned from the checkout's once.
//!
//! How to run: `cargo test -p kgraf-host check_sequence`.

use super::*;

/// The contract's own checks run one after another in the attempt's tree: the
/// second finds what the first wrote into the check's build folder. With a
/// new folder per check it would not.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_contracts_check_sequence_shares_one_build_folder() {
    let r = repo();
    std::fs::create_dir_all(r.root.join("target").join("debug")).expect("warm folder");
    let mut c = contract("b.txt");
    c.contract_checks = vec![
        "grep -q b b.txt && touch \"$CARGO_TARGET_DIR/debug/first-ran\"".into(),
        "grep -q b b.txt && test -f \"$CARGO_TARGET_DIR/debug/first-ran\"".into(),
    ];
    let ws = r.workspaces.prepare(&c, &"w-seq".into()).await.expect("ws");
    std::fs::write(ws.join("b.txt"), "b").expect("write");
    let verdict = verifier(&r, "true")
        .verify(&c, &ws, &result())
        .await
        .expect("ran");
    let Verdict::Pass { by, .. } = &verdict else {
        panic!("the second check saw the first one's build output: {verdict:?}");
    };
    assert!(by.contains("[contract_check_passed:"), "{by}");
}
