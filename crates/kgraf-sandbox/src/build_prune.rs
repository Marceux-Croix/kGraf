//! Removing old variants, and outputs no cargo record accounts for, from a
//! kept build folder.
//!
//! The folder is judged from cargo's own records
//! ([`crate::cargo_fingerprints`]), read as data. Nothing is run in it: it is
//! worker-written, and cargo there would run the worker's build scripts
//! outside the sandbox.
//!
//! Which units stay: the [`VARIANT_CAP`] newest variants of each target,
//! and what they were built against ([`crate::variant_cap`]). A variant
//! cargo reuses after a revert keeps its old hash-file time, and two
//! variants of one target (`cargo build`, then `cargo test` with
//! dev-dependency features) can both be in use; in the rare case where a
//! current variant is past the cap, the next build compiles it again.
//!
//! What is removed: every top-level entry of a profile folder's `deps`,
//! `build` and `.fingerprint` whose name carries a metadata hash no kept
//! unit has. That is the variants past the cap and what was built against
//! them, what a build that never finished left (a record folder with only
//! `invoked.timestamp` and `output-*`, and any partial outputs), and outputs
//! whose record folder is gone. Names without a hash (uplifted copies) are
//! left.
//!
//! Durability:
//! - When any record is missing, garbled, unknown or over the caps, or two
//!   units hold one fingerprint, or the dependencies form a cycle (cargo
//!   writes neither), nothing is removed and the reason is returned.
//! - Each entry is first moved by an atomic rename into a trash folder outside
//!   the kept folder, record folders first, then the trash is deleted. A
//!   delete that stops partway never leaves a record without its hash file in
//!   the kept folder.
//!
//! Trust: the records are worker-written. A forged record can keep junk (it
//! stays, bounded by the pool's limits) or make a unit's outputs look
//! unaccounted for (they are removed, and the next build compiles it again).
//! It cannot reach outside the folder: names come from listing it, and links
//! are moved and removed as links, never followed.
//!
//! Call only on a folder no worker can reach (`WorkspaceManager::keep_build`'s
//! staging folder), after `keep_cache_only`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::build_folder::{is_real_dir, remove_tree};
use crate::cargo_fingerprints::{
    FINGERPRINT_DIR, Unit, meta_in_name, profile_dirs, read_units, sorted_names,
};
use crate::variant_cap::{VARIANT_CAP, kept_metas};

/// The profile subfolders whose entries are named by metadata hash
/// (`keep_cache_only` has already removed `examples`).
const HASHED_DIRS: [&str; 3] = [FINGERPRINT_DIR, "deps", "build"];

/// The folder, made in the caller's kGraf-only folder, that removed entries
/// are moved into before they are deleted.
pub const TRASH_DIR: &str = ".prune-trash";

/// What [`prune_old_outputs`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pruned {
    /// `entries` top-level entries removed, `bytes` in their files with a
    /// single link (a lower bound: what could not be measured is not
    /// counted). `failed` entries could not be moved out; `error` is the
    /// first such error, or the trash delete's.
    Done {
        entries: u64,
        bytes: u64,
        failed: u64,
        error: Option<String>,
    },
    /// Nothing removed, for this reason.
    Skipped(String),
}

/// The metadata hashes of every unit in `units`, or why the records are
/// refused (two units hold one fingerprint).
pub fn current_metas(units: &[Unit]) -> Result<HashSet<String>, String> {
    let mut holder: HashMap<u64, &Unit> = HashMap::with_capacity(units.len());
    for unit in units {
        let Some(fp) = unit.fingerprint else { continue };
        if let Some(other) = holder.insert(fp, unit) {
            return Err(format!(
                "two units hold one fingerprint ({}-{} {} and {}-{} {})",
                other.package, other.meta, other.kind, unit.package, unit.meta, unit.kind
            ));
        }
    }
    Ok(units.iter().map(|u| u.meta.clone()).collect())
}

/// The top-level entries of `build` whose names carry a metadata hash not in
/// `current`, by hash, record folders first.
pub fn old_entries(
    build: &Path,
    current: &HashSet<String>,
) -> std::io::Result<BTreeMap<String, Vec<PathBuf>>> {
    let mut old: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for profile in profile_dirs(build)? {
        for sub in HASHED_DIRS {
            let dir = build.join(&profile).join(sub);
            if !is_real_dir(&dir) {
                continue;
            }
            for name in sorted_names(&dir)? {
                if let Some(meta) = meta_in_name(&name)
                    && !current.contains(meta)
                {
                    old.entry(meta.to_owned())
                        .or_default()
                        .push(dir.join(&name));
                }
            }
        }
    }
    for paths in old.values_mut() {
        // Stable: records first, then the order found.
        paths.sort_by_key(|p| {
            !p.parent()
                .and_then(Path::file_name)
                .is_some_and(|n| n == FINGERPRINT_DIR)
        });
    }
    Ok(old)
}

/// Remove the unaccounted outputs of the build folder `build` (see the
/// module doc), moving them first into [`TRASH_DIR`] in `outside`, a
/// kGraf-only folder beside `build` on the same volume. Never fails: what
/// could not be done is in the result.
pub fn prune_old_outputs(build: &Path, outside: &Path) -> Pruned {
    let units = match read_units(build) {
        Ok(units) => units,
        Err(why) => return Pruned::Skipped(why),
    };
    let current = match current_metas(&units).and_then(|_| kept_metas(&units, VARIANT_CAP)) {
        Ok(current) => current,
        Err(why) => return Pruned::Skipped(why),
    };
    let old = match old_entries(build, &current) {
        Ok(old) => old,
        Err(e) => return Pruned::Skipped(format!("the build folder cannot be listed: {e}")),
    };
    let (mut entries, mut bytes, mut failed, mut error) = (0, 0, 0, None);
    if old.is_empty() {
        return Pruned::Done {
            entries,
            bytes,
            failed,
            error,
        };
    }
    let trash = outside.join(TRASH_DIR);
    if let Err(e) = std::fs::create_dir(&trash) {
        return Pruned::Skipped(format!("the trash folder cannot be made: {e}"));
    }
    let mut next = 0u64;
    for paths in old.values() {
        for (i, path) in paths.iter().enumerate() {
            let size = single_link_bytes(path);
            next += 1;
            match std::fs::rename(path, trash.join(next.to_string())) {
                Ok(()) => {
                    entries += 1;
                    bytes += size;
                }
                Err(e) => {
                    // The rest of this unit stays: its record is either
                    // still in place with its outputs, or already gone.
                    failed += (paths.len() - i) as u64;
                    let shown = path.strip_prefix(build).unwrap_or(path);
                    error.get_or_insert_with(|| format!("{} not moved out: {e}", shown.display()));
                    break;
                }
            }
        }
    }
    if let Err(e) = remove_tree(&trash) {
        error.get_or_insert_with(|| format!("the trash folder not deleted: {e}"));
    }
    Pruned::Done {
        entries,
        bytes,
        failed,
        error,
    }
}

/// The bytes of the regular files with one link at and under `path`, never
/// through a link. Iterative: a deep tree cannot overflow the stack.
fn single_link_bytes(path: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(p) = stack.pop() {
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.is_file() {
            if crate::nofollow::links(&meta) == 1 {
                total += meta.len();
            }
        } else if is_real_dir(&p)
            && let Ok(it) = std::fs::read_dir(&p)
        {
            stack.extend(it.flatten().map(|e| e.path()));
        }
    }
    total
}

#[cfg(test)]
#[path = "build_prune_tests.rs"]
mod tests;
