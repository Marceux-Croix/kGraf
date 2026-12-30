use super::find;

#[test]
fn the_merge_whose_second_parent_is_the_commit_is_found() {
    let listed = "m2 m1 c2\nm1 base c1\n";
    assert_eq!(find(listed, "c1"), Some(("m1".into(), "base".into())));
    assert_eq!(find(listed, "c2"), Some(("m2".into(), "m1".into())));
}

#[test]
fn a_commit_that_is_only_a_first_parent_or_absent_is_not() {
    let listed = "m2 m1 c2\nm1 base c1\n";
    assert_eq!(find(listed, "base"), None);
    assert_eq!(find(listed, "c3"), None);
    assert_eq!(find("", "c1"), None);
}
