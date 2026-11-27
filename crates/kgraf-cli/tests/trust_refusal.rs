//! The commands that change trust refuse inside a sandboxed worker shell
//! (the marker variable is set) and work outside it. The marker is defense in
//! depth behind the sandbox; a worker can unset it, so these tests pin the
//! refusal, not a boundary.
//!
//! Replicate: `cargo test -p kgraf-cli --test trust_refusal`. Each test runs
//! the built `kgraf` on a fresh git repository in a temporary directory, with
//! `HOME` and the config folders pointed into temporary directories.

use std::path::Path;
use std::process::{Command, Output};

const MARKER: &str = kgraf_sandbox::SANDBOXED_CHILD_ENV;

fn repo(root: &Path) {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["init", "-q", "-b", "main"])
        .output()
        .expect("run git");
    assert!(out.status.success(), "{out:?}");
}

fn kgraf(root: &Path, scratch: &Path, marked: bool, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kgraf"));
    cmd.env("KGRAF_DIAG_DISABLE", "1")
        .env("HOME", scratch)
        .env("XDG_CONFIG_HOME", scratch)
        .env("XDG_DATA_HOME", scratch)
        .env_remove("KGRAF_CONTAINER_SANDBOX")
        .env_remove(MARKER);
    if marked {
        cmd.env(MARKER, "1");
    }
    cmd.arg("-C")
        .arg(root)
        .args(args)
        .output()
        .expect("run kgraf")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Each trust command, as arguments.
fn trust_commands() -> Vec<Vec<&'static str>> {
    vec![
        vec!["allow", "mcp__srv__tool"],
        vec!["allow", "mcp__srv__tool", "--revoke"],
        vec!["deps", "allow"],
        vec!["deps", "refuse"],
        vec!["deps", "reset"],
        vec![
            "orchestrate",
            "--route",
            "ollama:stub-model",
            "--prices",
            "prices.json",
            "--instruction",
            "missing.md",
            "--permission-mode",
            "bypass",
        ],
        vec![
            "orchestrate",
            "--route",
            "ollama:stub-model",
            "--prices",
            "prices.json",
            "--instruction",
            "missing.md",
            "--allow",
            "git",
        ],
        vec![
            "orchestrate",
            "--route",
            "ollama:stub-model",
            "--prices",
            "prices.json",
            "--instruction",
            "missing.md",
            "--approve-plan",
        ],
        vec![
            "orchestrate",
            "--route",
            "ollama:stub-model",
            "--prices",
            "prices.json",
            "--instruction",
            "missing.md",
            "--fetch-deps",
        ],
    ]
}

#[test]
fn every_trust_command_refuses_with_the_marker_and_says_why() {
    for args in trust_commands() {
        let root = tempfile::tempdir().expect("root");
        let scratch = tempfile::tempdir().expect("scratch");
        repo(root.path());
        let out = kgraf(root.path(), scratch.path(), true, &args);
        let text = stderr(&out);
        assert!(!out.status.success(), "{args:?} ran: {text}");
        assert!(
            text.contains("sandboxed worker shell") && text.contains(MARKER),
            "{args:?} refused without the reason: {text}"
        );
        // Nothing was written: no state directory came into being.
        assert!(
            !root.path().join(".kgraf").exists(),
            "{args:?} created state while refused"
        );
    }
}

#[test]
fn the_trust_commands_that_need_no_run_work_without_the_marker() {
    for args in [
        vec!["allow", "mcp__srv__tool"],
        vec!["deps", "allow"],
        vec!["deps", "refuse"],
        vec!["deps", "reset"],
    ] {
        let root = tempfile::tempdir().expect("root");
        let scratch = tempfile::tempdir().expect("scratch");
        repo(root.path());
        let out = kgraf(root.path(), scratch.path(), false, &args);
        assert!(out.status.success(), "{args:?} failed: {}", stderr(&out));
    }
}

#[test]
fn an_orchestrate_run_without_a_grant_flag_is_not_refused_by_the_marker() {
    let root = tempfile::tempdir().expect("root");
    let scratch = tempfile::tempdir().expect("scratch");
    repo(root.path());
    let args = [
        "orchestrate",
        "--route",
        "ollama:stub-model",
        "--prices",
        "prices.json",
        "--instruction",
        "missing.md",
    ];
    let out = kgraf(root.path(), scratch.path(), true, &args);
    assert!(
        !stderr(&out).contains("required arguments"),
        "the arguments did not parse, so the test proves nothing: {}",
        stderr(&out)
    );
    assert!(
        !stderr(&out).contains("sandboxed worker shell"),
        "a run with no grant flag was refused as a trust change: {}",
        stderr(&out)
    );
}

#[test]
fn a_grant_flag_is_not_refused_without_the_marker() {
    let root = tempfile::tempdir().expect("root");
    let scratch = tempfile::tempdir().expect("scratch");
    repo(root.path());
    let args = [
        "orchestrate",
        "--instruction",
        "missing.md",
        "--permission-mode",
        "bypass",
    ];
    let out = kgraf(root.path(), scratch.path(), false, &args);
    assert!(
        !stderr(&out).contains("sandboxed worker shell"),
        "{}",
        stderr(&out)
    );
}
