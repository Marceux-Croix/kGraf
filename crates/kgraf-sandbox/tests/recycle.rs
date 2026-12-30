//! Reusing a released worktree with its build folder, against the real git
//! CLI (and, for the rebuild check, real cargo). Assertions read git's own
//! output, cargo's own report and the file system.

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use common::{fixture, git};
use kgraf_sandbox::toolchain_stamp::{read_stamp, stamp_path, write_stamp};
use kgraf_sandbox::warm_pool::{PoolLimits, WARM_DIR};
use kgraf_sandbox::{
    KeepBuild, LOCK_TAG, Reuse, ToolchainProbe, WarmPool, Workspace, WorkspaceManager,
    WorkspaceSpec, workspace_build_dir,
};

/// A probe that names one fixed toolchain.
struct Fixed(&'static str);

impl ToolchainProbe for Fixed {
    fn id(&self, _tree: &Path) -> Result<String, String> {
        Ok(self.0.to_owned())
    }
}

fn spec<'a>(name: &'a str, base: &'a str) -> WorkspaceSpec<'a> {
    WorkspaceSpec {
        name,
        base,
        branch: None,
    }
}

fn commit_all(repo: &Path, msg: &str) -> String {
    git(repo, &["add", "."]);
    git(
        repo,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            msg,
        ],
    );
    git(repo, &["rev-parse", "HEAD"])
}

fn manager(repo: &Path, base: &Path) -> WorkspaceManager {
    let mgr = WorkspaceManager::open(repo, base).unwrap();
    mgr.startup().unwrap();
    mgr
}

fn status(dir: &Path) -> String {
    git(
        dir,
        &[
            "status",
            "--porcelain",
            "--ignored",
            "--untracked-files=all",
        ],
    )
}

/// A build folder with one output, stamped with `toolchain`, as a released
/// worker leaves it.
fn fake_build(ws: &Workspace, toolchain: &str) -> PathBuf {
    let build = workspace_build_dir(ws);
    std::fs::create_dir_all(build.join("debug/deps")).unwrap();
    std::fs::write(build.join("debug/deps/libdep.rlib"), b"artifact").unwrap();
    write_stamp(&build, toolchain).unwrap();
    build
}

fn registered(mgr: &WorkspaceManager, path: &Path) -> bool {
    mgr.list().unwrap().iter().any(|e| e.path == path)
}

#[test]
fn a_reuse_resets_cleans_renames_and_keeps_the_build_folder() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    let old_root = old.root().to_path_buf();
    let old_hold = old.hold_file().to_path_buf();
    // What a worker leaves: a changed tracked file, new files, an ignored
    // build folder inside the tree, a temporary file in its scratch folder.
    std::fs::write(old_root.join("README"), "changed\n").unwrap();
    std::fs::write(old_root.join("new.txt"), "new\n").unwrap();
    std::fs::create_dir_all(old_root.join("target/debug")).unwrap();
    std::fs::write(old_root.join("target/debug/junk"), "x").unwrap();
    std::fs::write(old.scratch().join("tmpfile"), "tmp").unwrap();
    fake_build(&old, "tc-1");
    std::fs::write(f.repo.join("second.txt"), "2\n").unwrap();
    let base = commit_all(&f.repo, "second");

    let (ws, how) = mgr
        .recycle(old, &spec("w2", &base), &Fixed("tc-1"))
        .unwrap();
    match &how {
        Reuse::Reused {
            build_kept,
            sources,
            leftover,
        } => {
            assert_eq!(leftover, &None);
            assert!(build_kept);
            assert_eq!(sources.files, 3, "README, .gitignore, second.txt");
        }
        other => panic!("{other:?}"),
    }
    assert!(how.to_string().contains("with its build folder"), "{how}");
    assert_eq!(ws.name(), "w2");
    assert_eq!(ws.head(), base);
    assert_eq!(git(ws.root(), &["rev-parse", "HEAD"]), base);
    assert_eq!(status(ws.root()), "", "reset and cleaned, nothing ignored");
    assert_eq!(
        std::fs::read_to_string(ws.root().join("README")).unwrap(),
        "hello\n"
    );
    assert!(ws.root().join("second.txt").is_file());
    assert!(!old_root.exists(), "renamed, not copied");
    assert!(!registered(&mgr, &old_root));
    let entry = mgr
        .list()
        .unwrap()
        .into_iter()
        .find(|e| e.path == ws.root())
        .expect("registered under the new name");
    let reason = entry.locked.expect("locked");
    assert!(reason.starts_with(&format!("{LOCK_TAG}:pid={}", std::process::id())));
    assert!(reason.ends_with("name=w2"), "{reason}");
    assert!(entry.detached);
    ws.verify_gitlink().unwrap();
    // The build folder came along with its stamp; the scratch folder is
    // otherwise fresh.
    let build = workspace_build_dir(&ws);
    assert_eq!(
        std::fs::read(build.join("debug/deps/libdep.rlib")).unwrap(),
        b"artifact"
    );
    assert_eq!(read_stamp(&build).unwrap().as_deref(), Some("tc-1"));
    assert!(!ws.scratch().join("tmpfile").exists());
    assert!(!old_hold.exists(), "the old name's hold is forgotten");
    let leftovers: Vec<_> = std::fs::read_dir(f.base.join(".scratch"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(leftovers, vec!["w2".to_owned()]);
    mgr.remove(ws).unwrap();
}

fn newest_mtime(dir: &Path) -> SystemTime {
    let mut newest = SystemTime::UNIX_EPOCH;
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let meta = entry.metadata().unwrap();
        let time = if meta.is_dir() {
            newest_mtime(&entry.path())
        } else {
            meta.modified().unwrap()
        };
        newest = newest.max(time);
    }
    newest
}

/// Every tracked source is newer than every build output after a reuse,
/// including files the reset did not rewrite.
#[test]
fn a_reuse_marks_every_tracked_source_newer_than_the_build_outputs() {
    let f = fixture();
    let dir = f.repo.join("src");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..20 {
        std::fs::write(dir.join(format!("m{i}.rs")), format!("// {i}\n")).unwrap();
    }
    let base = commit_all(&f.repo, "sources");
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", &base)).unwrap();
    // Outputs written after the checkout, as a build writes them.
    std::thread::sleep(Duration::from_millis(20));
    fake_build(&old, "tc");
    let outputs = newest_mtime(&workspace_build_dir(&old));

    let (ws, how) = mgr.recycle(old, &spec("w2", &base), &Fixed("tc")).unwrap();
    assert!(matches!(how, Reuse::Reused { .. }), "{how:?}");
    let tracked = git(ws.root(), &["ls-files"]);
    assert_eq!(tracked.lines().count(), 22);
    for rel in tracked.lines() {
        let time = std::fs::metadata(ws.root().join(rel))
            .unwrap()
            .modified()
            .unwrap();
        assert!(time > outputs, "{rel} is not newer than the outputs");
    }
    assert_eq!(status(ws.root()), "", "the index was refreshed");
    mgr.remove(ws).unwrap();
}

/// A failed check: the released worktree is deleted, a fresh one is made,
/// and the one reason says why.
#[test]
fn a_changed_toolchain_deletes_the_released_tree_and_makes_a_fresh_one() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    let old_root = old.root().to_path_buf();
    let old_scratch = old.scratch().to_path_buf();
    fake_build(&old, "tc-old");

    let (ws, how) = mgr
        .recycle(old, &spec("w2", "HEAD"), &Fixed("tc-new"))
        .unwrap();
    let Reuse::Fresh(why) = &how else {
        panic!("{how:?}")
    };
    assert!(why.contains("toolchain changed"), "{why}");
    assert!(how.to_string().contains("not reused"), "{how}");
    assert!(!old_root.exists() && !registered(&mgr, &old_root));
    assert!(!old_scratch.exists(), "its build folder went with it");
    assert!(ws.root().join("README").is_file());
    assert!(
        !workspace_build_dir(&ws).exists(),
        "a fresh tree builds cold"
    );
    assert_eq!(status(ws.root()), "");
    mgr.remove(ws).unwrap();
}

#[test]
fn a_leftover_git_lock_file_is_never_reused() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    let old_root = old.root().to_path_buf();
    std::fs::write(old.admin_dir().unwrap().join("index.lock"), b"").unwrap();
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    assert!(
        matches!(&how, Reuse::Fresh(why) if why.contains("leftover git lock")),
        "{how:?}"
    );
    assert!(!old_root.exists());
    mgr.remove(ws).unwrap();
}

#[test]
fn a_build_folder_with_no_stamp_is_never_reused() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    let build = fake_build(&old, "tc");
    std::fs::remove_file(stamp_path(&build)).unwrap();
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    assert!(
        matches!(&how, Reuse::Fresh(why) if why.contains("no toolchain stamp")),
        "{how:?}"
    );
    mgr.remove(ws).unwrap();
}

/// A tree a process still runs in (its hold is taken) is left where it is,
/// never deleted under that process, and a fresh tree is made.
#[cfg(unix)]
#[test]
fn a_busy_released_tree_is_left_in_place() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    let old_root = old.root().to_path_buf();
    std::fs::create_dir_all(old.hold_file().parent().unwrap()).unwrap();
    let hold = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(old.hold_file())
        .unwrap();
    hold.lock_shared().unwrap();
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    assert!(
        matches!(&how, Reuse::Fresh(why) if why.contains("still runs") && why.contains("startup cleanup")),
        "{how:?}"
    );
    assert!(old_root.is_dir() && registered(&mgr, &old_root));
    hold.unlock().unwrap();
    mgr.remove(ws).unwrap();
}

/// What a process stopped halfway through a reuse leaves (the scratch folder
/// set aside, the tree locked by a dead owner) is removed by the next
/// startup; the warm pool beside it is kGraf's own and stays.
#[test]
fn startup_removes_a_half_done_reuse_and_keeps_the_warm_pool() {
    let f = fixture();
    {
        let mgr = manager(&f.repo, &f.base);
        let ws = mgr.create(&spec("w1", "HEAD")).unwrap();
        let carry = f.base.join(".scratch/.carry-w2-1-0");
        std::fs::create_dir_all(carry.join("target/debug")).unwrap();
        // The tree as a dead owner left it: its lock names a dead process.
        git(
            &f.repo,
            &["worktree", "unlock", ws.root().to_str().unwrap()],
        );
        let reason = format!("{LOCK_TAG}:pid={}:name=w1", common::dead_pid());
        git(
            &f.repo,
            &[
                "worktree",
                "lock",
                "--reason",
                &reason,
                ws.root().to_str().unwrap(),
            ],
        );
    }
    let pool_dir = f.base.join(WARM_DIR);
    let (pool, _) = WarmPool::open_with(
        &f.base,
        PoolLimits::default(),
        Box::new(|_: &Path| Ok(u64::MAX)),
    )
    .unwrap();
    let build = f.tmp.path().join("released/target");
    std::fs::create_dir_all(&build).unwrap();
    pool.insert(&build, "tc").unwrap();

    let mgr = WorkspaceManager::open(&f.repo, &f.base).unwrap();
    let removed = mgr.startup().unwrap();
    assert!(!f.base.join(".scratch/.carry-w2-1-0").exists());
    assert!(!f.base.join("w1").exists(), "{removed:?}");
    assert!(
        removed.iter().all(|r| !r.path.starts_with(&pool_dir)),
        "{removed:?}"
    );
    assert_eq!(pool.entries().unwrap().len(), 1, "the pool entry stays");
}

// ---- A real build: what a reuse rebuilds ----

/// Run cargo in `dir` with `target` as its build folder; return each
/// package's artifact freshness, by package name.
fn cargo_build(dir: &Path, target: &Path) -> Vec<(String, bool)> {
    let out = std::process::Command::new(env!("CARGO"))
        .current_dir(dir)
        .args(["build", "--offline", "-j", "1", "--message-format=json"])
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_INCREMENTAL", "0")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "cargo build: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.contains("\"reason\":\"compiler-artifact\""))
        .map(|l| {
            let name = l
                .split("\"name\":\"")
                .nth(1)
                .and_then(|r| r.split('"').next())
                .unwrap_or_default()
                .to_owned();
            (name, l.contains("\"fresh\":true"))
        })
        .collect()
}

fn fresh(report: &[(String, bool)], name: &str) -> bool {
    report
        .iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("{name} not built: {report:?}"))
        .1
}

/// A tiny real project: the crate `app` in the repository, and `dep`, a
/// path dependency outside it that stands in for third-party code. After a
/// reuse at a base where `app` changed, `app` is rebuilt and `dep` is not.
#[test]
fn a_reuse_rebuilds_the_project_and_keeps_its_dependencies() {
    let f = fixture();
    let dep = f.tmp.path().join("dep");
    std::fs::create_dir_all(dep.join("src")).unwrap();
    std::fs::write(
        dep.join("Cargo.toml"),
        "[package]\nname = \"dep\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(dep.join("src/lib.rs"), "pub fn one() -> u32 { 1 }\n").unwrap();
    std::fs::write(
        f.repo.join("Cargo.toml"),
        format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\ndep = {{ path = {:?} }}\n\n[workspace]\n",
            dep.display().to_string()
        ),
    )
    .unwrap();
    std::fs::create_dir_all(f.repo.join("src")).unwrap();
    std::fs::write(
        f.repo.join("src/lib.rs"),
        "pub fn two() -> u32 { dep::one() + 1 }\n",
    )
    .unwrap();
    std::fs::write(f.repo.join(".gitignore"), "target/\nCargo.lock\n").unwrap();
    let first = commit_all(&f.repo, "app");
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", &first)).unwrap();
    let cold = cargo_build(old.root(), &workspace_build_dir(&old));
    assert!(!fresh(&cold, "dep") && !fresh(&cold, "app"), "{cold:?}");
    write_stamp(&workspace_build_dir(&old), "tc").unwrap();

    std::fs::write(
        f.repo.join("src/lib.rs"),
        "pub fn two() -> u32 { dep::one() + 2 }\n",
    )
    .unwrap();
    let second = commit_all(&f.repo, "change app");
    let (ws, how) = mgr
        .recycle(old, &spec("w2", &second), &Fixed("tc"))
        .unwrap();
    assert!(
        matches!(
            how,
            Reuse::Reused {
                build_kept: true,
                ..
            }
        ),
        "{how:?}"
    );
    let warm = cargo_build(ws.root(), &workspace_build_dir(&ws));
    assert!(fresh(&warm, "dep"), "the dependency carried over: {warm:?}");
    assert!(!fresh(&warm, "app"), "the project rebuilt: {warm:?}");

    // A second reuse at the same base: no content changed, and the project
    // still rebuilds. (The index is made again, so the reset writes every
    // file; the marking below is shown on its own in
    // `marking_makes_every_source_newer_than_outputs_built_after_checkout`.)
    let (ws2, how) = mgr.recycle(ws, &spec("w3", &second), &Fixed("tc")).unwrap();
    assert!(matches!(how, Reuse::Reused { .. }), "{how:?}");
    let again = cargo_build(ws2.root(), &workspace_build_dir(&ws2));
    assert!(fresh(&again, "dep"), "{again:?}");
    assert!(!fresh(&again, "app"), "marked sources rebuild: {again:?}");
    mgr.remove(ws2).unwrap();
}

// ---- Hardening: what a worker may leave in a released tree ----

/// Index flags survive `reset --hard` and hide content from git. The index
/// is made again, so the content is the base's and later edits are seen.
#[test]
fn index_flags_a_worker_set_never_survive_a_reuse() {
    let f = fixture();
    std::fs::write(f.repo.join("a.txt"), "a\n").unwrap();
    std::fs::write(f.repo.join("b.txt"), "b\n").unwrap();
    let base = commit_all(&f.repo, "two files");
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", &base)).unwrap();
    git(old.root(), &["update-index", "--assume-unchanged", "a.txt"]);
    git(old.root(), &["update-index", "--skip-worktree", "b.txt"]);
    std::fs::write(old.root().join("b.txt"), "tampered\n").unwrap();
    fake_build(&old, "tc");

    let (ws, how) = mgr.recycle(old, &spec("w2", &base), &Fixed("tc")).unwrap();
    assert!(matches!(how, Reuse::Reused { .. }), "{how:?}");
    assert_eq!(
        std::fs::read_to_string(ws.root().join("b.txt")).unwrap(),
        "b\n",
        "the base's content"
    );
    let tags = git(ws.root(), &["ls-files", "-v"]);
    assert!(
        tags.lines().all(|l| l.starts_with("H ")),
        "no flag left: {tags}"
    );
    // The next worker's edits are seen.
    std::fs::write(ws.root().join("a.txt"), "edit\n").unwrap();
    std::fs::write(ws.root().join("b.txt"), "edit\n").unwrap();
    let st = status(ws.root());
    assert!(st.contains("a.txt") && st.contains("b.txt"), "{st}");
    mgr.remove(ws).unwrap();
}

/// A build folder that is a link is never carried into the next attempt.
#[cfg(unix)]
#[test]
fn a_linked_build_folder_is_never_reused() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    let secret = f.tmp.path().join("secret");
    std::fs::create_dir_all(&secret).unwrap();
    std::fs::write(secret.join("key"), "s").unwrap();
    write_stamp(&workspace_build_dir(&old), "tc").unwrap();
    std::os::unix::fs::symlink(&secret, workspace_build_dir(&old)).unwrap();
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    assert!(
        matches!(&how, Reuse::Fresh(why) if why.contains("is a link")),
        "{how:?}"
    );
    assert!(std::fs::symlink_metadata(workspace_build_dir(&ws)).is_err());
    assert!(
        secret.join("key").is_file(),
        "the link's target is untouched"
    );
    mgr.remove(ws).unwrap();
}

/// A tree whose lock names another owner is not this process's to delete:
/// it is left, and a fresh tree is made.
#[test]
fn a_tree_locked_by_another_owner_is_left_in_place() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    let root = old.root().to_path_buf();
    git(&f.repo, &["worktree", "unlock", root.to_str().unwrap()]);
    git(
        &f.repo,
        &[
            "worktree",
            "lock",
            "--reason",
            "someone else's",
            root.to_str().unwrap(),
        ],
    );
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    assert!(
        matches!(&how, Reuse::Fresh(why) if why.contains("not locked by this process")),
        "{how:?}"
    );
    assert!(root.is_dir() && registered(&mgr, &root), "left as it was");
    git(&f.repo, &["worktree", "unlock", root.to_str().unwrap()]);
    mgr.remove(ws).unwrap();
}

/// The rename never unlocks the tree: a crash at any step leaves it locked
/// by this process, which startup cleanup judges by its owner. Observed in
/// the git calls made, and in the lock's new reason.
#[cfg(unix)]
#[test]
fn a_reuse_never_leaves_the_tree_unlocked() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    let real = kgraf_sandbox::git::Git::discover()
        .unwrap()
        .exe()
        .to_path_buf();
    let log = f.tmp.path().join("git.log");
    let script = f.tmp.path().join("git-logged");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
            log.display(),
            real.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mgr =
        WorkspaceManager::open_with_git(&f.repo, &f.base, kgraf_sandbox::git::Git::at(script))
            .unwrap();
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    fake_build(&old, "tc");
    std::fs::write(&log, "").unwrap();
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    assert!(matches!(how, Reuse::Reused { .. }), "{how:?}");
    let calls = std::fs::read_to_string(&log).unwrap();
    assert!(
        !calls.lines().any(|l| l.contains("worktree unlock")),
        "{calls}"
    );
    let entry = mgr
        .list()
        .unwrap()
        .into_iter()
        .find(|e| e.path == ws.root())
        .unwrap();
    let reason = entry.locked.unwrap();
    assert!(reason.ends_with("name=w2"), "{reason}");
    mgr.remove(ws).unwrap();
}

/// A tracked file that shares its inode with another path is refused: the
/// next worker's writes would reach that path too.
#[cfg(unix)]
#[test]
fn a_tracked_file_with_a_second_link_cannot_be_marked() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let ws = mgr.create(&spec("w1", "HEAD")).unwrap();
    std::fs::hard_link(ws.root().join("README"), f.tmp.path().join("outside")).unwrap();
    let err = mgr.mark_sources_changed(&ws).unwrap_err();
    assert!(err.to_string().contains("2 links"), "{err}");
    mgr.remove(ws).unwrap();
}

/// The marking on its own, as a pool seed uses it on a fresh tree: outputs
/// written after the checkout are older than every source once marked.
#[test]
fn marking_makes_every_source_newer_than_outputs_built_after_checkout() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let ws = mgr.create(&spec("w1", "HEAD")).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    fake_build(&ws, "tc");
    let outputs = newest_mtime(&workspace_build_dir(&ws));
    let marked = mgr.mark_sources_changed(&ws).unwrap();
    assert_eq!(marked.files, 2);
    for rel in ["README", ".gitignore"] {
        let time = std::fs::metadata(ws.root().join(rel))
            .unwrap()
            .modified()
            .unwrap();
        assert!(time > outputs, "{rel} is not newer than the outputs");
    }
    assert_eq!(status(ws.root()), "");
    mgr.remove(ws).unwrap();
}

// ---- Round 2: the stamp and keeping a build folder ----

/// A stamp the worker made a link: the reuse never reads through it, and
/// the link's target is untouched.
#[cfg(unix)]
#[test]
fn a_linked_stamp_is_never_read_or_written_at_recycle() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    let build = fake_build(&old, "tc");
    let secret = f.tmp.path().join("authorized_keys");
    std::fs::write(&secret, "tc").unwrap();
    std::fs::remove_file(stamp_path(&build)).unwrap();
    std::os::unix::fs::symlink(&secret, stamp_path(&build)).unwrap();
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    assert!(
        matches!(&how, Reuse::Fresh(why) if why.contains("stamp cannot be read")),
        "{how:?}"
    );
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "tc");
    mgr.remove(ws).unwrap();
}

/// Keeping replaces a linked stamp by a plain one and leaves the link's
/// target untouched; it prunes the folder to cargo's cache.
#[cfg(unix)]
#[test]
fn keeping_a_build_replaces_a_linked_stamp_and_prunes() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let ws = mgr.create(&spec("w1", "HEAD")).unwrap();
    let build = fake_build(&ws, "old");
    std::fs::create_dir_all(build.join("tmp")).unwrap();
    std::fs::write(build.join("tmp/fixture"), "x").unwrap();
    let secret = f.tmp.path().join("authorized_keys");
    std::fs::write(&secret, "ssh-key").unwrap();
    std::fs::remove_file(stamp_path(&build)).unwrap();
    std::os::unix::fs::symlink(&secret, stamp_path(&build)).unwrap();
    let kept = mgr.keep_build(&ws, &Fixed("tc")).unwrap();
    assert!(matches!(kept, KeepBuild::Kept { .. }), "{kept:?}");
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "ssh-key");
    assert!(
        std::fs::symlink_metadata(stamp_path(&build))
            .unwrap()
            .is_file()
    );
    assert_eq!(read_stamp(&build).unwrap().as_deref(), Some("tc"));
    assert!(build.join("debug/deps/libdep.rlib").is_file());
    assert!(!build.join("tmp").exists());
    // No staging folder is left.
    let names: Vec<_> = std::fs::read_dir(f.base.join(".scratch"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["w1".to_owned()]);
    mgr.remove(ws).unwrap();
}

/// A process still running in the tree: nothing is pruned, stamped or
/// moved.
#[cfg(unix)]
#[test]
fn keeping_a_build_under_a_running_process_touches_nothing() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let ws = mgr.create(&spec("w1", "HEAD")).unwrap();
    let build = fake_build(&ws, "old");
    std::fs::create_dir_all(build.join("tmp")).unwrap();
    std::fs::write(build.join("tmp/fixture"), "x").unwrap();
    std::fs::create_dir_all(ws.hold_file().parent().unwrap()).unwrap();
    let hold = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(ws.hold_file())
        .unwrap();
    hold.lock_shared().unwrap();
    let kept = mgr.keep_build(&ws, &Fixed("tc")).unwrap();
    assert!(matches!(kept, KeepBuild::Busy(_)), "{kept:?}");
    assert!(build.join("tmp/fixture").is_file(), "not pruned");
    assert_eq!(read_stamp(&build).unwrap().as_deref(), Some("old"));
    hold.unlock().unwrap();
    mgr.remove(ws).unwrap();
}

/// A folder whose compiler record names another compiler is not kept.
#[test]
fn keeping_refuses_a_build_by_another_compiler() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let ws = mgr.create(&spec("w1", "HEAD")).unwrap();
    let build = fake_build(&ws, "old");
    std::fs::write(build.join(".rustc_info.json"), "commit-hash: other").unwrap();
    let kept = mgr
        .keep_build(&ws, &Fixed("rustc\ncommit-hash: mine\n"))
        .unwrap();
    assert!(
        matches!(&kept, KeepBuild::NotKept(why) if why.contains("another compiler")),
        "{kept:?}"
    );
    mgr.remove(ws).unwrap();
}

/// A name planted in the admin folder where the old lock relabel wrote its
/// temporary file is never written through.
#[cfg(unix)]
#[test]
fn the_lock_relabel_never_writes_through_a_planted_name() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    fake_build(&old, "tc");
    let secret = f.tmp.path().join("secret");
    std::fs::write(&secret, "keep").unwrap();
    let admin = old.admin_dir().unwrap();
    std::os::unix::fs::symlink(
        &secret,
        admin.join(format!("locked.kgraf-{}", std::process::id())),
    )
    .unwrap();
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    assert!(matches!(how, Reuse::Reused { .. }), "{how:?}");
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "keep");
    mgr.remove(ws).unwrap();
}

/// A cargo lock file that is a link is never opened through: the folder is
/// not reused.
#[cfg(unix)]
#[test]
fn a_linked_cargo_lock_is_never_opened() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    let build = fake_build(&old, "tc");
    let secret = f.tmp.path().join("secret");
    std::fs::write(&secret, "keep").unwrap();
    std::os::unix::fs::symlink(&secret, build.join("debug/.cargo-lock")).unwrap();
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    assert!(
        matches!(&how, Reuse::Fresh(why) if why.contains("not a plain file")),
        "{how:?}"
    );
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "keep");
    mgr.remove(ws).unwrap();
}

// ---- Round 3: folders the host cannot delete as they are ----

/// A folder made read-only, as a Go module cache makes its folders.
#[cfg(unix)]
fn read_only_folder(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir.join("mod")).unwrap();
    std::fs::write(dir.join("mod/file"), "x").unwrap();
    std::fs::set_permissions(dir.join("mod"), std::fs::Permissions::from_mode(0o555)).unwrap();
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555)).unwrap();
}

/// A file that no delete can remove without root or the owner's own
/// unflag: immutable, and shared with a path outside (so kGraf never clears
/// the flag). macOS only.
#[cfg(target_os = "macos")]
fn undeletable(dir: &Path, outside: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(outside, "x").unwrap();
    std::fs::hard_link(outside, dir.join("pinned")).unwrap();
    assert!(
        std::process::Command::new("chflags")
            .arg("uchg")
            .arg(outside)
            .status()
            .unwrap()
            .success()
    );
}

#[cfg(target_os = "macos")]
fn unpin(outside: &Path) {
    std::process::Command::new("chflags")
        .arg("nouchg")
        .arg(outside)
        .status()
        .unwrap();
}

/// A read-only folder in the old scratch never undoes a reuse: it is
/// deleted with its permission given back.
#[cfg(unix)]
#[test]
fn a_read_only_folder_in_the_old_scratch_does_not_stop_a_reuse() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    fake_build(&old, "tc");
    read_only_folder(&old.scratch().join("gomodcache"));
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    assert!(
        matches!(&how, Reuse::Reused { leftover: None, .. }),
        "{how:?}"
    );
    let names: Vec<_> = std::fs::read_dir(f.base.join(".scratch"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["w2".to_owned()]);
    mgr.remove(ws).unwrap();
}

/// One that cannot be deleted at all is said, and the reuse stands.
#[cfg(target_os = "macos")]
#[test]
fn an_undeletable_folder_in_the_old_scratch_is_said_and_the_reuse_stands() {
    let f = fixture();
    let mgr = manager(&f.repo, &f.base);
    let old = mgr.create(&spec("w1", "HEAD")).unwrap();
    fake_build(&old, "tc");
    let outside = f.tmp.path().join("outside");
    undeletable(&old.scratch().join("stuck"), &outside);
    let (ws, how) = mgr.recycle(old, &spec("w2", "HEAD"), &Fixed("tc")).unwrap();
    match &how {
        Reuse::Reused {
            leftover: Some(why),
            ..
        } => assert!(why.contains("was not removed"), "{why}"),
        other => panic!("{other:?}"),
    }
    unpin(&outside);
    mgr.remove(ws).unwrap();
}

/// Startup removes a read-only leftover, and says and skips one it cannot
/// remove; it never fails on it, and cleans the rest.
#[cfg(target_os = "macos")]
#[test]
fn startup_says_and_skips_a_folder_it_cannot_delete() {
    use kgraf_sandbox::OrphanCause;
    let f = fixture();
    drop(manager(&f.repo, &f.base));
    let scratch = f.base.join(".scratch");
    read_only_folder(&scratch.join(".carry-w2-1-0"));
    let outside = f.tmp.path().join("outside");
    undeletable(&scratch.join(".keep-w1-1-0"), &outside);
    let mgr = WorkspaceManager::open(&f.repo, &f.base).unwrap();
    let removed = mgr.startup().expect("startup goes on");
    assert!(!scratch.join(".carry-w2-1-0").exists());
    let stuck = removed
        .iter()
        .find(|r| r.path.ends_with(".keep-w1-1-0"))
        .expect("said");
    assert!(
        matches!(&stuck.cause, OrphanCause::NotRemoved { .. }),
        "{removed:?}"
    );
    unpin(&outside);
    assert!(mgr.startup().is_ok());
}
