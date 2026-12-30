use super::*;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

const PLENTY: u64 = u64::MAX;

/// A build folder with one artifact, as a released worktree leaves it.
fn build_folder(root: &Path, name: &str) -> PathBuf {
    let build = root.join(name).join("target");
    std::fs::create_dir_all(build.join("debug/deps")).unwrap();
    std::fs::write(build.join("debug/deps/libdep.rlib"), name.as_bytes()).unwrap();
    build
}

fn pool(base: &Path, max_entries: usize, free: FreeSpace) -> WarmPool {
    let limits = PoolLimits {
        max_entries,
        min_free_bytes: 1000,
    };
    // The count and floor rules are the same on every file system: the
    // clone probe answers yes here, and the clone tests use the real one.
    WarmPool::open_with(base, limits, free)
        .unwrap()
        .0
        .with_clone_probe(Box::new(|_: &Path| Ok(())))
}

fn plenty() -> FreeSpace {
    Box::new(|_: &Path| Ok(PLENTY))
}

#[test]
fn many_inserts_never_pass_the_count_limit_and_evict_the_oldest() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("ws");
    let p = pool(&base, 2, plenty());
    let mut added = Vec::new();
    for i in 0..6 {
        let build = build_folder(tmp.path(), &format!("run{i}"));
        match p.insert(&build, "tc").unwrap() {
            PoolInsert::Added { entry, evicted } => {
                assert_eq!(evicted, usize::from(i >= 2), "insert {i}");
                added.push(entry);
            }
            other => panic!("insert {i}: {other:?}"),
        }
        assert!(!build.exists(), "the folder moved into the pool");
        let entries = p.entries().unwrap();
        assert!(entries.len() <= 2, "{entries:?}");
        // Least recently used first: the newest two remain.
        assert_eq!(entries.last(), added.last());
    }
    assert_eq!(p.entries().unwrap(), added[4..].to_vec());
    // No hidden folder is left behind by the evictions.
    let hidden: Vec<_> = std::fs::read_dir(p.dir())
        .unwrap()
        .flatten()
        .filter(|e| e.file_type().unwrap().is_dir())
        .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert!(hidden.is_empty(), "{hidden:?}");
}

/// Under the floor: entries are evicted until the reading is above it (or
/// none is left), and the new folder is refused and left where it was.
#[test]
fn under_the_disk_floor_the_pool_evicts_and_refuses_to_grow() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("ws");
    let reading = Arc::new(AtomicU64::new(PLENTY));
    let shared = reading.clone();
    let p = pool(
        &base,
        3,
        Box::new(move |_: &Path| Ok(shared.load(Ordering::SeqCst))),
    );
    for i in 0..3 {
        let build = build_folder(tmp.path(), &format!("run{i}"));
        assert!(matches!(
            p.insert(&build, "tc").unwrap(),
            PoolInsert::Added { .. }
        ));
    }
    assert_eq!(p.entries().unwrap().len(), 3);
    // Always under the floor: every entry goes, and nothing joins.
    reading.store(10, Ordering::SeqCst);
    let build = build_folder(tmp.path(), "low");
    match p.insert(&build, "tc").unwrap() {
        PoolInsert::Refused { reason, evicted } => {
            assert_eq!(evicted, 3);
            assert!(reason.contains("under the pool's floor"), "{reason}");
        }
        other => panic!("{other:?}"),
    }
    assert!(p.entries().unwrap().is_empty());
    assert!(build.is_dir(), "a refused folder stays for the caller");
}

#[test]
fn eviction_under_the_floor_stops_once_space_is_back() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("ws");
    let calls = Arc::new(AtomicU64::new(0));
    let low = Arc::new(AtomicU64::new(0));
    let (c, l) = (calls.clone(), low.clone());
    // While `low` is set, the first reading is under the floor and every
    // later one above it: one eviction frees enough.
    let p = pool(
        &base,
        3,
        Box::new(move |_: &Path| {
            let n = c.fetch_add(1, Ordering::SeqCst);
            Ok(if l.load(Ordering::SeqCst) == 1 && n == 0 {
                10
            } else {
                PLENTY
            })
        }),
    );
    for i in 0..2 {
        p.insert(&build_folder(tmp.path(), &format!("r{i}")), "tc")
            .unwrap();
    }
    let newest = p.entries().unwrap()[1].clone();
    low.store(1, Ordering::SeqCst);
    calls.store(0, Ordering::SeqCst);
    let refused = p.insert(&build_folder(tmp.path(), "x"), "tc").unwrap();
    assert!(
        matches!(refused, PoolInsert::Refused { evicted: 1, .. }),
        "{refused:?}"
    );
    assert_eq!(p.entries().unwrap(), vec![newest]);
}

/// A process stopped halfway through an insert or an eviction leaves a
/// hidden folder; the next open removes it and no entry is half made.
#[test]
fn the_next_open_discards_half_made_and_damaged_entries() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("ws");
    let p = pool(&base, 2, plenty());
    p.insert(&build_folder(tmp.path(), "kept"), "tc").unwrap();
    let kept = p.entries().unwrap();
    // What a stop leaves at each step of an insert: the hidden folder with
    // the build folder moved in, before or after the stamp.
    let incoming = p.dir().join(".incoming-99999-0");
    std::fs::create_dir_all(incoming.join("target/debug")).unwrap();
    let evicting = p.dir().join(".evicting-entry-1-2-3");
    std::fs::create_dir_all(evicting.join("target")).unwrap();
    // An entry whose build folder is gone cannot seed.
    let damaged = p.dir().join("entry-5-5-5");
    std::fs::create_dir_all(&damaged).unwrap();
    std::fs::write(damaged.join(STAMP_FILE), "tc").unwrap();
    drop(p);

    let (p, found) = WarmPool::open_with(&base, PoolLimits::default(), plenty()).unwrap();
    assert!(found.kept.is_empty(), "{found:?}");
    let mut removed = found.removed;
    removed.sort();
    let mut wanted = vec![incoming.clone(), evicting.clone(), damaged.clone()];
    wanted.sort();
    assert_eq!(removed, wanted);
    assert!(!incoming.exists() && !evicting.exists() && !damaged.exists());
    assert_eq!(p.entries().unwrap(), kept);
}

#[test]
fn a_seed_clones_the_newest_entry_of_its_toolchain() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("ws");
    let p = pool(&base, 3, plenty());
    assert_eq!(
        p.seed(&tmp.path().join("d0/target"), "tc").unwrap(),
        PoolSeed::Empty
    );
    p.insert(&build_folder(tmp.path(), "old"), "tc").unwrap();
    p.insert(&build_folder(tmp.path(), "other"), "tc-2")
        .unwrap();
    assert_eq!(
        p.seed(&tmp.path().join("d1/target"), "tc-3").unwrap(),
        PoolSeed::NoMatch { entries: 2 }
    );
    let dest = tmp.path().join("d2/target");
    match p.seed(&dest, "tc").unwrap() {
        PoolSeed::Seeded { report, .. } => {
            assert!(matches!(
                report.method,
                crate::SeedMethod::Clone | crate::SeedMethod::Reflink
            ));
            assert_eq!(
                std::fs::read(dest.join("debug/deps/libdep.rlib")).unwrap(),
                b"old"
            );
            // A seed is a use: the seeded entry is now the most recently used.
            let entries = p.entries().unwrap();
            assert_eq!(
                read_stamp(&entries[1].join("target")).unwrap().as_deref(),
                Some("tc")
            );
        }
        // A file system with no copy-on-write clone (some Linux runners).
        PoolSeed::Cold(why) => assert!(!dest.exists(), "{why}"),
        other => panic!("{other:?}"),
    }
}

/// A clone that cannot be made (a file `cp` cannot read) is a cold build
/// with the reason, and no partial folder; never a byte copy.
#[cfg(unix)]
#[test]
fn a_clone_that_fails_is_a_cold_build_with_its_reason() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("ws");
    let p = pool(&base, 2, plenty());
    p.insert(&build_folder(tmp.path(), "a"), "tc").unwrap();
    let entry = p.entries().unwrap()[0].clone();
    let locked = entry.join("target/debug/deps/locked.rlib");
    std::fs::write(&locked, b"x").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    // A process allowed to read it anyway (root) cannot show the failure.
    if std::fs::read(&locked).is_ok() {
        return;
    }
    let dest = tmp.path().join("wt/target");
    let seeded = p.seed(&dest, "tc").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    match seeded {
        PoolSeed::Cold(why) => {
            assert!(why.contains("no clone of the warm build folder"), "{why}");
            assert!(why.contains("cp "), "the tool's own error is kept: {why}");
        }
        other => panic!("{other:?}"),
    }
    assert!(!dest.exists(), "no partial folder");
}

#[test]
fn a_pool_with_no_room_refuses_and_keeps_the_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let p = pool(&tmp.path().join("ws"), 0, plenty());
    let build = build_folder(tmp.path(), "a");
    assert!(matches!(
        p.insert(&build, "tc").unwrap(),
        PoolInsert::Refused { .. }
    ));
    assert!(build.is_dir());
}

/// A build folder that is a link (a worker can make its `target` one) never
/// joins, and costs no entry.
#[cfg(unix)]
#[test]
fn a_linked_build_folder_is_never_pooled_and_evicts_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let p = pool(&tmp.path().join("ws"), 1, plenty());
    p.insert(&build_folder(tmp.path(), "good"), "tc").unwrap();
    let kept = p.entries().unwrap();
    let secret = tmp.path().join("secret");
    std::fs::create_dir_all(&secret).unwrap();
    std::fs::write(secret.join("key"), "s").unwrap();
    let link = tmp.path().join("scratch/target");
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&secret, &link).unwrap();
    match p.insert(&link, "tc").unwrap() {
        PoolInsert::Refused { reason, evicted } => {
            assert!(reason.contains("not a real build folder"), "{reason}");
            assert_eq!(evicted, 0);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(p.entries().unwrap(), kept);
    assert!(secret.join("key").is_file());
}

/// An entry whose build folder became a link is removed at open (the link,
/// not its target) and is never cloned by a seed.
#[cfg(unix)]
#[test]
fn an_entry_with_a_linked_build_folder_is_never_cloned() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("ws");
    let p = pool(&base, 2, plenty());
    p.insert(&build_folder(tmp.path(), "a"), "tc").unwrap();
    let entry = p.entries().unwrap()[0].clone();
    let secret = tmp.path().join("secret");
    std::fs::create_dir_all(&secret).unwrap();
    std::fs::write(secret.join("key"), "s").unwrap();
    std::fs::remove_dir_all(entry.join("target")).unwrap();
    std::os::unix::fs::symlink(&secret, entry.join("target")).unwrap();
    // A seed in the same process: the entry is evicted, nothing cloned.
    let dest = tmp.path().join("wt/target");
    assert_eq!(
        p.seed(&dest, "tc").unwrap(),
        PoolSeed::NoMatch { entries: 1 }
    );
    assert!(!dest.exists() && !entry.exists());
    assert!(
        secret.join("key").is_file(),
        "the link's target is untouched"
    );
    // And at open.
    p.insert(&build_folder(tmp.path(), "b"), "tc").unwrap();
    let entry = p.entries().unwrap()[0].clone();
    std::fs::remove_dir_all(entry.join("target")).unwrap();
    std::os::unix::fs::symlink(&secret, entry.join("target")).unwrap();
    let (_p, found) = WarmPool::open_with(&base, PoolLimits::default(), plenty()).unwrap();
    assert_eq!(found.removed, vec![entry]);
    assert!(secret.join("key").is_file());
}

#[test]
fn a_file_system_with_no_clone_takes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let p = pool(&tmp.path().join("ws"), 2, plenty())
        .with_clone_probe(Box::new(|_: &Path| Err("cp -c failed".into())));
    let build = build_folder(tmp.path(), "a");
    match p.insert(&build, "tc").unwrap() {
        PoolInsert::Refused { reason, evicted: 0 } => {
            assert!(reason.contains("no copy-on-write clone"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
    assert!(build.is_dir() && p.entries().unwrap().is_empty());
}

#[test]
fn the_real_clone_probe_leaves_nothing_behind() {
    let tmp = tempfile::tempdir().unwrap();
    let _ = clone_works(tmp.path());
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}

/// Only cargo's cache folders join the pool.
#[test]
fn an_inserted_folder_keeps_only_cargo_s_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let p = pool(&tmp.path().join("ws"), 2, plenty());
    let build = build_folder(tmp.path(), "a");
    std::fs::create_dir_all(build.join("tmp")).unwrap();
    std::fs::write(build.join("tmp/fixture"), "x").unwrap();
    std::fs::write(build.join("debug/app"), "bin").unwrap();
    let PoolInsert::Added { entry, .. } = p.insert(&build, "tc").unwrap() else {
        panic!("not added")
    };
    assert!(entry.join("target/debug/deps/libdep.rlib").is_file());
    assert!(!entry.join("target/tmp").exists());
    assert!(!entry.join("target/debug/app").exists());
}

/// A leftover with no write permission is still removed at open; one the
/// host cannot remove at all is said and skipped, and the pool opens.
#[cfg(unix)]
#[test]
fn an_undeletable_leftover_never_turns_the_pool_off() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("ws");
    drop(pool(&base, 2, plenty()));
    let left = base.join(WARM_DIR).join(".evicting-entry-1");
    std::fs::create_dir_all(left.join("target/debug")).unwrap();
    std::fs::write(left.join("target/debug/f"), "x").unwrap();
    std::fs::set_permissions(
        left.join("target/debug"),
        std::fs::Permissions::from_mode(0o500),
    )
    .unwrap();
    std::fs::set_permissions(left.join("target"), std::fs::Permissions::from_mode(0o500)).unwrap();
    let (_p, found) = WarmPool::open_with(&base, PoolLimits::default(), plenty()).unwrap();
    assert_eq!(found.removed, vec![left.clone()]);
    assert!(!left.exists());

    std::fs::create_dir_all(&left).unwrap();
    let (p, found) = WarmPool::open_inner(&base, PoolLimits::default(), plenty(), |_| {
        Err(std::io::Error::other("busy"))
    })
    .unwrap();
    assert_eq!(found.kept, vec![(left.clone(), "busy".to_owned())]);
    assert!(p.entries().unwrap().is_empty());
}

/// Two pools on one folder (two runs of one project) never pass the count
/// together: every step holds the pool's file lock.
#[test]
fn two_pools_on_one_folder_stay_within_the_count() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("ws");
    let builds: Vec<Vec<PathBuf>> = (0..2)
        .map(|t| {
            (0..5)
                .map(|i| build_folder(tmp.path(), &format!("t{t}-{i}")))
                .collect()
        })
        .collect();
    std::thread::scope(|s| {
        for list in &builds {
            let base = base.clone();
            s.spawn(move || {
                let p = pool(&base, 2, plenty());
                for b in list {
                    assert!(matches!(
                        p.insert(b, "tc").unwrap(),
                        PoolInsert::Added { .. }
                    ));
                    assert!(p.entries().unwrap().len() <= 2);
                }
            });
        }
    });
    assert_eq!(pool(&base, 2, plenty()).entries().unwrap().len(), 2);
}
