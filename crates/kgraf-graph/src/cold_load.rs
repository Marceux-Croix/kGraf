//! Deferring secondary indexes while a cold load fills an empty store.
//!
//! Every node and edge id is a hash, so an insert lands on a random leaf of each
//! b-tree it touches. Each secondary index on `nodes`, `edges` and `call_sites`
//! adds one more random leaf per row. On a store that holds no files yet, the
//! rows of a whole pass can be written with those indexes absent and the indexes
//! built afterwards from the finished table, in one sorted pass each.
//!
//! Safety: an index only speeds a query up. Without it SQLite scans the table
//! and returns the same rows, so a reader that opens the store mid-pass sees a
//! correct, slower answer, never an empty one. The index the per-file write
//! itself reads (`nodes_file`) is not deferred, so a file's rewrite stays a
//! lookup. A crash mid-pass leaves the indexes missing until the next open, which
//! runs the schema's `CREATE INDEX IF NOT EXISTS` statements.

use crate::error::Result;
use rusqlite::Connection;
use std::cell::Cell;

/// A deferrable index: its name and the statement that builds it. Kept equal to
/// the schema's definitions by a test.
pub(crate) const DEFERRED: &[(&str, &str)] = &[
    (
        "nodes_name",
        "CREATE INDEX IF NOT EXISTS nodes_name ON nodes(name)",
    ),
    (
        "nodes_qualified",
        "CREATE INDEX IF NOT EXISTS nodes_qualified ON nodes(qualified_name)",
    ),
    (
        "nodes_kind",
        "CREATE INDEX IF NOT EXISTS nodes_kind ON nodes(kind)",
    ),
    (
        "edges_src",
        "CREATE INDEX IF NOT EXISTS edges_src ON edges(src, kind)",
    ),
    (
        "edges_dst",
        "CREATE INDEX IF NOT EXISTS edges_dst ON edges(dst, kind)",
    ),
    (
        "call_sites_name",
        "CREATE INDEX IF NOT EXISTS call_sites_name ON call_sites(callee_name)",
    ),
];

/// The indexes of one cold pass, dropped at [`ColdLoad::begin`] and rebuilt by
/// [`ColdLoad::restore`]. `restore` is idempotent, so a caller can call it on the
/// success path (before the steps that need the indexes) and again on the error
/// path.
pub(crate) struct ColdLoad<'c> {
    conn: &'c Connection,
    /// True while the indexes are dropped and not yet rebuilt.
    dropped: Cell<bool>,
}

impl<'c> ColdLoad<'c> {
    /// Drop the deferrable indexes when the store holds no file rows; otherwise
    /// do nothing (an incremental pass reads and rewrites existing rows through
    /// them).
    pub(crate) fn begin(conn: &'c Connection) -> Result<Self> {
        let empty: bool = conn.query_row("SELECT NOT EXISTS (SELECT 1 FROM files)", [], |row| {
            row.get(0)
        })?;
        if empty {
            for (name, _) in DEFERRED {
                conn.execute_batch(&format!("DROP INDEX IF EXISTS {name}"))?;
            }
        }
        Ok(Self {
            conn,
            dropped: Cell::new(empty),
        })
    }

    /// Whether the indexes are currently dropped.
    #[cfg(test)]
    pub(crate) fn is_deferred(&self) -> bool {
        self.dropped.get()
    }

    /// Build every dropped index. No-op when none was dropped or already rebuilt.
    pub(crate) fn restore(&self) -> Result<()> {
        if !self.dropped.get() {
            return Ok(());
        }
        for (_, create) in DEFERRED {
            self.conn.execute_batch(create)?;
        }
        self.dropped.set(false);
        Ok(())
    }
}

#[cfg(test)]
#[path = "cold_load_tests.rs"]
mod tests;
