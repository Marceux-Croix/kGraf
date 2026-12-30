use super::*;

#[test]
fn a_toolchain_file_change_changes_the_id() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    let tree = tmp.path().join("tree");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&tree).unwrap();
    let probe = RustToolchain::new(&repo);
    let bare = probe.id(&tree).unwrap();
    std::fs::write(
        tree.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"1.80\"\n",
    )
    .unwrap();
    let pinned = probe.id(&tree).unwrap();
    assert_ne!(bare, pinned);
    assert!(pinned.contains("channel = \"1.80\""), "{pinned}");
    // The same bytes give the same id.
    assert_eq!(pinned, probe.id(&tree).unwrap());
}

/// A toolchain file that is a link is recorded as one and never read
/// through: its target is the worker's choice.
#[cfg(unix)]
#[test]
fn a_linked_toolchain_file_is_not_followed() {
    let tmp = tempfile::tempdir().unwrap();
    let tree = tmp.path().join("tree");
    std::fs::create_dir_all(&tree).unwrap();
    std::fs::write(tmp.path().join("secret"), "do not read").unwrap();
    std::os::unix::fs::symlink(tmp.path().join("secret"), tree.join("rust-toolchain")).unwrap();
    let text = toolchain_files(&tree).unwrap();
    assert_eq!(text, "rust-toolchain: not a plain file\n");
}

#[test]
fn a_stamp_is_written_beside_its_build_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let build = tmp.path().join("scratch/target");
    std::fs::create_dir_all(&build).unwrap();
    assert_eq!(read_stamp(&build).unwrap(), None);
    write_stamp(&build, "id-1").unwrap();
    assert_eq!(read_stamp(&build).unwrap().as_deref(), Some("id-1"));
    assert_eq!(
        stamp_path(&build),
        tmp.path().join("scratch").join(STAMP_FILE)
    );
}

/// A stamp the worker made a link is replaced, never written through, and
/// never read through.
#[cfg(unix)]
#[test]
fn a_linked_stamp_is_replaced_and_never_followed() {
    let tmp = tempfile::tempdir().unwrap();
    let build = tmp.path().join("scratch/target");
    std::fs::create_dir_all(&build).unwrap();
    let secret = tmp.path().join("authorized_keys");
    std::fs::write(&secret, "ssh-key").unwrap();
    std::os::unix::fs::symlink(&secret, stamp_path(&build)).unwrap();
    assert!(read_stamp(&build).is_err(), "never read through a link");
    write_stamp(&build, "id").unwrap();
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "ssh-key");
    assert!(
        std::fs::symlink_metadata(stamp_path(&build))
            .unwrap()
            .is_file()
    );
    assert_eq!(read_stamp(&build).unwrap().as_deref(), Some("id"));
}

struct Fixed(&'static str);

impl ToolchainProbe for Fixed {
    fn id(&self, _tree: &Path) -> Result<String, String> {
        Ok(self.0.to_owned())
    }
}

#[test]
fn the_builder_check_compares_skips_and_refuses() {
    let tmp = tempfile::tempdir().unwrap();
    let build = tmp.path().join("target");
    std::fs::create_dir_all(&build).unwrap();
    let probe = Fixed("rustc\ncommit-hash: abc\n");
    // Nothing to compare: a note, not a refusal.
    assert!(built_by(&build, tmp.path(), &probe).unwrap().is_some());
    std::fs::write(
        build.join(".rustc_info.json"),
        "{\"stdout\":\"commit-hash: abc\\n\"}",
    )
    .unwrap();
    assert_eq!(built_by(&build, tmp.path(), &probe).unwrap(), None);
    std::fs::write(
        build.join(".rustc_info.json"),
        "{\"stdout\":\"commit-hash: zzz\"}",
    )
    .unwrap();
    assert!(built_by(&build, tmp.path(), &probe).is_err());
    // An unknown commit cannot be compared: a note, never a refusal.
    std::fs::write(build.join(".rustc_info.json"), "commit-hash: unknown").unwrap();
    let unknown = Fixed("rustc\ncommit-hash: unknown\n");
    let note = built_by(&build, tmp.path(), &unknown).unwrap();
    assert!(note.is_some_and(|n| n.contains("no commit")));
}

/// A tree that pins another toolchain than the checkout cannot be named by
/// the checkout's compiler: the check is skipped with a note.
#[test]
fn a_tree_pinning_another_toolchain_is_not_checked_by_the_checkout_compiler() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    let tree = tmp.path().join("tree");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&tree).unwrap();
    std::fs::write(
        tree.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"1.70\"\n",
    )
    .unwrap();
    let probe = RustToolchain::new(&repo);
    assert!(
        matches!(probe.compiler(&tree), Compiler::Unnamed(why) if why.contains("pins another"))
    );
    let build = tmp.path().join("target");
    std::fs::create_dir_all(&build).unwrap();
    std::fs::write(build.join(".rustc_info.json"), "commit-hash: other").unwrap();
    let note = built_by(&build, &tree, &probe).unwrap();
    assert!(note.is_some_and(|n| n.contains("pins another")));
}
