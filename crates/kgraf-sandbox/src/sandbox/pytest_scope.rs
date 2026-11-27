//! The pytest options that keep a sandboxed run inside its tree.
//!
//! pytest looks for `pytest.ini`, `pyproject.toml`, `tox.ini`, `setup.cfg` and
//! `conftest.py` in the directories above the tests, up to the file system
//! root. A parent directory outside the tree can plant a `conftest.py` that
//! runs in the sandbox. `--confcutdir` stops the search for `conftest.py` at
//! the tree, and `--rootdir` fixes the root. pytest still reads a
//! `pytest.ini` (or `tox.ini`, `setup.cfg`, `pyproject.toml`) above the tree
//! when the tree has none: only `-c` stops that, and `-c` would also replace
//! the tree's own configuration, so it is not set.
//!
//! pytest reads `PYTEST_ADDOPTS` on every start, so setting it covers `pytest`, `python -m pytest` and any wrapper, whatever
//! arguments the caller builds.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The tree a command runs in: the deepest writable root that holds `cwd`,
/// apart from the command's temporary folder (a root of its own, below the
/// tree, that holds no tests).
pub(super) fn tree_root(writable: &[PathBuf], tmp: Option<&Path>, cwd: &Path) -> Option<PathBuf> {
    writable
        .iter()
        .filter(|r| cwd.starts_with(r) && tmp != Some(r.as_path()))
        .max_by_key(|r| r.components().count())
        .cloned()
}

/// Quote `value` as one word for `shlex.split` in POSIX mode, which pytest uses
/// on every platform. Single quotes keep a backslash literal, so a Windows
/// path survives.
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r#"'"'"'"#))
}

/// The value of `PYTEST_ADDOPTS` for a run in `root`. The options already in
/// the environment stay first; ours come last, so a `--rootdir` or
/// `--confcutdir` set there cannot move the root out of the tree.
/// `None` when the root is not valid UTF-8: pytest splits the value as text.
pub(super) fn addopts(root: &Path, inherited: Option<&OsString>) -> Option<OsString> {
    let root = quote(root.to_str()?);
    let ours = format!("--rootdir={root} --confcutdir={root}");
    let mut value = match inherited.and_then(|v| v.to_str()) {
        Some(existing) if !existing.trim().is_empty() => format!("{existing} "),
        _ => String::new(),
    };
    value.push_str(&ours);
    Some(OsString::from(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_is_the_deepest_writable_root_that_is_not_the_tmp_dir() {
        let writable = vec![
            PathBuf::from("/w"),
            PathBuf::from("/w/tmp"),
            PathBuf::from("/other"),
        ];
        let root = |tmp: Option<&Path>, cwd: &str| tree_root(&writable, tmp, Path::new(cwd));
        let tmp = Some(Path::new("/w/tmp"));
        assert_eq!(root(tmp, "/w/pkg"), Some("/w".into()));
        assert_eq!(root(tmp, "/w/tmp/x"), Some("/w".into()));
        assert_eq!(root(None, "/w/tmp/x"), Some("/w/tmp".into()));
        assert_eq!(root(None, "/elsewhere"), None);
    }

    #[test]
    fn options_name_the_tree_twice_and_win_over_inherited_ones() {
        let value = addopts(
            Path::new("/w/it's here"),
            Some(&OsString::from("-p x --rootdir=/up")),
        )
        .expect("utf-8");
        assert_eq!(
            value.to_str().expect("text"),
            r#"-p x --rootdir=/up --rootdir='/w/it'"'"'s here' --confcutdir='/w/it'"'"'s here'"#
        );
    }

    #[test]
    fn a_windows_path_keeps_its_backslashes_inside_quotes() {
        let value = addopts(Path::new(r"C:\w\tree"), None).expect("utf-8");
        assert_eq!(
            value.to_str().expect("text"),
            r"--rootdir='C:\w\tree' --confcutdir='C:\w\tree'"
        );
    }
}
