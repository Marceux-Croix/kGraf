//! Build sizes and the host's disk probe, on real folders.

use crate::build_sizes::{BuildSizes, HostDiskProbe, SCRATCH_DIR, tree_bytes};
use kgraf_orchestrator::disk_admission::DiskProbe;
use kgraf_sandbox::warm_pool::WARM_DIR;
use kgraf_sandbox::{WorkspaceManager, WorkspaceSpec, workspace_build_dir};
use std::path::Path;
use std::sync::Arc;

#[test]
fn the_estimate_is_the_newest_entry_else_the_largest_released() {
    let sizes = BuildSizes::default();
    assert_eq!(sizes.estimate(), None, "nothing measured");
    sizes.note_released(10);
    sizes.note_released(30);
    sizes.note_released(20);
    assert_eq!(sizes.estimate(), Some(30), "the largest released");
    sizes.note_entry(7);
    assert_eq!(sizes.estimate(), Some(7), "the newest pool entry wins");
}

#[test]
fn a_folder_is_measured_without_following_a_link() {
    let dir = tempfile::tempdir().expect("dir");
    let big = dir.path().join("elsewhere");
    std::fs::create_dir_all(&big).expect("mkdir");
    std::fs::write(big.join("huge"), vec![1u8; 1 << 20]).expect("write");
    let tree = dir.path().join("tree");
    std::fs::create_dir_all(tree.join("a/b")).expect("mkdir");
    std::fs::write(tree.join("a/b/f"), vec![1u8; 8192]).expect("write");
    let alone = tree_bytes(&tree);
    assert!(alone >= 8192, "{alone}");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&big, tree.join("link")).expect("link");
        assert_eq!(tree_bytes(&tree), alone + link_bytes(&tree.join("link")));
        assert!(tree_bytes(&tree) < (1 << 20), "the link was followed");
    }
    assert_eq!(tree_bytes(&dir.path().join("missing")), 0);
}

#[cfg(unix)]
fn link_bytes(link: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(link).expect("meta").blocks() * 512
}

fn probe_in(base: &Path) -> HostDiskProbe {
    HostDiskProbe::new(base.to_path_buf(), Arc::new(BuildSizes::default()))
}

#[test]
fn free_space_is_read_from_the_nearest_existing_folder() {
    let dir = tempfile::tempdir().expect("dir");
    let probe = probe_in(&dir.path().join("not/made/yet"));
    assert!(probe.free_bytes().expect("free") > 0);
}

/// The host's literal scratch folder name is the sandbox's: a live workspace's
/// build folder is counted where the sandbox puts it, and a link or a stray
/// file is not a build folder.
#[test]
fn live_build_folders_are_counted_where_the_sandbox_makes_them() {
    let dir = tempfile::tempdir().expect("dir");
    let root = dir.path().join("repo");
    std::fs::create_dir_all(&root).expect("mkdir");
    for args in [
        &["init", "-q", "-b", "main"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "i",
        ],
    ] {
        let out = std::process::Command::new("git")
            .current_dir(&root)
            .args(args)
            .output()
            .expect("git");
        assert!(out.status.success());
    }
    let base = dir.path().join("ws");
    let manager = WorkspaceManager::open(&root, &base).expect("manager");
    let probe = probe_in(&base);
    assert_eq!(probe.live_build_folders(), 0);
    let ws = manager
        .create(&WorkspaceSpec {
            name: "w-1",
            base: "HEAD",
            branch: None,
        })
        .expect("workspace");
    let build = workspace_build_dir(&ws);
    // The sandbox canonicalizes the base (a temp folder may be a link).
    let canonical = kgraf_core::plain_path::canonicalize(&base).expect("base");
    assert_eq!(
        build,
        canonical
            .join(SCRATCH_DIR)
            .join("w-1")
            .join(kgraf_sandbox::BUILD_DIR)
    );
    assert_eq!(probe.live_build_folders(), 0, "no build folder yet");
    std::fs::create_dir_all(&build).expect("mkdir");
    assert_eq!(probe.live_build_folders(), 1);
    #[cfg(unix)]
    {
        let other = base.join(SCRATCH_DIR).join("w-2");
        std::fs::create_dir_all(&other).expect("mkdir");
        std::os::unix::fs::symlink(dir.path(), other.join(kgraf_sandbox::BUILD_DIR)).expect("link");
        assert_eq!(
            probe.live_build_folders(),
            1,
            "a link is not a build folder"
        );
    }
}

#[test]
fn the_newest_pool_entry_is_measured_in_the_background() {
    let dir = tempfile::tempdir().expect("dir");
    let base = dir.path().to_path_buf();
    let sizes = Arc::new(BuildSizes::default());
    // No pool: nothing is spawned and nothing is estimated.
    sizes.measure_pool_in_background(&base);
    assert_eq!(sizes.estimate(), None);

    let warm = base.join(WARM_DIR);
    for (name, bytes) in [("entry-100-1-0", 4096usize), ("entry-200-1-1", 40960)] {
        let build = warm.join(name).join("build");
        std::fs::create_dir_all(&build).expect("mkdir");
        std::fs::write(build.join("f"), vec![1u8; bytes]).expect("write");
    }
    // An unfinished entry is not an entry.
    std::fs::create_dir_all(warm.join("incoming-9-9")).expect("mkdir");
    sizes.measure_pool_in_background(&base);
    let started = std::time::Instant::now();
    while sizes.estimate().is_none() && started.elapsed() < std::time::Duration::from_secs(20) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let estimate = sizes.estimate().expect("measured");
    assert!(
        estimate >= 40960,
        "the newest entry, not the older: {estimate}"
    );
    assert!(estimate < 4096 + 40960 + 8192, "{estimate}");
}

/// The host's admission counts disk: a build folder as large as the volume
/// leaves room for one work item at a time, never fewer.
#[test]
fn the_hosts_admission_counts_disk_with_the_measured_size() {
    let dir = tempfile::tempdir().expect("dir");
    let free = kgraf_sandbox::free_bytes(dir.path()).expect("free");
    if free < 9 * 1024 * 1024 * 1024 {
        // Under the hard floor the first admission is held, which another
        // test covers; this one needs room for one.
        return;
    }
    let admission =
        kgraf_orchestrator::Admission::new(kgraf_orchestrator::Limits::new(4, 8).expect("limits"));
    let sizes = crate::build_sizes::count_disk_in_admission(&admission, dir.path());
    sizes.note_released(u64::MAX / 4);
    let first = admission.gate().try_admit(1).expect("one is allowed");
    let refused = admission.gate().try_admit(1).expect_err("disk allows one");
    assert!(
        matches!(
            refused,
            kgraf_orchestrator::Refusal::DiskLimit { allowed: 1, .. }
        ),
        "{refused:?}"
    );
    admission.gate().release(first);
}
