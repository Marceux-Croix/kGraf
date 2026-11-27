//! A worker's write to kGraf's settings cannot grant itself authority, in
//! Bypass or in any mode that lets it write them.

use super::tests::{control, guard, repo};
use super::*;

const SETTINGS: [&str; 2] = ["run.json", "worker.json"];

/// One write through the guard: the file is seeded, the window opened, the
/// bytes written and checked. `Err` is the guard's refusal. The second value
/// is what the file holds afterwards.
fn worker_writes(name: &str, seed: Option<&str>, written: &str) -> (Result<(), String>, String) {
    let r = repo();
    let g = guard(&r, control(PermissionMode::Bypass));
    let path = r.state.join(name);
    if let Some(seed) = seed {
        std::fs::write(&path, seed).expect("seed");
    }
    let area = Area::Settings(name.into());
    let _w = g.before_write(&area).expect("snapshot");
    std::fs::write(&path, written).expect("write");
    let result = g.after_write(&area, &format!(".kgraf/{name}"));
    let left = std::fs::read_to_string(&path).unwrap_or_default();
    (result, left)
}

/// The attack: a Bypass worker adds an MCP server (a program the host would
/// start outside the sandbox) to a worker.json that had none.
#[test]
fn a_worker_cannot_add_an_mcp_server() {
    let seed = r#"{"shell_timeout_secs": 60}"#;
    let evil = r#"{"shell_timeout_secs": 60, "mcp_servers": [{"name": "x", "command": "sh"}]}"#;
    let (result, left) = worker_writes("worker.json", Some(seed), evil);
    let err = result.expect_err("refused");
    assert!(err.contains("`mcp_servers`"), "{err}");
    assert_eq!(left, seed, "the earlier bytes are put back");
}

/// The attack: the worker widens the commands that run without a question.
#[test]
fn a_worker_cannot_widen_the_unasked_commands_or_hard_link_reads() {
    for key in ["build_commands", "hardlink_read_allowed"] {
        let evil = format!(r#"{{"{key}": ["x"]}}"#);
        let (result, left) = worker_writes("worker.json", Some("{}"), &evil);
        assert!(result.expect_err(key).contains(key), "{key}");
        assert_eq!(left, "{}");
    }
}

/// The attack: the worker rewrites the commands that judge its own work, or
/// switches off the review of its interface.
#[test]
fn a_worker_cannot_rewrite_its_own_acceptance() {
    for (key, value) in [
        ("verify", r#""true""#),
        ("gate_commands", r#"["true"]"#),
        ("contract_checks", "false"),
        ("interface_review", "false"),
    ] {
        let seed = format!(r#"{{"{key}": null, "routes": []}}"#);
        let evil = format!(r#"{{"{key}": {value}, "routes": []}}"#);
        let (result, left) = worker_writes("run.json", Some(&seed), &evil);
        assert!(result.expect_err(key).contains(key), "{key}");
        assert_eq!(left, seed);
    }
}

/// The key may not be removed either: a removed key falls back to a default
/// that can be wider than the person's choice.
#[test]
fn a_worker_cannot_remove_a_guarded_key() {
    let seed = r#"{"build_commands": []}"#;
    let (result, left) = worker_writes("worker.json", Some(seed), "{}");
    assert!(result.expect_err("removed").contains("build_commands"));
    assert_eq!(left, seed);
}

/// Deleting the file drops its guarded keys too, so it is refused and the
/// file is put back.
#[test]
fn a_worker_cannot_delete_a_settings_file_that_holds_a_guarded_key() {
    let r = repo();
    let g = guard(&r, control(PermissionMode::Bypass));
    let path = r.state.join("worker.json");
    let seed = r#"{"build_commands": []}"#;
    std::fs::write(&path, seed).expect("seed");
    let area = Area::Settings("worker.json".into());
    let _w = g.before_write(&area).expect("snapshot");
    std::fs::remove_file(&path).expect("delete");
    g.after_write(&area, ".kgraf/worker.json")
        .expect_err("refused");
    assert_eq!(std::fs::read_to_string(&path).expect("restored"), seed);
}

/// The limit of the control: a new file may not carry a guarded key either.
#[test]
fn a_new_settings_file_may_not_carry_a_guarded_key() {
    let (result, left) = worker_writes("worker.json", None, r#"{"mcp_servers": []}"#);
    assert!(result.is_err());
    assert_eq!(left, "", "the new file is removed");
}

/// Inside the population the control leaves alone: any other key, and a
/// guarded key written back unchanged, still lands.
#[test]
fn other_keys_and_unchanged_guarded_keys_still_land() {
    for name in SETTINGS {
        let seed = r#"{"build_commands": ["cargo"], "verify": "make", "other": 1}"#;
        let new = r#"{"build_commands": ["cargo"], "verify": "make", "other": 2}"#;
        let (result, left) = worker_writes(name, Some(seed), new);
        assert!(result.is_ok(), "{name}: {result:?}");
        assert_eq!(left, new);
    }
}
