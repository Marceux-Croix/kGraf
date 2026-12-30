use super::*;

const META: &str = "10f9f1bd73aa4842";

/// A record folder `debug/.fingerprint/app-<META>` holding `lib-app` with
/// `hash` and a record naming one dependency.
fn unit_folder(hash: &str) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let build = tmp.path().join("target");
    let dir = build.join("debug/.fingerprint").join(format!("app-{META}"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(build.join("debug/deps")).unwrap();
    std::fs::write(dir.join("lib-app"), hash).unwrap();
    std::fs::write(
        dir.join("lib-app.json"),
        r#"{"rustc":1,"features":"[]","declared_features":"[]","target":2,"profile":3,
           "path":4,"deps":[[5,"dep",false,100375322247759522]],"local":[],
           "rustflags":[],"config":6,"compile_kind":0}"#,
    )
    .unwrap();
    std::fs::write(dir.join("dep-lib-app"), b"x").unwrap();
    std::fs::write(dir.join("invoked.timestamp"), b"x").unwrap();
    (tmp, build)
}

#[test]
fn a_hash_file_is_the_little_endian_hex_of_the_fingerprint() {
    // Read from a cargo 1.99 build: `a206cbe2d29a6401` in the hash file,
    // 100375322247759522 in a dependent's record.
    assert_eq!(
        parse_fingerprint(b"a206cbe2d29a6401"),
        Some(Some(100_375_322_247_759_522))
    );
    assert_eq!(parse_fingerprint(b""), Some(None));
    assert_eq!(parse_fingerprint(b"a206cbe2d29a640"), None);
    assert_eq!(parse_fingerprint(b"a206cbe2d29a6401\n"), None);
    assert_eq!(parse_fingerprint(b"zz06cbe2d29a6401"), None);
}

#[test]
fn the_metadata_hash_is_found_in_every_output_name_cargo_writes() {
    let m = META;
    for name in [
        format!("libapp-{m}.rlib"),
        format!("libapp-{m}.rmeta"),
        format!("app-{m}"),
        format!("app-{m}.d"),
        format!("app-{m}.app.60ca1c7161ba8c0d-cgu.0.rcgu.o"),
        format!("app-{m}.dSYM"),
        format!("thiserror-impl-{m}"),
        format!("build_script_build-{m}"),
    ] {
        assert_eq!(meta_in_name(&name), Some(m), "{name}");
    }
    for name in [
        "app",
        "libapp.rlib",
        "app.d",
        "x-10f9f1bd73aa484",
        "-10f9f1bd73aa4842",
    ] {
        assert_eq!(meta_in_name(name), None, "{name}");
    }
    assert_eq!(meta_in_name(&format!("x-{}", META.to_uppercase())), None);
    assert_eq!(
        split_meta(&format!("thiserror-impl-{m}")),
        Some(("thiserror-impl", m))
    );
    assert_eq!(split_meta("app"), None);
}

#[test]
fn a_unit_is_read_from_its_records() {
    let (_tmp, build) = unit_folder("a206cbe2d29a6401");
    let units = read_units(&build).unwrap();
    assert_eq!(units.len(), 1);
    let u = &units[0];
    assert_eq!(u.profile_dir, Path::new("debug"));
    assert_eq!((u.package.as_str(), u.meta.as_str()), ("app", META));
    assert_eq!(u.kind, "lib-app");
    assert_eq!(u.fingerprint, Some(100_375_322_247_759_522));
    assert_eq!(u.deps, vec![100_375_322_247_759_522]);
    assert_eq!(
        (u.features.as_str(), u.profile, u.compile_kind),
        ("[]", 3, 0)
    );
}

#[test]
fn a_dirty_unit_has_no_fingerprint() {
    let (_tmp, build) = unit_folder("");
    assert_eq!(read_units(&build).unwrap()[0].fingerprint, None);
}

#[test]
fn a_first_build_that_never_finished_has_no_unit() {
    let (_tmp, build) = unit_folder("");
    let dir = build.join("debug/.fingerprint/bad-0123456789abcdef");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("invoked.timestamp"), b"x").unwrap();
    std::fs::write(dir.join("output-lib-bad"), b"x").unwrap();
    assert_eq!(read_units(&build).unwrap().len(), 1);
}

fn refused(build: &Path, needle: &str) {
    match read_units(build) {
        Err(why) => assert!(why.contains(needle), "{why}"),
        Ok(units) => panic!("read {units:?}"),
    }
}

#[test]
fn a_garbled_hash_file_is_refused() {
    let (_tmp, build) = unit_folder("not a fingerprint");
    refused(&build, "is not a fingerprint");
}

#[test]
fn a_garbled_record_is_refused() {
    let (_tmp, build) = unit_folder("a206cbe2d29a6401");
    let dir = build.join("debug/.fingerprint").join(format!("app-{META}"));
    std::fs::write(dir.join("lib-app.json"), r#"{"deps":"none"}"#).unwrap();
    refused(&build, "is not a fingerprint record");
}

#[test]
fn a_hash_file_without_its_record_is_refused() {
    let (_tmp, build) = unit_folder("a206cbe2d29a6401");
    let dir = build.join("debug/.fingerprint").join(format!("app-{META}"));
    std::fs::remove_file(dir.join("lib-app.json")).unwrap();
    refused(&build, "has no record beside it");
}

#[test]
fn a_record_without_its_hash_file_is_refused() {
    let (_tmp, build) = unit_folder("a206cbe2d29a6401");
    let dir = build.join("debug/.fingerprint").join(format!("app-{META}"));
    std::fs::remove_file(dir.join("lib-app")).unwrap();
    refused(&build, "is missing");
}

#[test]
fn side_files_without_a_record_are_refused() {
    let (_tmp, build) = unit_folder("a206cbe2d29a6401");
    let dir = build.join("debug/.fingerprint").join(format!("app-{META}"));
    std::fs::remove_file(dir.join("lib-app")).unwrap();
    std::fs::remove_file(dir.join("lib-app.json")).unwrap();
    refused(&build, "side files but no record");
}

#[test]
fn a_folder_name_without_a_hash_is_refused() {
    let (_tmp, build) = unit_folder("a206cbe2d29a6401");
    std::fs::create_dir(build.join("debug/.fingerprint/app")).unwrap();
    refused(&build, "is not a unit's record folder");
}

#[test]
fn a_profile_without_records_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("debug/deps")).unwrap();
    refused(tmp.path(), "has no fingerprint records");
    refused(&tmp.path().join("missing"), "cannot be read");
}

#[cfg(unix)]
#[test]
fn a_linked_record_is_refused_and_not_read() {
    let (tmp, build) = unit_folder("a206cbe2d29a6401");
    let dir = build.join("debug/.fingerprint").join(format!("app-{META}"));
    let outside = tmp.path().join("outside.json");
    std::fs::rename(dir.join("lib-app.json"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("lib-app.json")).unwrap();
    refused(&build, "is not a plain file");
    // A linked record folder is refused too.
    let other = tmp.path().join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::remove_file(dir.join("lib-app.json")).unwrap();
    std::fs::rename(&outside, dir.join("lib-app.json")).unwrap();
    std::os::unix::fs::symlink(&other, build.join("debug/.fingerprint/x-0123456789abcdef"))
        .unwrap();
    refused(&build, "is not a real folder");
}

#[test]
fn a_target_triple_s_profiles_are_found() {
    let tmp = tempfile::tempdir().unwrap();
    for p in [
        "debug/deps",
        "x86_64-pc-windows-msvc/release/.fingerprint",
        "tmp/x",
    ] {
        std::fs::create_dir_all(tmp.path().join(p)).unwrap();
    }
    assert_eq!(
        profile_dirs(tmp.path()).unwrap(),
        vec![
            PathBuf::from("debug"),
            Path::new("x86_64-pc-windows-msvc").join("release")
        ]
    );
}
