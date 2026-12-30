//! Golden files: text a test produces, pinned under `tests/goldens/`.
//!
//! A test compares its text with `tests/goldens/<name>.golden` and fails with
//! a line diff when they differ. To accept a change on purpose, run the test
//! with `KGRAF_UPDATE_GOLDENS=1`: each golden is written from what the test
//! produced, and the diff then shows in review like any other change.
//!
//! ```text
//! KGRAF_UPDATE_GOLDENS=1 cargo test -p kgraf-orchestrator --test call_goldens
//! ```

use std::path::PathBuf;

/// The variable that rewrites goldens instead of comparing them.
pub const UPDATE: &str = "KGRAF_UPDATE_GOLDENS";

fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("goldens")
        .join(format!("{name}.golden"))
}

/// Whether this run rewrites goldens.
fn updating() -> bool {
    std::env::var(UPDATE).is_ok_and(|v| v == "1")
}

/// `actual` against the golden `name`; rewrites it under [`UPDATE`].
pub fn assert_golden(name: &str, actual: &str) {
    let path = path(name);
    if updating() {
        std::fs::write(&path, actual).unwrap_or_else(|e| panic!("write {path:?}: {e}"));
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("no golden {path:?} ({e}); run once with {UPDATE}=1 to write it")
    });
    if want != actual {
        let diff = similar::TextDiff::from_lines(want.as_str(), actual)
            .unified_diff()
            .header("golden", "this run")
            .to_string();
        panic!(
            "{name} differs from its golden; if the change is intended, run with \
             {UPDATE}=1 and review the diff:\n{diff}"
        );
    }
}
