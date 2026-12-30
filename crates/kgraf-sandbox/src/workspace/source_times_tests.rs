use super::*;
use std::cell::RefCell;
use std::collections::HashMap;

#[test]
fn only_regular_files_are_listed() {
    let listing: Vec<u8> = [
        "100644 aaa 0\tsrc/lib.rs",
        "100755 bbb 0\trun.sh",
        "120000 ccc 0\tlink",
        "160000 ddd 0\tvendor/sub",
    ]
    .join("\0")
    .into_bytes();
    let root = Path::new("/r");
    assert_eq!(
        regular_files(&listing, root).unwrap(),
        vec![root.join("src/lib.rs"), root.join("run.sh")]
    );
}

/// A tracked name that is not UTF-8 is marked like any other, never
/// skipped.
#[cfg(unix)]
#[test]
fn a_name_that_is_not_utf8_is_listed() {
    use std::os::unix::ffi::OsStrExt;
    let mut listing = b"100644 aaa 0\tsrc/".to_vec();
    listing.extend_from_slice(&[0xff, 0xfe]);
    listing.extend_from_slice(b".rs\0");
    let files = regular_files(&listing, Path::new("/r")).unwrap();
    assert_eq!(files.len(), 1);
    assert!(
        files[0]
            .as_os_str()
            .as_bytes()
            .ends_with(&[0xff, 0xfe, b'.', b'r', b's'])
    );
}

/// A fake file system that keeps times at `grain` seconds (cut down).
fn coarse(
    grain: u64,
) -> (
    RefCell<HashMap<PathBuf, SystemTime>>,
    impl Fn(SystemTime) -> SystemTime,
) {
    let cut = move |t: SystemTime| {
        let s = t.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        SystemTime::UNIX_EPOCH + Duration::from_secs(s / grain * grain)
    };
    (RefCell::new(HashMap::new()), cut)
}

/// On a file system that keeps whole seconds or two seconds, every file
/// ends with a kept time later than an output written just before, at the
/// same cut, including files after the first.
#[test]
fn coarse_file_times_settle_past_every_earlier_output() {
    for grain in [1u64, 2] {
        let (times, cut) = coarse(grain);
        let files: Vec<PathBuf> = (0..5).map(|i| PathBuf::from(format!("/f{i}"))).collect();
        // An output written 300 ms before the marking, in the same second.
        let now = SystemTime::UNIX_EPOCH + Duration::from_millis(1_001_700);
        let output = cut(now - Duration::from_millis(300));
        let at = settle(
            &files,
            now,
            |p, t| {
                times.borrow_mut().insert(p.to_path_buf(), cut(t));
                Ok(())
            },
            |p| Ok(times.borrow().get(p).copied()),
        )
        .unwrap();
        for f in &files {
            let kept = times.borrow()[f];
            assert!(kept > output, "grain {grain}: {f:?} kept {kept:?}");
            assert_eq!(kept, at, "grain {grain}: kept exactly");
        }
    }
}

#[test]
fn a_file_system_that_keeps_no_time_set_is_an_error() {
    let files = vec![PathBuf::from("/f")];
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
    let stuck = SystemTime::UNIX_EPOCH;
    let err = settle(&files, now, |_, _| Ok(()), |_| Ok(Some(stuck)));
    assert!(err.is_err());
}

#[test]
fn the_even_second_is_past_and_exact() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_millis(5_250);
    assert_eq!(
        past_next_even_second(at),
        SystemTime::UNIX_EPOCH + Duration::from_secs(8)
    );
}

#[test]
fn a_missing_tracked_file_is_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    set_mtime(&tmp.path().join("gone"), SystemTime::now()).unwrap();
    assert_eq!(modified(&tmp.path().join("gone")).unwrap(), None);
}

#[cfg(unix)]
#[test]
fn a_tracked_file_with_a_second_link_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("a.rs");
    std::fs::write(&file, b"x").unwrap();
    refuse_shared_inode(&file).unwrap();
    std::fs::hard_link(&file, tmp.path().join("outside")).unwrap();
    let err = refuse_shared_inode(&file).unwrap_err();
    assert!(err.to_string().contains("2 links"), "{err}");
}
