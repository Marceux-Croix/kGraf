//! `kgraf worker` seeding a segment's build folder from the project's warm
//! pool: real git in a temp repository, the sandbox's pool underneath, an
//! injected toolchain probe, free-space reading and backend.

use super::run::SegmentPlan;
use super::workspace::{Segment, open, open_with};
use crate::workspace_reuse::PoolSource;
use kgraf_sandbox::warm_pool::{PoolLimits, WARM_DIR};
use kgraf_sandbox::{Identity, MergeBack, ToolchainProbe, WarmPool, WorkspaceManager};
use kgraf_tools::ShellTool;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Id(String);

impl ToolchainProbe for Id {
    fn id(&self, _tree: &Path) -> Result<String, String> {
        Ok(format!("rustc\ncommit-hash: {}\n", self.0))
    }
}

struct Fixture {
    dir: tempfile::TempDir,
    base: PathBuf,
    manager: Arc<WorkspaceManager>,
    merge_back: MergeBack,
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("dir");
    let root = dir.path().join("repo");
    let base = dir.path().join("ws");
    std::fs::create_dir_all(root.join("src")).expect("mkdir");
    git(&root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join("src/lib.rs"), "pub fn f() {}\n").expect("write");
    git(&root, &["add", "."]);
    git(
        &root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "init",
        ],
    );
    git(&root, &["branch", "kgraf/r-1", "HEAD"]);
    let manager = Arc::new(WorkspaceManager::open(&root, &base).expect("manager"));
    let merge_back = MergeBack::open(
        manager.clone(),
        "kgraf/r-1",
        Identity {
            name: "Test Owner".into(),
            email: "owner@example.invalid".into(),
        },
    )
    .expect("merge-back");
    Fixture {
        dir,
        base,
        manager,
        merge_back,
    }
}

fn plan(name: &str) -> SegmentPlan {
    SegmentPlan {
        name: name.into(),
        start: "main".into(),
        resume: false,
        recovered: None,
    }
}

fn source(f: &Fixture, id: &str, confinement: Result<(), String>) -> PoolSource {
    let base = f.base.clone();
    PoolSource {
        toolchain: Box::new(Id(id.to_owned())),
        open_pool: Box::new(move || {
            WarmPool::open_with(
                &base,
                PoolLimits {
                    max_entries: 2,
                    min_free_bytes: 1000,
                },
                Box::new(|_: &Path| Ok(u64::MAX)),
            )
        }),
        confinement,
    }
}

/// Put one build folder made with toolchain `id` into the project's pool.
/// `false`: this file system makes no clones, so the pool takes nothing and
/// the test has nothing to check.
fn pool_one(f: &Fixture, id: &str) -> bool {
    std::fs::create_dir_all(&f.base).expect("mkdir");
    if kgraf_sandbox::warm_pool::clone_works(&f.base).is_err() {
        return false;
    }
    let build = f.dir.path().join("built/target");
    std::fs::create_dir_all(build.join("debug/deps")).expect("mkdir");
    std::fs::write(build.join("debug/deps/libdep.rlib"), "warm").expect("write");
    let (pool, _) = WarmPool::open_with(
        &f.base,
        PoolLimits {
            max_entries: 2,
            min_free_bytes: 1000,
        },
        Box::new(|_: &Path| Ok(u64::MAX)),
    )
    .expect("pool");
    let stamp = Id(id.to_owned()).id(Path::new(".")).expect("id");
    pool.insert(&build, &stamp).expect("insert");
    assert!(f.base.join(WARM_DIR).is_dir());
    true
}

fn target_of(segment: &Segment) -> PathBuf {
    ShellTool::target_dir(segment.workspace())
}

#[test]
fn a_segment_with_no_warm_target_seeds_from_a_pool_entry() {
    let f = fixture();
    if !pool_one(&f, "h1") {
        return;
    }
    let segment = open_with(
        &f.manager,
        &f.merge_back,
        &plan("w-1"),
        None,
        &source(&f, "h1", Ok(())),
    )
    .expect("open");
    let target = target_of(&segment);
    assert_eq!(
        std::fs::read_to_string(target.join("debug/deps/libdep.rlib")).expect("cloned"),
        "warm"
    );
    assert!(segment.seeded.is_some());
    let note = segment.seed_note.as_deref().expect("said");
    assert!(note.contains("cloned from the warm pool"), "{note}");
    // The project's own sources are marked changed so they rebuild (the
    // repository has one tracked file).
    assert!(note.contains("1 sources marked changed"), "{note}");
    // And they are newer than the outputs.
    let source = std::fs::metadata(segment.workspace().root().join("src/lib.rs"))
        .and_then(|m| m.modified())
        .expect("mtime");
    let output = std::fs::metadata(target.join("debug/deps/libdep.rlib"))
        .and_then(|m| m.modified())
        .expect("mtime");
    assert!(source > output, "sources are newer than the cloned outputs");
}

#[test]
fn a_toolchain_mismatch_builds_cold_and_says_why() {
    let f = fixture();
    if !pool_one(&f, "h1") {
        return;
    }
    let segment = open_with(
        &f.manager,
        &f.merge_back,
        &plan("w-1"),
        None,
        &source(&f, "h2", Ok(())),
    )
    .expect("open");
    assert!(segment.seeded.is_none());
    assert!(!target_of(&segment).exists(), "no build folder was seeded");
    let note = segment.seed_note.as_deref().expect("said");
    assert!(
        note.contains("builds cold") && note.contains("none of the 1 warm build folders"),
        "{note}"
    );
}

#[test]
fn a_partial_backend_never_seeds() {
    let f = fixture();
    if !pool_one(&f, "h1") {
        return;
    }
    let segment = open_with(
        &f.manager,
        &f.merge_back,
        &plan("w-1"),
        None,
        &source(&f, "h1", Err("the backend (test) is partial".into())),
    )
    .expect("open");
    assert!(segment.seeded.is_none());
    assert!(!target_of(&segment).exists());
    let note = segment.seed_note.as_deref().expect("said");
    assert!(
        note.contains("builds cold") && note.contains("is partial"),
        "{note}"
    );
    assert_eq!(
        std::fs::read_dir(f.base.join(WARM_DIR))
            .expect("pool")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("entry-"))
            .count(),
        1,
        "the pool entry is untouched"
    );
}

#[test]
fn a_given_warm_target_is_used_and_the_pool_is_not_asked() {
    let f = fixture();
    if !pool_one(&f, "h1") {
        return;
    }
    let warm = f.dir.path().join("mine");
    std::fs::create_dir_all(warm.join("debug")).expect("mkdir");
    std::fs::write(warm.join("debug/own"), "mine").expect("write");
    let segment = open_with(
        &f.manager,
        &f.merge_back,
        &plan("w-1"),
        Some(&warm),
        &source(&f, "h1", Ok(())),
    )
    .expect("open");
    assert!(segment.seeded.is_some());
    assert!(segment.seed_note.is_none());
    assert!(target_of(&segment).join("debug/own").is_file());
    assert!(!target_of(&segment).join("debug/deps/libdep.rlib").exists());
}

#[test]
fn a_project_with_no_pool_builds_cold_as_before() {
    let f = fixture();
    let segment = open_with(
        &f.manager,
        &f.merge_back,
        &plan("w-1"),
        None,
        &source(&f, "h1", Ok(())),
    )
    .expect("open");
    assert!(segment.seeded.is_none() && segment.seed_note.is_none());
    assert!(!f.base.join(WARM_DIR).exists(), "no pool is made by a seed");
    // The public entry point reads the same: no pool, no seed.
    let again = open(&f.manager, &f.merge_back, &plan("w-2"), None).expect("open");
    assert!(again.seeded.is_none());
}
