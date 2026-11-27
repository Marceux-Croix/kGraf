//! A sandboxed pytest run ignores a `conftest.py` in a directory above its
//! tree, even when a `pytest.ini` there makes that directory the root. Runs
//! the real pytest; it is skipped, with a message, when no Python with pytest is found. Set `KGRAF_TEST_PYTHON` to
//! the interpreter to use (a virtual environment's `python`).

#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::path::{Path, PathBuf};
use std::process::Command;

use kgraf_sandbox::{Network, SandboxPolicy, sandboxed_command};

/// An interpreter that can import pytest, or `None`.
fn python_with_pytest() -> Option<PathBuf> {
    let candidate = std::env::var_os("KGRAF_TEST_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("python3"));
    let ok = Command::new(&candidate)
        .args(["-c", "import pytest"])
        .output()
        .is_ok_and(|o| o.status.success());
    ok.then_some(candidate)
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(path, text).expect("write");
}

/// The parent directory holds a `pytest.ini` and a `conftest.py` that fails
/// every run; the tree holds one passing test. The run must pass.
#[test]
fn a_conftest_above_the_tree_is_ignored() {
    let Some(python) = python_with_pytest() else {
        eprintln!("no python with pytest: set KGRAF_TEST_PYTHON; test skipped");
        return;
    };
    let parent = tempfile::tempdir().expect("parent");
    let tree = parent.path().join("tree");
    write(
        &parent.path().join("conftest.py"),
        "raise RuntimeError('the conftest above the tree was loaded')\n",
    );
    // An empty configuration file above the tree makes pytest take that
    // directory as its root, and so load the `conftest.py` there.
    write(&parent.path().join("pytest.ini"), "[pytest]\n");
    write(
        &tree.join("tests/test_ok.py"),
        "def test_ok():\n    assert True\n",
    );
    // Without the options the run reads the parent's files: prove the setup
    // is a trap by running unconfined with pytest's own defaults.
    let unconfined = Command::new(&python)
        .args(["-m", "pytest", "-q", "-p", "no:cacheprovider"])
        .current_dir(&tree)
        .env_remove("PYTEST_ADDOPTS")
        .output()
        .expect("run");
    assert!(
        !unconfined.status.success(),
        "the parent's files are not read without the options; the test proves nothing:\n{}",
        String::from_utf8_lossy(&unconfined.stdout)
    );

    let policy = SandboxPolicy::new(vec![tree.clone()], Network::Deny);
    let mut cmd = sandboxed_command(&policy, &python, &tree).expect("command");
    cmd.args(["-m", "pytest", "-q", "-p", "no:cacheprovider"]);
    let out = cmd.output().expect("run");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    assert!(text.contains("1 passed"), "{text}");
}
