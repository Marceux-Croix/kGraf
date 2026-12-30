//! A gate's checks share one check folder ([`GateFolder`]): the warm build
//! folder is cloned once, what one check built is there for the next, and
//! what a check could read as input is gone.
//!
//! How to run: `cargo test -p kgraf-host gate_folder`. Temporary folders only.

use super::*;
use kgraf_sandbox::{WorkspaceManager, WorkspaceSpec};
#[cfg(unix)]
use std::time::Duration;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repository, a workspace manager over it, and one workspace.
struct Fixture {
    _repo: tempfile::TempDir,
    _base: tempfile::TempDir,
    /// Read by the tests that run a check, which are Unix-only.
    #[cfg_attr(not(unix), allow(dead_code))]
    manager: WorkspaceManager,
    ws: Workspace,
}

fn fixture() -> Fixture {
    let repo = tempfile::tempdir().expect("repo");
    git(repo.path(), &["init", "-q", "-b", "main"]);
    git(repo.path(), &["config", "user.name", "t"]);
    git(repo.path(), &["config", "user.email", "t@t"]);
    std::fs::write(repo.path().join("a.txt"), "x").expect("write");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-q", "-m", "init"]);
    let sha = git(repo.path(), &["rev-parse", "HEAD"]);
    let base = tempfile::tempdir().expect("base");
    let manager = WorkspaceManager::open(repo.path(), base.path()).expect("manager");
    let ws = manager
        .create(&WorkspaceSpec {
            name: "gate-folder-test",
            base: &sha,
            branch: None,
        })
        .expect("worktree");
    Fixture {
        _repo: repo,
        _base: base,
        manager,
        ws,
    }
}

/// A warm build folder with a `debug` profile holding one file.
fn warm() -> tempfile::TempDir {
    let w = tempfile::tempdir().expect("warm");
    std::fs::create_dir_all(w.path().join("debug")).expect("debug");
    std::fs::write(w.path().join("debug").join("warm.txt"), "w").expect("warm file");
    w
}

/// Two checks of one gate: the warm folder is cloned once, both run in the
/// same folder, and the second finds what the first built.
#[test]
fn two_checks_of_a_gate_clone_the_warm_folder_once_and_share_the_build() {
    let f = fixture();
    let w = warm();
    let mut gate = GateFolder::new(Some(w.path()));
    let first = gate.prepare(&f.ws).expect("first");
    assert!(first.target.join("debug").join("warm.txt").is_file());
    std::fs::write(first.target.join("debug").join("built.txt"), "b").expect("build output");
    let second = gate.prepare(&f.ws).expect("second");
    assert_eq!(first.path, second.path, "one folder for the gate");
    assert_eq!(gate.clones(), 1, "cloned once");
    assert!(
        second.target.join("debug").join("built.txt").is_file(),
        "the first check's build output is there for the second"
    );
    assert!(second.build_note.is_empty());
}

/// What the first check left in its temporary folder, or beside it in the
/// check folder, is gone when the second begins.
#[test]
fn the_tmp_folder_and_other_leftovers_are_gone_at_the_next_check() {
    let f = fixture();
    let mut gate = GateFolder::new(None);
    let first = gate.prepare(&f.ws).expect("first");
    std::fs::create_dir_all(first.tmp.join("home").join(".config")).expect("home");
    std::fs::write(first.tmp.join("home").join(".npmrc"), "x").expect("rc");
    std::fs::write(first.path.join("gate-1.log"), "x").expect("log");
    std::fs::create_dir(first.path.join("cache")).expect("cache");
    let second = gate.prepare(&f.ws).expect("second");
    assert_eq!(first.path, second.path);
    assert!(second.tmp.is_dir(), "the folder is there");
    assert_eq!(
        std::fs::read_dir(&second.tmp).expect("tmp").count(),
        0,
        "empty"
    );
    let mut left: Vec<_> = std::fs::read_dir(&second.path)
        .expect("folder")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["tmp"], "only the tmp folder, and target once made");
}

/// Two gates never share a folder, even while both are live.
#[test]
fn two_gates_never_share_a_folder() {
    let f = fixture();
    let mut a = GateFolder::new(None);
    let mut b = GateFolder::new(None);
    let pa = a.prepare(&f.ws).expect("a");
    let pb = b.prepare(&f.ws).expect("b");
    assert_ne!(pa.path, pb.path);
    std::fs::create_dir_all(pa.target.join("debug")).expect("target");
    std::fs::write(pa.target.join("debug").join("only-a.txt"), "a").expect("a file");
    let pb = b.prepare(&f.ws).expect("b again");
    assert!(!pb.target.join("debug").join("only-a.txt").exists());
}

/// A gate's folder that was damaged between checks is replaced, with the
/// warm folder cloned again, and the note says why.
#[test]
fn a_damaged_folder_is_replaced_and_the_note_says_why() {
    let f = fixture();
    let w = warm();
    let mut gate = GateFolder::new(Some(w.path()));
    let first = gate.prepare(&f.ws).expect("first");
    // The build folder is removed between checks.
    std::fs::remove_dir_all(&first.target).expect("remove target");
    let second = gate.prepare(&f.ws).expect("second");
    assert_ne!(first.path, second.path, "a fresh folder");
    assert!(!first.path.exists(), "the damaged one is removed");
    assert_eq!(
        gate.clones(),
        2,
        "the fresh one starts from the warm folder"
    );
    assert!(
        second.build_note.starts_with("\n[build] "),
        "{}",
        second.build_note
    );
    assert!(second.build_note.contains("could not be reused"));
    assert!(second.build_note.contains("target"));
    assert!(second.target.join("debug").join("warm.txt").is_file());
    // The next check reuses the fresh one, with no note.
    let third = gate.prepare(&f.ws).expect("third");
    assert_eq!(second.path, third.path);
    assert!(third.build_note.is_empty());

    // The whole folder gone.
    std::fs::remove_dir_all(&third.path).expect("remove folder");
    let fourth = gate.prepare(&f.ws).expect("fourth");
    assert_ne!(third.path, fourth.path);
    assert!(
        fourth.build_note.contains("is gone"),
        "{}",
        fourth.build_note
    );
}

/// A check that never ran cargo leaves no `target`; that is not damage.
#[test]
fn a_target_that_was_never_made_is_not_damage() {
    let f = fixture();
    let mut gate = GateFolder::new(None);
    let first = gate.prepare(&f.ws).expect("first");
    let second = gate.prepare(&f.ws).expect("second");
    assert_eq!(first.path, second.path);
    assert!(second.build_note.is_empty());
}

/// Through the sandbox: the second check sees the first one's file in the
/// build folder, and an empty temporary folder; the log of each is its own.
#[cfg(unix)]
#[test]
fn checks_through_the_sandbox_share_the_build_folder_not_the_tmp() {
    let f = fixture();
    let mut gate = GateFolder::new(None);
    let run = |gate: &mut GateFolder, command: &str| {
        crate::gates::run_confined_in(
            gate,
            kgraf_sandbox::CheckNetwork::deny(),
            false,
            &f.ws,
            f.manager.repo(),
            &[],
            command,
            Duration::from_secs(30),
            2_000,
        )
        .expect("the check ran")
    };
    let (ok, text) = run(
        &mut gate,
        "mkdir -p \"$CARGO_TARGET_DIR/debug\" && echo built > \"$CARGO_TARGET_DIR/debug/out.txt\" && echo left > \"$TMPDIR/left.txt\"",
    );
    assert!(ok, "{text}");
    let (ok, text) = run(
        &mut gate,
        "test -f \"$CARGO_TARGET_DIR/debug/out.txt\" && test -z \"$(ls \"$TMPDIR\")\" && echo second-ok",
    );
    assert!(ok, "{text}");
    assert!(text.contains("second-ok"), "{text}");
}

/// A check that leaves `target` as a link (or a file) never has it used by
/// the next check, even when `target` did not exist at the first check's
/// start. What the link points at is left as it was.
#[cfg(unix)]
#[test]
fn a_target_left_as_a_link_is_not_reused_and_its_destination_is_untouched() {
    let f = fixture();
    let mut gate = GateFolder::new(None);
    let first = gate.prepare(&f.ws).expect("first");
    assert!(!first.target.exists(), "no target yet");
    let elsewhere = tempfile::tempdir().expect("elsewhere");
    std::fs::write(elsewhere.path().join("keep.txt"), "k").expect("keep");
    std::os::unix::fs::symlink(elsewhere.path(), &first.target).expect("link");
    let second = gate.prepare(&f.ws).expect("second");
    assert_ne!(first.path, second.path, "a fresh folder");
    assert!(
        second.build_note.contains("is not a folder"),
        "{}",
        second.build_note
    );
    assert!(second.build_note.starts_with("\n[build] "));
    assert!(!second.target.exists(), "the new folder has no link");
    assert_eq!(
        std::fs::read_to_string(elsewhere.path().join("keep.txt")).expect("kept"),
        "k"
    );
    // A file in place of `target` is the same.
    std::fs::write(&second.target, "x").expect("file");
    let third = gate.prepare(&f.ws).expect("third");
    assert_ne!(second.path, third.path);
    assert!(third.build_note.contains("is not a folder"));
}

/// A sequence of checks run through `run_confined_with` clones the warm
/// folder once.
#[cfg(unix)]
#[test]
fn a_sequence_of_checks_clones_the_warm_folder_once() {
    let f = fixture();
    let w = warm();
    let mut gate = GateFolder::new(Some(w.path()));
    for _ in 0..3 {
        let (ok, text) = crate::gates::run_confined_with(
            &mut gate,
            &f.ws,
            f.manager.repo(),
            &[],
            "test -f \"$CARGO_TARGET_DIR/debug/warm.txt\"",
            Duration::from_secs(30),
            2_000,
        )
        .expect("ran");
        assert!(ok, "{text}");
    }
    assert_eq!(gate.clones(), 1);
}
