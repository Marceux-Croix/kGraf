use super::*;

#[cfg(unix)]
#[test]
fn a_link_is_never_opened_read_or_written_through() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("target-file");
    std::fs::write(&target, "keep").unwrap();
    let link = tmp.path().join("link");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(open_plain(&link, true).is_err());
    assert!(read_plain(&link, 100).is_err());
    replace_file(&link, b"new").unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep");
    assert!(std::fs::symlink_metadata(&link).unwrap().is_file());
    assert_eq!(std::fs::read_to_string(&link).unwrap(), "new");
}

#[cfg(unix)]
#[test]
fn a_file_with_a_second_link_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("f");
    std::fs::write(&file, "x").unwrap();
    assert!(open_plain(&file, false).is_ok());
    std::fs::hard_link(&file, tmp.path().join("g")).unwrap();
    let err = open_plain(&file, false).unwrap_err();
    assert!(err.to_string().contains("2 links"), "{err}");
}

#[test]
fn a_missing_file_reads_as_none_and_a_plain_one_reads() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(read_plain(&tmp.path().join("none"), 10).unwrap(), None);
    replace_file(&tmp.path().join("f"), b"hello").unwrap();
    assert_eq!(
        read_plain(&tmp.path().join("f"), 3).unwrap().as_deref(),
        Some(&b"hel"[..])
    );
    // No temporary file is left beside it.
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
}

/// Temporary names carry a random part, so a worker cannot plant one ahead.
#[test]
fn temporary_names_are_random() {
    let a = random_part().unwrap();
    let b = random_part().unwrap();
    assert_eq!(a.len(), 16);
    assert_ne!(a, b);
}
