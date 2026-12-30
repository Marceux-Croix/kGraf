use super::*;
use crate::index::Indexer;
use crate::store::GraphStore;
use std::collections::BTreeSet;
use std::fs;

fn tree_with_files(n: usize) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    for i in 0..n {
        fs::write(
            dir.path().join(format!("m{i}.rs")),
            format!("pub fn f{i}() {{ shared(); }}\npub fn shared() {{}}\n"),
        )
        .expect("write");
    }
    dir
}

fn index_names(store: &GraphStore) -> BTreeSet<String> {
    let mut stmt = store
        .conn()
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name NOT LIKE 'sqlite_%'")
        .expect("prepare");
    stmt.query_map([], |row| row.get::<_, String>(0))
        .expect("query")
        .collect::<rusqlite::Result<_>>()
        .expect("rows")
}

/// The statements here must build what the schema builds, or a cold load would
/// leave a different index set than an open does.
#[test]
fn the_deferred_statements_build_the_schemas_indexes() {
    let tree = tempfile::tempdir().expect("tempdir");
    let store = GraphStore::open_in_memory(tree.path()).expect("store");
    let schema_defs = |store: &GraphStore| -> BTreeSet<(String, String)> {
        let mut stmt = store
            .conn()
            .prepare("SELECT name, sql FROM sqlite_master WHERE type = 'index' AND sql IS NOT NULL")
            .expect("prepare");
        stmt.query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))
            .expect("query")
            .collect::<rusqlite::Result<_>>()
            .expect("rows")
    };
    let squash = |s: String| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let before: BTreeSet<_> = schema_defs(&store)
        .into_iter()
        .filter(|(name, _)| DEFERRED.iter().any(|(d, _)| d == name))
        .map(|(n, s)| (n, squash(s)))
        .collect();
    assert_eq!(
        before.len(),
        DEFERRED.len(),
        "a deferred index is not in the schema"
    );
    let cold = ColdLoad::begin(store.conn()).expect("begin");
    assert!(cold.is_deferred());
    cold.restore().expect("restore");
    let after: BTreeSet<_> = schema_defs(&store)
        .into_iter()
        .filter(|(name, _)| DEFERRED.iter().any(|(d, _)| d == name))
        .map(|(n, s)| (n, squash(s)))
        .collect();
    assert_eq!(before, after);
}

/// With files already indexed, nothing is dropped: an incremental pass reads
/// and rewrites existing rows through the indexes.
#[test]
fn a_store_with_files_keeps_its_indexes() {
    let tree = tree_with_files(2);
    let store = GraphStore::open_in_memory(tree.path()).expect("store");
    Indexer::new(&store).index().expect("first pass");
    let indexes = index_names(&store);
    let cold = ColdLoad::begin(store.conn()).expect("begin");
    assert!(!cold.is_deferred());
    assert_eq!(index_names(&store), indexes);
}

/// A cold pass drops the indexes while it writes and ends with the same index
/// set an incremental store has.
#[test]
fn a_cold_pass_ends_with_every_index_built() {
    let tree = tree_with_files(5);
    let store = GraphStore::open_in_memory(tree.path()).expect("store");
    let fresh = index_names(&store);
    Indexer::new(&store).index().expect("pass");
    assert_eq!(index_names(&store), fresh);
}

/// While the indexes are dropped, a query by name answers from a scan with the
/// rows it would return with the index: a missing index is never an empty result.
#[test]
fn a_query_without_the_indexes_returns_the_same_rows() {
    let tree = tree_with_files(4);
    let store = GraphStore::open_in_memory(tree.path()).expect("store");
    Indexer::new(&store).index().expect("pass");
    let with_index = store.resolve_symbol("shared").expect("resolve");
    assert_eq!(with_index.len(), 4);
    let cold = {
        // Drop the indexes directly: the store has files, so `begin` would not.
        for (name, _) in DEFERRED {
            store
                .conn()
                .execute_batch(&format!("DROP INDEX {name}"))
                .expect("drop");
        }
        ColdLoad {
            conn: store.conn(),
            dropped: Cell::new(true),
        }
    };
    let without_index = store.resolve_symbol("shared").expect("resolve");
    assert_eq!(with_index, without_index);
    cold.restore().expect("restore");
    assert!(
        DEFERRED
            .iter()
            .all(|(name, _)| index_names(&store).contains(*name))
    );
}

/// A cold pass that reports an error (an unreadable file) still ends with every
/// index built, and `restore` can be called again without effect.
#[cfg(unix)]
#[test]
fn a_cold_pass_that_errors_still_ends_with_every_index_built() {
    use std::os::unix::fs::PermissionsExt;
    let tree = tree_with_files(3);
    let locked = tree.path().join("m0.rs");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
    if fs::read(&locked).is_ok() {
        return; // Running with rights that ignore modes: nothing to prove.
    }
    let store = GraphStore::open_in_memory(tree.path()).expect("store");
    let fresh = index_names(&store);
    let result = Indexer::new(&store).index();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).expect("chmod back");
    assert!(result.is_err());
    assert_eq!(index_names(&store), fresh);
}

/// `restore` twice is the same as once.
#[test]
fn restore_is_idempotent() {
    let tree = tempfile::tempdir().expect("tempdir");
    let store = GraphStore::open_in_memory(tree.path()).expect("store");
    let cold = ColdLoad::begin(store.conn()).expect("begin");
    cold.restore().expect("first");
    cold.restore().expect("second");
    assert!(!cold.is_deferred());
}
