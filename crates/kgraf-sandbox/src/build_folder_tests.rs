use super::*;
use std::path::PathBuf;

fn touch(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"x").unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_is_not_a_real_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("real");
    std::fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, tmp.path().join("link")).unwrap();
    assert!(is_real_dir(&real));
    assert!(!is_real_dir(&tmp.path().join("link")));
    assert!(!is_real_dir(&tmp.path().join("missing")));
}

#[test]
fn only_cargo_s_cache_folders_are_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let b = tmp.path().join("target");
    let keep: Vec<PathBuf> = [
        "debug/deps/libdep.rlib",
        "debug/build/dep-1/out/gen.rs",
        "debug/.fingerprint/dep-1/lib-dep",
        "debug/incremental/app-1/s",
        "release/deps/libdep.rlib",
        ".rustc_info.json",
        "aarch64-apple-darwin/debug/deps/libdep.rlib",
    ]
    .iter()
    .map(|p| b.join(p))
    .collect();
    let drop: Vec<PathBuf> = [
        "tmp/fixture.txt",
        "doc/index.html",
        "criterion/report.html",
        "nextest/archive",
        "debug/app",
        "debug/examples/ex",
        "debug/libapp.d",
        "CACHEDIR.TAG",
        "aarch64-apple-darwin/debug/app",
        "aarch64-apple-darwin/notes.txt",
    ]
    .iter()
    .map(|p| b.join(p))
    .collect();
    for p in keep.iter().chain(&drop) {
        touch(p);
    }
    keep_cache_only(&b).unwrap();
    for p in &keep {
        assert!(p.is_file(), "kept: {}", p.display());
    }
    for p in &drop {
        assert!(!p.exists(), "dropped: {}", p.display());
    }
}

#[cfg(unix)]
#[test]
fn links_inside_a_kept_folder_are_removed_not_followed() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("secret");
    touch(&outside.join("key"));
    let b = tmp.path().join("target");
    touch(&b.join("debug/deps/libdep.rlib"));
    std::os::unix::fs::symlink(&outside, b.join("debug/deps/link")).unwrap();
    std::os::unix::fs::symlink(&outside, b.join("debug/build")).unwrap();
    keep_cache_only(&b).unwrap();
    assert!(std::fs::symlink_metadata(b.join("debug/deps/link")).is_err());
    assert!(std::fs::symlink_metadata(b.join("debug/build")).is_err());
    assert!(
        outside.join("key").is_file(),
        "the link's target is untouched"
    );
}

/// A folder without write permission, holding a file with the user
/// immutable flag on macOS, is still deleted.
#[cfg(unix)]
#[test]
fn a_tree_with_no_write_permission_or_user_flags_is_deleted() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let tree = tmp.path().join("tree");
    let locked = tree.join("a/b");
    touch(&locked.join("f"));
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("chflags")
            .arg("uchg")
            .arg(locked.join("f"))
            .status()
            .unwrap();
        assert!(status.success());
    }
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    std::fs::set_permissions(tree.join("a"), std::fs::Permissions::from_mode(0o500)).unwrap();
    // A plain delete fails here (unless running as root).
    let plain = std::fs::remove_dir_all(&tree);
    if plain.is_ok() {
        return;
    }
    remove_tree(&tree).unwrap();
    assert!(!tree.exists());
    remove_tree(&tree).unwrap();
}

/// A file outside the tree hard-linked into it keeps its mode and flags:
/// only folders get their permission back.
#[cfg(unix)]
#[test]
fn a_hard_linked_read_only_file_keeps_its_mode_and_flags() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("host-file");
    std::fs::write(&outside, b"host").unwrap();
    std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o444)).unwrap();
    let tree = tmp.path().join("tree");
    let inner = tree.join("a");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::hard_link(&outside, inner.join("linked")).unwrap();
    std::fs::set_permissions(&inner, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::remove_dir_all(&tree).is_ok() {
        return; // running as root
    }
    remove_tree(&tree).unwrap();
    assert!(!tree.exists());
    let meta = std::fs::metadata(&outside).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o444, "mode unchanged");
    assert_eq!(meta.nlink(), 1);
    #[cfg(target_os = "macos")]
    {
        // With the user immutable flag set, the flag stays and the delete
        // fails: kGraf never clears it on a shared file.
        use std::os::macos::fs::MetadataExt as _;
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::hard_link(&outside, inner.join("linked")).unwrap();
        let ok = std::process::Command::new("chflags")
            .arg("uchg")
            .arg(&outside)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        assert!(remove_tree(&tree).is_err());
        let flags = std::fs::metadata(&outside).unwrap();
        assert_ne!(flags.st_flags() & 0x2, 0, "uchg stays on the shared file");
        std::process::Command::new("chflags")
            .arg("nouchg")
            .arg(&outside)
            .status()
            .unwrap();
        remove_tree(&tree).unwrap();
    }
}

/// A FIFO (or socket) in a kept cache folder is removed: copied into the
/// next tree, it would hang the next tool that reads it.
#[cfg(unix)]
#[test]
fn a_fifo_in_a_kept_cache_folder_is_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let b = tmp.path().join("target");
    touch(&b.join("debug/deps/libdep.rlib"));
    let fifo = b.join("debug/deps/pipe");
    let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    // SAFETY: a valid C path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o644) }, 0);
    keep_cache_only(&b).unwrap();
    assert!(std::fs::symlink_metadata(&fifo).is_err());
    assert!(b.join("debug/deps/libdep.rlib").is_file());
}
