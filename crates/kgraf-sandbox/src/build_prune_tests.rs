use super::*;
use crate::cargo_fingerprints::{MAX_DEPS_PER_UNIT, MAX_RECORD};

/// A unit with metadata hash `meta`, fingerprint `fp` (0: dirty), naming
/// `deps`.
fn unit(pkg: &str, kind: &str, meta: &str, fp: u64, deps: &[u64]) -> Unit {
    Unit {
        profile_dir: PathBuf::from("debug"),
        package: pkg.into(),
        meta: meta.into(),
        kind: kind.into(),
        fingerprint: (fp != 0).then_some(fp),
        deps: deps.to_vec(),
        features: "[]".into(),
        profile: 1,
        compile_kind: 0,
        stamp: None,
    }
}

fn metas(units: &[Unit]) -> Vec<String> {
    let mut v: Vec<String> = current_metas(units).unwrap().into_iter().collect();
    v.sort();
    v
}

/// Old and new variants of one key, a dependency named only by a variant
/// nothing names, a dirty unit and a dependency named by nothing: all are
/// current.
#[test]
fn every_recorded_variant_is_current() {
    let units = [
        unit("dep", "lib-dep", "d1", 11, &[]),
        unit("app", "bin-app", "a1", 21, &[11]),
        unit("dep", "lib-dep", "d2", 12, &[]),
        unit("app", "bin-app", "a2", 22, &[12]),
        unit("app", "lib-app", "l1", 0, &[99]),
        unit("gone", "lib-gone", "g1", 31, &[]),
    ];
    assert_eq!(metas(&units), ["a1", "a2", "d1", "d2", "g1", "l1"]);
}

#[test]
fn two_units_with_one_fingerprint_are_refused() {
    let units = [
        unit("app", "bin-app", "a1", 21, &[]),
        unit("app", "bin-app", "a2", 21, &[]),
    ];
    let why = current_metas(&units).unwrap_err();
    assert!(why.contains("two units hold one fingerprint"), "{why}");
    // Dirty units hold none, so any number of them is fine.
    let dirty = [
        unit("app", "bin-app", "a1", 0, &[]),
        unit("app", "bin-app", "a2", 0, &[]),
    ];
    assert_eq!(metas(&dirty), ["a1", "a2"]);
}

/// Many record folders sharing one fingerprint, each naming it many times:
/// refused after one pass over the units, with no walk.
#[test]
fn many_shared_fingerprints_are_refused_without_a_walk() {
    let deps = vec![7u64; MAX_DEPS_PER_UNIT];
    let units: Vec<Unit> = (0..400)
        .map(|i| unit("app", "bin-app", &format!("{i:016x}"), 7, &deps))
        .collect();
    let started = std::time::Instant::now();
    let why = current_metas(&units).unwrap_err();
    assert!(why.contains("two units hold one fingerprint"), "{why}");
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

/// Record folders written to disk: `n` units, each naming `deps` copies of
/// one fingerprint.
fn records(n: usize, deps: usize, record_bytes: usize) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let list = vec!["[1,\"d\",false,7]"; deps].join(",");
    let mut json =
        format!("{{\"features\":\"[]\",\"profile\":1,\"compile_kind\":0,\"deps\":[{list}]}}");
    if json.len() < record_bytes {
        json.push_str(&" ".repeat(record_bytes - json.len()));
    }
    for i in 0..n {
        let dir = tmp
            .path()
            .join(format!("debug/.fingerprint/app-{:016x}", i + 1));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bin-app"), format!("{:016x}", i + 100)).unwrap();
        std::fs::write(dir.join("bin-app.json"), &json).unwrap();
    }
    tmp
}

#[test]
fn a_record_naming_too_many_dependencies_is_refused() {
    let tmp = records(1, MAX_DEPS_PER_UNIT + 1, 0);
    let why = read_units(tmp.path()).unwrap_err();
    assert!(why.contains("names more than"), "{why}");
    let tmp = records(1, MAX_DEPS_PER_UNIT, 0);
    assert_eq!(read_units(tmp.path()).unwrap().len(), 1);
}

#[test]
fn a_record_over_the_size_cap_is_refused() {
    let tmp = records(1, 1, MAX_RECORD as usize + 1);
    let why = read_units(tmp.path()).unwrap_err();
    assert!(why.contains("is over"), "{why}");
    let tmp = records(1, 1, MAX_RECORD as usize);
    assert_eq!(read_units(tmp.path()).unwrap().len(), 1);
}

#[test]
fn old_entries_are_found_by_the_hash_in_their_names_records_first() {
    let tmp = tempfile::tempdir().unwrap();
    let b = tmp.path();
    let old = "0000000000000001";
    let cur = "0000000000000002";
    for p in [
        format!("debug/deps/libdep-{old}.rlib"),
        format!("debug/deps/dep-{old}.d"),
        format!("debug/deps/libdep-{cur}.rlib"),
        format!("debug/build/dep-{old}/out/gen.rs"),
        format!("debug/.fingerprint/dep-{old}/lib-dep"),
        format!("debug/.fingerprint/dep-{cur}/lib-dep"),
        "debug/deps/libuplifted.rlib".to_owned(),
    ] {
        let path = b.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }
    let current = HashSet::from([cur.to_owned()]);
    let found = old_entries(b, &current).unwrap();
    assert_eq!(found.len(), 1);
    let names: Vec<String> = found[old]
        .iter()
        .map(|p| {
            p.strip_prefix(b)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(
        names,
        [
            format!("debug/.fingerprint/dep-{old}"),
            format!("debug/deps/dep-{old}.d"),
            format!("debug/deps/libdep-{old}.rlib"),
            format!("debug/build/dep-{old}"),
        ]
    );
}

/// A first build that never finished: its record folder and outputs go to
/// the trash and are deleted; nothing else is touched.
#[test]
fn a_never_finished_unit_is_removed_through_the_trash() {
    let tmp = records(1, 0, 0);
    let b = tmp.path();
    let left = "00000000000000ff";
    let dir = b.join(format!("debug/.fingerprint/bad-{left}"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("invoked.timestamp"), b"x").unwrap();
    std::fs::create_dir_all(b.join("debug/deps")).unwrap();
    std::fs::write(b.join(format!("debug/deps/bad-{left}.d")), [0u8; 10]).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let pruned = prune_old_outputs(b, outside.path());
    assert!(
        matches!(
            pruned,
            Pruned::Done {
                entries: 2,
                failed: 0,
                error: None,
                ..
            }
        ),
        "{pruned:?}"
    );
    assert!(!dir.exists());
    assert!(!outside.path().join(TRASH_DIR).exists(), "trash deleted");
    assert!(
        b.join("debug/.fingerprint/app-0000000000000001/bin-app")
            .is_file()
    );
}

/// The trash name is taken (it cannot be, in the caller's own folder): the
/// prune removes nothing and says why.
#[test]
fn a_trash_folder_that_cannot_be_made_prunes_nothing() {
    let tmp = records(1, 0, 0);
    let b = tmp.path();
    let dir = b.join("debug/.fingerprint/bad-00000000000000ff");
    std::fs::create_dir_all(&dir).unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::create_dir(outside.path().join(TRASH_DIR)).unwrap();
    assert!(matches!(
        prune_old_outputs(b, outside.path()),
        Pruned::Skipped(why) if why.contains("trash")
    ));
    assert!(dir.is_dir());
}

/// A record folder whose delete stops partway (a file in it is immutable
/// and shared with a path outside, so it cannot be unlinked) is already out
/// of the kept folder: the kept folder never holds a half-deleted record
/// folder, and the failed delete is reported. macOS only (`chflags`).
#[cfg(target_os = "macos")]
#[test]
fn a_delete_that_stops_partway_leaves_nothing_half_deleted_in_the_folder() {
    let tmp = records(1, 0, 0);
    let b = tmp.path();
    let dir = b.join("debug/.fingerprint/bad-00000000000000ff");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("invoked.timestamp"), b"x").unwrap();
    let outside = tempfile::tempdir().unwrap();
    let pinned = outside.path().join("pinned");
    std::fs::write(&pinned, b"x").unwrap();
    std::fs::hard_link(&pinned, dir.join("output-lib-bad")).unwrap();
    let chflags = |flag: &str| {
        std::process::Command::new("chflags")
            .arg(flag)
            .arg(&pinned)
            .status()
            .unwrap()
            .success()
    };
    assert!(chflags("uchg"));
    let pruned = prune_old_outputs(b, outside.path());
    assert!(chflags("nouchg"));
    match &pruned {
        Pruned::Done {
            entries: 1,
            failed: 0,
            error: Some(e),
            ..
        } => assert!(e.contains("trash folder not deleted"), "{e}"),
        other => panic!("{other:?}"),
    }
    assert!(!dir.exists(), "moved out whole");
    assert!(
        b.join("debug/.fingerprint/app-0000000000000001/bin-app")
            .is_file()
    );
}

#[test]
fn single_link_bytes_walks_deep_trees_without_recursion() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = tmp.path().join("t");
    for _ in 0..100 {
        p = p.join("d");
    }
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("f"), [0u8; 5]).unwrap();
    std::fs::write(tmp.path().join("t/g"), [0u8; 7]).unwrap();
    assert_eq!(single_link_bytes(&tmp.path().join("t")), 12);
    #[cfg(unix)]
    {
        std::fs::hard_link(tmp.path().join("t/g"), tmp.path().join("h")).unwrap();
        assert_eq!(
            single_link_bytes(&tmp.path().join("t")),
            5,
            "shared bytes are not freed"
        );
    }
}
