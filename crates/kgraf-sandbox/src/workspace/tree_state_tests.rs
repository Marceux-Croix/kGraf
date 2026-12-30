use super::TreeState;

#[test]
fn a_clean_detached_tree_reads_its_head_and_no_changes() {
    let state = TreeState::parse("# branch.oid abc123\n# branch.head (detached)\n");
    assert_eq!(state.head, "abc123");
    assert!(state.detached);
    assert!(state.changes.is_empty());
}

#[test]
fn changes_untracked_and_ignored_lines_are_all_changes() {
    let state = TreeState::parse(
        "# branch.oid abc\n# branch.head main\n1 .M N... 100644 100644 100644 a a f\n\
         ? new\n! ignored\n? fourth\n",
    );
    assert!(!state.detached);
    assert_eq!(state.changes.len(), 4);
    assert_eq!(
        state.first_changes(),
        "1 .M N... 100644 100644 100644 a a f; ? new; ! ignored"
    );
}

#[test]
fn no_head_line_reads_as_an_empty_head() {
    assert_eq!(TreeState::parse("").head, "");
}
