//! The user's fold choices, kept per project across restarts: which nodes the user
//! expanded or folded, by fold key (a graph id or a proxy key, see
//! [`crate::ProjectModel::fold_key`]). This is view state, not work state: it sits in
//! the project's state folder, nothing reads it to decide what work to do, and deleting
//! it only returns the view to the automatic cut.
//!
//! The file is `view-state.json` in the state folder:
//! `{"version": 1, "fold": {"<key>": true, ...}}` (`true` expanded, `false` folded).
//! A write goes to a temporary file first and is renamed over the old one, so a crash
//! never leaves half a file. A file that cannot be read or parsed is an error the view
//! says; the view then starts from the automatic cut.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The file's name in the project's state folder.
pub const FILE_NAME: &str = "view-state.json";
/// The format version written.
pub const VERSION: u64 = 1;
/// Most choices kept. Choices for nodes that no longer exist are never pruned by the
/// view, so this bounds the file; the lexically first keys are kept when it is exceeded.
pub const MAX_KEYS: usize = 20_000;

#[derive(Debug, thiserror::Error)]
pub enum FoldStoreError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not a fold state file: {reason}")]
    Format { path: PathBuf, reason: String },
}

/// Where a project's view state is kept.
pub fn path(root: &Path) -> PathBuf {
    root.join(kgraf_graph::snapshot::STATE_DIR).join(FILE_NAME)
}

/// The saved choices of the project at `root`: none when it has no file yet.
pub fn load(root: &Path) -> Result<HashMap<String, bool>, FoldStoreError> {
    let path = path(root);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(source) => return Err(FoldStoreError::Io { path, source }),
    };
    let bad = |reason: &str| FoldStoreError::Format {
        path: path.clone(),
        reason: reason.to_owned(),
    };
    let value: Value = serde_json::from_str(&text).map_err(|e| bad(&e.to_string()))?;
    match value.get("version").and_then(Value::as_u64) {
        Some(VERSION) => {}
        other => return Err(bad(&format!("version {other:?}, expected {VERSION}"))),
    }
    let fold = value
        .get("fold")
        .and_then(Value::as_object)
        .ok_or_else(|| bad("no \"fold\" object"))?;
    let mut out = HashMap::with_capacity(fold.len().min(MAX_KEYS));
    for (k, v) in fold {
        let open = v
            .as_bool()
            .ok_or_else(|| bad("a choice is not true or false"))?;
        out.insert(k.clone(), open);
    }
    Ok(clamp(out))
}

fn clamp(mut choices: HashMap<String, bool>) -> HashMap<String, bool> {
    if choices.len() > MAX_KEYS {
        let mut keys: Vec<String> = choices.keys().cloned().collect();
        keys.sort_unstable();
        for k in &keys[MAX_KEYS..] {
            choices.remove(k);
        }
    }
    choices
}

/// Writes `choices` as the project's saved fold state.
pub fn save(root: &Path, choices: &HashMap<String, bool>) -> Result<(), FoldStoreError> {
    let path = path(root);
    let io = |source| FoldStoreError::Io {
        path: path.clone(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let mut keys: Vec<&String> = choices.keys().collect();
    keys.sort_unstable();
    let fold: Map<String, Value> = keys
        .into_iter()
        .take(MAX_KEYS)
        .map(|k| (k.clone(), Value::Bool(choices[k])))
        .collect();
    let text =
        serde_json::to_string_pretty(&json!({"version": VERSION, "fold": fold})).map_err(|e| {
            FoldStoreError::Format {
                path: path.clone(),
                reason: e.to_string(),
            }
        })?;
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text).map_err(io)?;
    std::fs::rename(&tmp, &path).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_round_trip_and_a_missing_file_is_empty() {
        let dir = tempfile::tempdir().expect("dir");
        assert!(load(dir.path()).expect("none").is_empty());
        let choices: HashMap<String, bool> =
            [("dir:src".to_owned(), true), ("42".to_owned(), false)].into();
        save(dir.path(), &choices).expect("save");
        assert_eq!(load(dir.path()).expect("load"), choices);
        // No temporary file is left behind.
        let left: Vec<_> = std::fs::read_dir(dir.path().join(".kgraf"))
            .expect("dir")
            .map(|e| e.expect("e").file_name())
            .collect();
        assert_eq!(left, [std::ffi::OsString::from(FILE_NAME)]);
    }

    #[test]
    fn an_unreadable_file_is_an_error_not_an_empty_state() {
        let dir = tempfile::tempdir().expect("dir");
        std::fs::create_dir_all(dir.path().join(".kgraf")).expect("mk");
        for text in [
            "{",
            "{\"version\":2,\"fold\":{}}",
            "{\"version\":1}",
            "{\"version\":1,\"fold\":{\"a\":3}}",
        ] {
            std::fs::write(path(dir.path()), text).expect("write");
            assert!(
                matches!(load(dir.path()), Err(FoldStoreError::Format { .. })),
                "{text}"
            );
        }
    }

    #[test]
    fn the_file_is_bounded() {
        let many: HashMap<String, bool> = (0..MAX_KEYS + 5)
            .map(|i| (format!("{i:06}"), true))
            .collect();
        assert_eq!(clamp(many).len(), MAX_KEYS);
    }
}
