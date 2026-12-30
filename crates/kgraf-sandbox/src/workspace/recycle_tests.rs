use super::*;

#[test]
fn a_cargo_lock_file_left_unheld_is_not_a_live_build() {
    let tmp = tempfile::tempdir().unwrap();
    let build = tmp.path().join("target");
    std::fs::create_dir_all(build.join("debug")).unwrap();
    std::fs::write(build.join("debug/.cargo-lock"), b"").unwrap();
    assert_eq!(held_build_lock(&build).unwrap(), None);
    assert_eq!(held_build_lock(&tmp.path().join("none")).unwrap(), None);
}

#[test]
fn a_held_cargo_lock_under_a_target_triple_is_a_live_build() {
    let tmp = tempfile::tempdir().unwrap();
    let build = tmp.path().join("target");
    let profile = build.join("aarch64-apple-darwin/debug");
    std::fs::create_dir_all(&profile).unwrap();
    let lock = profile.join(".cargo-lock");
    std::fs::write(&lock, b"").unwrap();
    // A second open file description, as another process's build holds it.
    let holder = std::fs::OpenOptions::new().write(true).open(&lock).unwrap();
    holder.lock().unwrap();
    assert_eq!(held_build_lock(&build).unwrap(), Some(lock.clone()));
    holder.unlock().unwrap();
    assert_eq!(held_build_lock(&build).unwrap(), None);
}

#[test]
fn a_git_lock_in_the_admin_directory_is_found() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(leftover_git_lock(tmp.path()), None);
    std::fs::write(tmp.path().join("index.lock"), b"").unwrap();
    assert_eq!(
        leftover_git_lock(tmp.path()),
        Some(tmp.path().join("index.lock"))
    );
}
