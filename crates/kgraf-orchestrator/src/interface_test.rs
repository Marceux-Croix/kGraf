//! The contract test an interface's producer must pass (a record on the
//! producer's open contract).
//!
//! With contract checks on, the test of a behavior interface is written into
//! its producer's worktree before the attempt, rewritten from the contract
//! when the attempt is verified, committed with the attempt, and run by the
//! gate against the producer's delivery. The record carries what the host
//! needs for that and nothing more: the files, and the command that runs them.

use crate::checks::FileOverlay;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// One interface's test, as the producer's gate runs it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceTest {
    /// `id@vN` of the interface.
    pub interface: String,
    /// The contract's test files, repository-relative.
    pub files: Vec<FileOverlay>,
    /// The command that runs the test (argv, not a shell line).
    pub command: Vec<String>,
}

impl InterfaceTest {
    /// Whether `path` is one of the test's files.
    pub fn covers(&self, path: &Path) -> bool {
        self.files
            .iter()
            .any(|f| kgraf_runtime::same_path(Path::new(&f.path), path))
    }

    /// The command as one POSIX shell line: every argument in single quotes,
    /// so no argument is read as shell syntax.
    pub fn shell_line(&self) -> String {
        self.command
            .iter()
            .map(|a| format!("'{}'", a.replace('\'', "'\\''")))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The paths of the test's files.
    pub fn paths(&self) -> Vec<&str> {
        self.files.iter().map(|f| f.path.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test() -> InterfaceTest {
        InterfaceTest {
            interface: "config@v1".into(),
            files: vec![FileOverlay::new("tests/test_contract.py", "pass\n")],
            command: vec!["python3".into(), "-m".into(), "it's".into()],
        }
    }

    #[test]
    fn the_shell_line_quotes_every_argument() {
        assert_eq!(test().shell_line(), r"'python3' '-m' 'it'\''s'");
    }

    #[test]
    fn a_path_is_covered_by_name_only() {
        let t = test();
        assert!(t.covers(Path::new("tests/test_contract.py")));
        assert!(!t.covers(Path::new("tests/other.py")));
    }
}
