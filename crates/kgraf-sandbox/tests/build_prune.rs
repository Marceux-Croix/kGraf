//! Pruning a kept build folder, against real cargo builds (the fixture is in
//! `cargo_fixture`): what cargo compiles afterwards is read from its own
//! JSON report, and what was removed from the file system.

mod cargo_fixture;
mod common;

use std::path::{Path, PathBuf};

use cargo_fixture::{
    Project, VEND_VERSIONS, build_app, cargo, listing, metas, project, set_vend, write, write_app,
};
use common::fixture;
use kgraf_sandbox::build_folder::keep_cache_only;
use kgraf_sandbox::build_prune::{Pruned, prune_old_outputs};
use kgraf_sandbox::cargo_fingerprints::read_units;
use kgraf_sandbox::variant_cap::VARIANT_CAP;
use kgraf_sandbox::{
    KeepBuild, ToolchainProbe, WorkspaceManager, WorkspaceSpec, workspace_build_dir,
};

struct Fixed;

impl ToolchainProbe for Fixed {
    fn id(&self, _tree: &Path) -> Result<String, String> {
        Ok("tc".into())
    }
}

fn assert_clean(pruned: &Pruned) -> (u64, u64) {
    match pruned {
        Pruned::Done {
            entries,
            bytes,
            failed: 0,
            error: None,
        } => (*entries, *bytes),
        other => panic!("{other:?}"),
    }
}

/// Build the base state, apply `change` and build, revert to the base and
/// build again (cargo reuses the base variant and does not rewrite its
/// records), then keep the build folder through
/// `WorkspaceManager::keep_build` (reduced, pruned). Building the base state
/// and the changed state afterwards both compile nothing.
fn both_states_stay_after_a_change_and_a_revert(change: impl Fn(&Project)) {
    let p = project();
    let f = fixture();
    let mgr = WorkspaceManager::open(&f.repo, &f.base).unwrap();
    mgr.startup().unwrap();
    let ws = mgr
        .create(&WorkspaceSpec {
            name: "w1",
            base: "HEAD",
            branch: None,
        })
        .unwrap();
    let target = workspace_build_dir(&ws);
    assert!(!build_app(&p, &target).is_empty());
    change(&p);
    assert!(!build_app(&p, &target).is_empty(), "the change rebuilt");
    assert_eq!(metas(&target, "vend").len(), 2, "both variants recorded");
    set_vend(&p, "0.1.0", "[]");
    assert!(
        build_app(&p, &target).is_empty(),
        "the revert reused the base"
    );

    let kept = mgr.keep_build(&ws, &Fixed).unwrap();
    let KeepBuild::Kept { pruned, .. } = kept else {
        panic!("{kept:?}");
    };
    let (entries, bytes) = assert_clean(&pruned);
    eprintln!("pruned {entries} entries, {bytes} bytes");
    let base = build_app(&p, &target);
    assert!(base.is_empty(), "the base state compiles nothing: {base:?}");
    change(&p);
    let changed = build_app(&p, &target);
    assert!(
        changed.is_empty(),
        "the changed state compiles nothing: {changed:?}"
    );
    mgr.remove(ws).unwrap();
}

#[test]
fn a_changed_dependency_version_and_its_revert_both_stay() {
    both_states_stay_after_a_change_and_a_revert(|p| set_vend(p, "0.2.0", "[]"));
}

#[test]
fn a_changed_dependency_feature_and_its_revert_both_stay() {
    both_states_stay_after_a_change_and_a_revert(|p| set_vend(p, "0.1.0", "[\"extra\"]"));
}

/// `app` uses `vend` without its feature and has it as a dev-dependency
/// with it: `cargo build` and `cargo test` build two variants of `app`'s
/// units with one key, both in use.
#[test]
fn build_then_test_with_dev_dependency_features_both_stay() {
    let p = project();
    write_app(
        &p,
        "vend = \"=0.1.0\"\nutil = { path = \"../util\" }\n",
        "vend = { version = \"=0.1.0\", features = [\"extra\"] }\n",
    );
    let build = cargo(&p, &p.target, &["build", "-p", "app"]);
    let test = cargo(&p, &p.target, &["test", "-p", "app", "--no-run"]);
    assert!(!build.is_empty() && !test.is_empty());
    assert!(
        test.iter().any(|id| id.contains("vend")),
        "the test build made a second vend variant: {test:?}"
    );
    keep_cache_only(&p.target).unwrap();
    let pruned = prune_old_outputs(&p.target, p.tmp.path());
    let (entries, bytes) = assert_clean(&pruned);
    eprintln!("pruned {entries} entries, {bytes} bytes");
    let build = cargo(&p, &p.target, &["build", "-p", "app"]);
    assert!(build.is_empty(), "cargo build compiles nothing: {build:?}");
    let test = cargo(&p, &p.target, &["test", "-p", "app", "--no-run"]);
    assert!(test.is_empty(), "cargo test compiles nothing: {test:?}");
}

/// `app` drops its dependency on `util`, still a workspace member: `util`
/// is named only by `app`'s old records, and stays.
#[test]
fn a_dropped_path_dependency_that_is_still_a_member_stays() {
    let p = project();
    assert!(!cargo(&p, &p.target, &["build", "--workspace"]).is_empty());
    write_app(&p, "vend = \"=0.1.0\"\n", "");
    write(
        &p.ws.join("app/src/lib.rs"),
        "pub fn a() -> u32 { vend::v() }\n",
    );
    assert!(!cargo(&p, &p.target, &["build", "--workspace"]).is_empty());
    keep_cache_only(&p.target).unwrap();
    let pruned = prune_old_outputs(&p.target, p.tmp.path());
    let (entries, bytes) = assert_clean(&pruned);
    eprintln!("pruned {entries} entries, {bytes} bytes");
    let again = cargo(&p, &p.target, &["build", "--workspace"]);
    assert!(again.is_empty(), "nothing compiles: {again:?}");
}

/// A folder built once loses nothing.
#[test]
fn a_fresh_build_loses_nothing() {
    let p = project();
    build_app(&p, &p.target);
    keep_cache_only(&p.target).unwrap();
    let before = listing(&p.target);
    let pruned = prune_old_outputs(&p.target, p.tmp.path());
    assert_eq!(assert_clean(&pruned), (0, 0));
    assert_eq!(listing(&p.target), before);
    assert!(build_app(&p, &p.target).is_empty());
}

/// `app` uses `vend` without its feature, `app2` with it, built one after
/// the other: both variants are current, and both stay.
#[test]
fn two_current_feature_variants_of_one_crate_both_survive() {
    let p = project();
    assert!(!cargo(&p, &p.target, &["build", "-p", "app"]).is_empty());
    assert!(!cargo(&p, &p.target, &["build", "-p", "app2"]).is_empty());
    assert_eq!(metas(&p.target, "vend").len(), 2);
    keep_cache_only(&p.target).unwrap();
    let before = listing(&p.target);
    assert_eq!(
        assert_clean(&prune_old_outputs(&p.target, p.tmp.path())),
        (0, 0)
    );
    assert_eq!(listing(&p.target), before);
    assert!(cargo(&p, &p.target, &["build", "-p", "app"]).is_empty());
    assert!(cargo(&p, &p.target, &["build", "-p", "app2"]).is_empty());
}

/// A member whose first build fails leaves a record folder with no record:
/// it is removed, and once fixed only that member compiles.
#[test]
fn what_a_first_build_that_never_finished_left_is_removed() {
    let p = project();
    write(
        &p.ws.join("Cargo.toml"),
        "[workspace]\nmembers = [\"app\", \"app2\", \"util\", \"bad\"]\nresolver = \"2\"\n",
    );
    write(
        &p.ws.join("bad/Cargo.toml"),
        "[package]\nname = \"bad\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&p.ws.join("bad/src/lib.rs"), "pub fn b() -> u32 { nope }\n");
    build_app(&p, &p.target);
    let failed = std::process::Command::new(env!("CARGO"))
        .current_dir(&p.ws)
        .args(["build", "-p", "bad", "--offline", "-j", "1"])
        .env("CARGO_TARGET_DIR", &p.target)
        .env("CARGO_INCREMENTAL", "0")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("CARGO_BUILD_RUSTFLAGS")
        .output()
        .unwrap();
    assert!(!failed.status.success());
    let left: Vec<PathBuf> = listing(&p.target)
        .into_iter()
        .filter(|x| {
            x.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("bad-"))
        })
        .collect();
    assert!(!left.is_empty());
    keep_cache_only(&p.target).unwrap();
    let pruned = prune_old_outputs(&p.target, p.tmp.path());
    let (entries, bytes) = assert_clean(&pruned);
    eprintln!("pruned {entries} entries, {bytes} bytes: {left:?}");
    assert!(entries > 0);
    assert!(
        listing(&p.target).iter().all(|x| !x
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("bad-"))),
        "the leftovers are gone"
    );
    write(&p.ws.join("bad/src/lib.rs"), "pub fn b() -> u32 { 1 }\n");
    let fixed = cargo(&p, &p.target, &["build", "-p", "bad"]);
    assert!(fixed.iter().all(|id| id.contains("/ws/bad#")), "{fixed:?}");
    assert!(build_app(&p, &p.target).is_empty());
}

/// A folder with two `vend` variants, reduced to cargo's cache, and the
/// record folder of one of `app`'s units.
fn with_two_variants() -> (Project, PathBuf) {
    let p = project();
    build_app(&p, &p.target);
    set_vend(&p, "0.2.0", "[]");
    build_app(&p, &p.target);
    keep_cache_only(&p.target).unwrap();
    let unit = read_units(&p.target)
        .unwrap()
        .into_iter()
        .find(|u| u.kind == "lib-app")
        .unwrap();
    let dir = p
        .target
        .join(&unit.profile_dir)
        .join(".fingerprint")
        .join(format!("app-{}", unit.meta));
    (p, dir)
}

fn skipped(p: &Project, needle: &str) {
    let before = listing(&p.target);
    match prune_old_outputs(&p.target, p.tmp.path()) {
        Pruned::Skipped(why) => assert!(why.contains(needle), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(listing(&p.target), before, "nothing removed");
}

#[test]
fn a_garbled_or_missing_record_prunes_nothing_and_says_why() {
    let (p, dir) = with_two_variants();
    // An output no record accounts for, so a prune would remove something.
    let orphan = p.target.join("debug/deps/libgone-0123456789abcdef.rlib");
    std::fs::write(&orphan, b"x").unwrap();
    let hash = std::fs::read(dir.join("lib-app")).unwrap();
    std::fs::write(dir.join("lib-app"), b"forged!").unwrap();
    skipped(&p, "is not a fingerprint");
    std::fs::write(dir.join("lib-app"), &hash).unwrap();

    let record = std::fs::read(dir.join("lib-app.json")).unwrap();
    std::fs::write(dir.join("lib-app.json"), b"{").unwrap();
    skipped(&p, "is not a fingerprint record");
    std::fs::remove_file(dir.join("lib-app.json")).unwrap();
    skipped(&p, "has no record beside it");
    std::fs::write(dir.join("lib-app.json"), &record).unwrap();

    std::fs::remove_file(dir.join("lib-app")).unwrap();
    skipped(&p, "is missing");
    std::fs::write(dir.join("lib-app"), &hash).unwrap();
    // Restored: only the orphan goes.
    assert_eq!(
        assert_clean(&prune_old_outputs(&p.target, p.tmp.path())).0,
        1
    );
    assert!(!orphan.exists());
}

/// Links planted under a hash no record has are moved and removed as links,
/// never followed: what they point at is untouched.
#[cfg(unix)]
#[test]
fn a_planted_link_is_never_followed() {
    use std::os::unix::fs::symlink;
    let (p, _) = with_two_variants();
    let orphan = "0123456789abcdef";
    let outside = p.target.parent().unwrap().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let secret = outside.join("secret");
    std::fs::write(&secret, b"keep").unwrap();
    let debug = p.target.join("debug");
    // Planted after the reduction, as a forged folder could be.
    symlink(&secret, debug.join(format!("deps/evil-{orphan}"))).unwrap();
    symlink(&outside, debug.join(format!("build/evil-{orphan}"))).unwrap();

    let pruned = prune_old_outputs(&p.target, p.tmp.path());
    assert_eq!(assert_clean(&pruned), (2, 0), "links free no bytes");
    assert_eq!(std::fs::read(&secret).unwrap(), b"keep");
    assert!(outside.is_dir());
    assert!(std::fs::symlink_metadata(debug.join(format!("deps/evil-{orphan}"))).is_err());
    assert!(std::fs::symlink_metadata(debug.join(format!("build/evil-{orphan}"))).is_err());
    assert!(build_app(&p, &p.target).is_empty());
}

/// The worker's last build failed: cargo emptied the hash files of the unit
/// that failed and of its dependents. Nothing recorded is removed, and once
/// the error is fixed only the package that failed compiles again.
#[test]
fn a_failed_last_build_keeps_what_its_units_need() {
    let (p, _) = with_two_variants();
    let lib = p.ws.join("app/src/lib.rs");
    let good = std::fs::read_to_string(&lib).unwrap();
    std::fs::write(&lib, "pub fn a() -> u32 { not_defined }\n").unwrap();
    let failed = std::process::Command::new(env!("CARGO"))
        .current_dir(&p.ws)
        .args(["build", "-p", "app", "--offline", "-j", "1"])
        .env("CARGO_TARGET_DIR", &p.target)
        .env("CARGO_INCREMENTAL", "0")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("CARGO_BUILD_RUSTFLAGS")
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(
        read_units(&p.target)
            .unwrap()
            .iter()
            .any(|u| u.fingerprint.is_none()),
        "cargo marked a unit dirty"
    );
    keep_cache_only(&p.target).unwrap();
    let pruned = prune_old_outputs(&p.target, p.tmp.path());
    assert_eq!(assert_clean(&pruned), (0, 0));
    std::fs::write(&lib, good).unwrap();
    let rebuilt = build_app(&p, &p.target);
    assert!(!rebuilt.is_empty());
    assert!(
        rebuilt.iter().all(|id| id.contains("/ws/app#")),
        "only app compiles again: {rebuilt:?}"
    );
}

/// `app` built against each `vend` version in turn: the [`VARIANT_CAP`]
/// newest variants of `vend` and of `app` stay, the older ones and what was
/// built against them go. The newest states build with nothing compiled;
/// the oldest compiles `vend` and `app` again.
#[test]
fn variants_past_the_cap_are_removed_and_the_newest_stay() {
    let p = project();
    for v in VEND_VERSIONS {
        set_vend(&p, v, "[]");
        assert!(!build_app(&p, &p.target).is_empty());
    }
    let before = metas(&p.target, "vend").len();
    assert_eq!(before, VEND_VERSIONS.len());
    keep_cache_only(&p.target).unwrap();
    let (entries, bytes) = assert_clean(&prune_old_outputs(&p.target, p.tmp.path()));
    assert!(entries > 0 && bytes > 0, "{entries} entries, {bytes} bytes");
    assert_eq!(metas(&p.target, "vend").len(), VARIANT_CAP);
    for v in &VEND_VERSIONS[VEND_VERSIONS.len() - VARIANT_CAP..] {
        set_vend(&p, v, "[]");
        let built = build_app(&p, &p.target);
        assert!(built.is_empty(), "vend {v} kept: {built:?}");
    }
    set_vend(&p, VEND_VERSIONS[0], "[]");
    let built = build_app(&p, &p.target);
    for pkg in ["vend", "app"] {
        assert!(
            built.iter().any(|id| id.contains(pkg)),
            "{pkg} compiled again: {built:?}"
        );
    }
}
