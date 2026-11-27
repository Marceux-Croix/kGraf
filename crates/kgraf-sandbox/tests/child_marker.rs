//! A sandboxed child carries `SANDBOXED_CHILD_ENV`, so the trust commands of
//! the CLI can refuse to run inside it. The marker is defense in depth, not
//! the boundary: the sandbox's write confinement is.

#![cfg(any(target_os = "macos", target_os = "linux"))]

use kgraf_sandbox::{Network, SANDBOXED_CHILD_ENV, SandboxPolicy, sandboxed_command};

fn child_env(clear: bool) -> String {
    let tree = tempfile::tempdir().expect("tree");
    let policy = SandboxPolicy::new(vec![tree.path().to_path_buf()], Network::Deny);
    let mut cmd = sandboxed_command(&policy, "/usr/bin/env", tree.path()).expect("command");
    if clear {
        cmd.env_clear();
    }
    let out = cmd.output().expect("run");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn has_marker(env: &str) -> bool {
    let line = format!("{SANDBOXED_CHILD_ENV}=1");
    env.lines().any(|l| l == line)
}

#[test]
fn a_sandboxed_child_carries_the_marker() {
    let env = child_env(false);
    assert!(has_marker(&env), "marker missing:\n{env}");
}

#[test]
fn a_child_with_a_cleared_environment_still_carries_the_marker() {
    let env = child_env(true);
    assert!(has_marker(&env), "marker missing after env_clear:\n{env}");
}
