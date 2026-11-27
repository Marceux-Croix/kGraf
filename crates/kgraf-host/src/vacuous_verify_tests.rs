//! The vacuous-verify detector: commands that cannot fail are flagged, and
//! real test commands never are. How to run: `cargo test -p kgraf-host vacuous_verify`.

use super::*;

#[test]
fn commands_that_cannot_fail_are_flagged() {
    for command in [
        "true",
        "  true  ",
        ":",
        "exit 0",
        "echo ok",
        "echo 'tests skipped' && true",
        "printf done",
        "/bin/true",
        "sh -c true",
        "sh -c 'exit 0'",
        "bash -c \"echo done\"",
        "sh -c 'sh -c true'",
        "cargo test || true",
        "cargo test || :",
        "cargo test; true",
        "cargo test\ntrue",
        "cargo test; echo finished",
        "npm test | true",
        "sh -c 'cargo test; true'",
        "pytest || exit 0",
        "true >/dev/null 2>&1",
        "FOO=1 true",
        "false || true",
        "true # nothing to check",
    ] {
        assert!(cannot_fail(command), "{command:?} should be flagged");
    }
}

#[test]
fn real_commands_are_not_flagged() {
    for command in [
        "",
        "cargo test",
        "cargo test --workspace && echo ok",
        "make test",
        "pytest -q",
        "npm test | tee out.log",
        "test -f a.txt",
        "test -f a.txt && cat a.txt",
        "true && cargo test",
        "true; cargo test",
        "cargo test || echo failed && false",
        "false",
        "exit 1",
        "exit",
        "echo ok > /nonexistent/dir/file",
        "true > out.txt",
        "sh -c 'cargo test'",
        "sh -ec 'cargo test; true'",
        "bash -c 'set -e; cargo test; true'",
        "set -e; cargo test; true",
        "exit 1; true",
        "( cargo test; true )",
        "{ cargo test; true; }",
        "cargo test; true &",
        "for f in a b; do true; done",
        "if cargo test; then true; fi",
        "echo $(cargo test)",
        "echo 'unterminated",
        "cargo test || (true)",
        "grep -q ok out && true",
        "python -c 'assert False'",
        "./check.sh",
        "cargo test; echo ok; ./check.sh",
        "sh -c ./check.sh",
        "sh script.sh",
    ] {
        assert!(!cannot_fail(command), "{command:?} must not be flagged");
    }
}

#[test]
fn the_sentence_names_the_command_and_only_flagged_commands_get_one() {
    let sentence = notice_sentence(" true ").expect("flagged");
    assert!(sentence.contains("`true`"), "{sentence}");
    assert!(sentence.contains("verifies nothing"), "{sentence}");
    assert_eq!(notice_sentence("cargo test"), None);
}
