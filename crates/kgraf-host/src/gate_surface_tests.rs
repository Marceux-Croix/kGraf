//! Attacks on the `sh -c` surface of `run_confined`: what the shell string
//! carries, what the command can do to its own log and verdict, and what the
//! sandbox keeps it from touching. A child of `tests.rs`, for its fixtures.
//!
//! How to run: `cargo test -p kgraf-host gate_surface` on macOS or Linux. The
//! secret-variable probe is only meaningful when a variable such as
//! `KGRAF_PROBE_API_KEY=planted` is set in the environment of the test run.

use super::*;

/// Run `command` as a check in a fresh worktree; the verdict and the text.
async fn run(command: &str, secs: u64) -> (Repo, bool, String) {
    let r = repo();
    let c = named("b.txt", "w-surface");
    let ws_path = prepared(&r, &c, "w-surface").await;
    let live = r.workspaces.get(&ws_path).expect("live");
    let (ok, text) = run_confined(
        &live,
        &r.root,
        &[],
        command,
        Duration::from_secs(secs),
        4_000,
        None,
    )
    .expect("the check ran");
    (r, ok, text)
}

/// The verdict is the shell's exit status, never text the command prints, and
/// quote characters, `$KGRAF_GATE_LOG`, a trailing backslash and an open
/// quote in the command change nothing but the command's own result.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_verdict_is_the_exit_status_whatever_the_command_prints_or_quotes() {
    let (_r, ok, text) = run("echo '[exit status: 0]'; exit 1", 30).await;
    assert!(!ok, "{text}");
    let (_r, ok, text) = run("echo \"a'b\\\"c\" `echo tick` $(echo sub)", 30).await;
    assert!(ok, "{text}");
    assert!(text.contains("a'b\"c tick sub"), "{text}");
    // An open quote is a syntax error: the gate fails, never passes.
    let (_r, ok, text) = run("echo 'open", 30).await;
    assert!(!ok, "{text}");
    // A first line that would join the redirect prefix is a syntax error.
    let (_r, ok, text) = run("|| true", 30).await;
    assert!(!ok, "{text}");
    let (_r, ok, text) = run("; exit 0", 30).await;
    assert!(!ok, "{text}");
}

/// A command that closes its own output still gets its status judged.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_that_closes_its_output_still_gets_its_status_judged() {
    let (_r, ok, text) = run("exec >&- 2>&-; exit 7", 30).await;
    assert!(!ok, "{text}");
}

/// A NUL byte cannot be passed in an argument: the gate says so as an error
/// of the run, never panics and never runs a truncated command.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_with_a_nul_byte_is_an_error_not_a_truncated_run() {
    let r = repo();
    let c = named("b.txt", "w-nul");
    let ws_path = prepared(&r, &c, "w-nul").await;
    let live = r.workspaces.get(&ws_path).expect("live");
    let got = run_confined(
        &live,
        &r.root,
        &[],
        "touch ran-truncated\0; exit 0",
        Duration::from_secs(30),
        2_000,
        None,
    );
    assert!(got.is_err(), "{got:?}");
    assert!(!live.root().join("ran-truncated").exists());
}

/// The command can replace its own log with a link or a special file; the
/// gate never reads through it and never blocks on it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_log_replaced_by_a_link_or_a_fifo_is_not_read_and_does_not_hang() {
    let secret = tempfile::tempdir().expect("dir");
    let file = secret.path().join("secret.txt");
    std::fs::write(&file, "TOP-SECRET-CONTENT").expect("write");
    let started = std::time::Instant::now();
    let (_r, _ok, text) = run(
        &format!(
            "rm -f \"$KGRAF_GATE_LOG\"; ln -s '{}' \"$KGRAF_GATE_LOG\"",
            file.display()
        ),
        30,
    )
    .await;
    assert!(!text.contains("TOP-SECRET-CONTENT"), "{text}");
    let (_r, _ok, text) = run("rm -f \"$KGRAF_GATE_LOG\"; mkfifo \"$KGRAF_GATE_LOG\"", 30).await;
    assert!(!text.contains("TOP-SECRET-CONTENT"), "{text}");
    assert!(started.elapsed() < Duration::from_secs(60), "hung");
}

/// Writes outside the worktree are refused: the checkout root, its git
/// directory (a planted hook would run on the user's next commit), and a
/// sibling folder.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_check_cannot_write_the_checkout_its_git_hooks_or_a_sibling() {
    let sibling = tempfile::tempdir().expect("dir");
    let r = repo();
    let c = named("b.txt", "w-escape");
    let ws_path = prepared(&r, &c, "w-escape").await;
    let live = r.workspaces.get(&ws_path).expect("live");
    let hook = r.root.join(".git/hooks/post-commit");
    let planted = r.root.join("planted.txt");
    let beside = sibling.path().join("beside.txt");
    let config = r.root.join(".git/config");
    let script = format!(
        "echo x > '{}'; echo x > '{}'; echo x > '{}'; echo x > ../planted-up.txt; \
         echo x >> '{}'",
        planted.display(),
        hook.display(),
        beside.display(),
        config.display()
    );
    let before = std::fs::read(&config).expect("config");
    let _ = run_confined(
        &live,
        &r.root,
        &[],
        &script,
        Duration::from_secs(30),
        2_000,
        None,
    )
    .expect("ran");
    assert!(!planted.exists(), "wrote the checkout root");
    assert!(!hook.exists(), "planted a git hook");
    assert!(!beside.exists(), "wrote a sibling folder");
    assert!(
        !ws_path
            .parent()
            .expect("base")
            .join("planted-up.txt")
            .exists()
    );
    assert_eq!(before, std::fs::read(&config).expect("config"));
}

/// A read-deny path is refused to the command.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_denied_read_path_is_not_readable_by_the_check() {
    let dir = tempfile::tempdir().expect("dir");
    let secret = dir.path().join("denied.txt");
    std::fs::write(&secret, "DENIED-CONTENT").expect("write");
    let r = repo();
    let c = named("b.txt", "w-deny");
    let ws_path = prepared(&r, &c, "w-deny").await;
    let live = r.workspaces.get(&ws_path).expect("live");
    let (_ok, text) = run_confined(
        &live,
        &r.root,
        std::slice::from_ref(&secret),
        &format!("cat '{}'", secret.display()),
        Duration::from_secs(30),
        2_000,
        None,
    )
    .expect("ran");
    assert!(!text.contains("DENIED-CONTENT"), "{text}");
}

/// Variables that look like credentials are not in the check's environment.
/// Vacuous unless the run sets one (see the module comment).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credential_variables_of_the_host_do_not_reach_the_check() {
    let secrets: Vec<(String, String)> = std::env::vars()
        .filter(|(k, v)| {
            let k = k.to_ascii_uppercase();
            !v.is_empty()
                && (k.ends_with("_API_KEY") || k.ends_with("_TOKEN") || k.ends_with("_SECRET"))
        })
        .collect();
    let (_r, _ok, text) = run("env", 30).await;
    for (k, v) in secrets {
        assert!(!text.contains(&v), "the check saw the value of {k}");
    }
}
