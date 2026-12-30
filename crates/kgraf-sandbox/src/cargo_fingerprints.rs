//! Cargo's own per-unit fingerprint records in a build folder, read as data.
//!
//! The records are read, never acted on: no cargo, rustc or build script is
//! run. Format (read from builds by cargo 1.99): each profile folder
//! (`<build>/<profile>` or `<build>/<triple>/<profile>`) holds
//! `.fingerprint/<package>-<meta>/`, one folder per unit, where `<meta>` is the
//! unit's metadata hash, 16 lowercase hex digits, the same one cargo puts in
//! the unit's output names (`deps/lib<crate>-<meta>.rlib`, `build/<package>-<meta>/`).
//! In it, for each unit kind (`lib-<target>`, `bin-<target>`,
//! `test-integration-test-<target>`, `build-script-build-script-build`,
//! `run-build-script-build-script-build`, ...):
//! - a hash file holding the unit's fingerprint as 16 hex digits, the `u64`'s
//!   little-endian bytes; empty when cargo marked the unit dirty before a
//!   build that then failed;
//! - `<kind>.json` beside it, whose `deps` list is `[package id hash, extern
//!   name, public, fingerprint]` per dependency, with the unit's `features`,
//!   `profile` and `compile_kind`;
//! - cargo's side files: `dep-<kind>`, `output-<kind>`, `invoked.timestamp`.
//!
//! A folder with only `invoked.timestamp` and `output-*` is a unit whose first
//! build never finished; it has no record. Anything else (a hash file without
//! its record, a record without its hash file, a garbled value, an unknown
//! file, a link, a record over [`MAX_RECORD`] bytes, more units or
//! dependency names than the caps below) is refused: the caller then acts on
//! nothing.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::build_folder::is_real_dir;
use crate::nofollow::read_plain;

/// The folder of per-unit records in a profile folder.
pub const FINGERPRINT_DIR: &str = ".fingerprint";

/// A record larger than this is not cargo's (real ones are a few KiB).
pub const MAX_RECORD: u64 = 1 << 20;

/// More units than this in one build folder are refused, not read on: a
/// large workspace with every feature and profile variant has a few
/// thousand.
pub const MAX_UNITS: usize = 100_000;

/// More dependencies than this in one record are refused.
pub const MAX_DEPS_PER_UNIT: usize = 4_096;

/// More dependency names than this over all records are refused.
pub const MAX_EDGES: usize = 2_000_000;

/// One unit as its records describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    /// The profile folder the unit is in, relative to the build folder.
    pub profile_dir: PathBuf,
    /// The package name from the record folder's name.
    pub package: String,
    /// The metadata hash in the record folder's and outputs' names.
    pub meta: String,
    /// The hash file's name: the unit's kind and target.
    pub kind: String,
    /// The unit's fingerprint; `None` when cargo marked it dirty.
    pub fingerprint: Option<u64>,
    /// The fingerprints of the units it depends on.
    pub deps: Vec<u64>,
    /// The record's `features`, `profile` and `compile_kind` as written.
    pub features: String,
    pub profile: u64,
    pub compile_kind: u64,
    /// The hash file's modification time: when cargo last built the unit.
    /// `None` when it cannot be read.
    pub stamp: Option<std::time::SystemTime>,
}

/// The part of a record this reader needs; other fields are ignored.
#[derive(Deserialize)]
struct Record {
    features: String,
    profile: u64,
    compile_kind: u64,
    deps: Vec<(u64, String, bool, u64)>,
}

/// The profile folders of the build folder `build`, relative to it: each
/// real folder that holds `deps` or `.fingerprint`, at the top or one level
/// down (a target triple's folder).
pub fn profile_dirs(build: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in sorted_names(build)? {
        let top = build.join(&entry);
        if !is_real_dir(&top) {
            continue;
        }
        if is_profile(&top) {
            out.push(PathBuf::from(&entry));
            continue;
        }
        for inner in sorted_names(&top)? {
            if is_real_dir(&top.join(&inner)) && is_profile(&top.join(&inner)) {
                out.push(Path::new(&entry).join(inner));
            }
        }
    }
    Ok(out)
}

fn is_profile(dir: &Path) -> bool {
    is_real_dir(&dir.join("deps")) || is_real_dir(&dir.join(FINGERPRINT_DIR))
}

/// Every unit recorded in the build folder `build`, or why the records
/// cannot be trusted as cargo's (see the module doc).
pub fn read_units(build: &Path) -> Result<Vec<Unit>, String> {
    let profiles =
        profile_dirs(build).map_err(|e| format!("the build folder cannot be read: {e}"))?;
    if profiles.is_empty() {
        return Err("the build folder has no profile folder".into());
    }
    let mut units = Vec::new();
    let mut edges = 0usize;
    for profile in profiles {
        let records = build.join(&profile).join(FINGERPRINT_DIR);
        if !is_real_dir(&records) {
            return Err(format!("{} has no fingerprint records", profile.display()));
        }
        let names = sorted_names(&records)
            .map_err(|e| format!("{} cannot be read: {e}", profile.display()))?;
        for name in names {
            let shown = profile.join(FINGERPRINT_DIR).join(&name);
            let Some((package, meta)) = split_meta(&name) else {
                return Err(format!("{} is not a unit's record folder", shown.display()));
            };
            let dir = records.join(&name);
            if !is_real_dir(&dir) {
                return Err(format!("{} is not a real folder", shown.display()));
            }
            let before = units.len();
            read_unit_dir(&dir, &shown, &profile, package, meta, &mut units)?;
            if units.len() > MAX_UNITS {
                return Err(format!("more than {MAX_UNITS} units are recorded"));
            }
            edges += units[before..].iter().map(|u| u.deps.len()).sum::<usize>();
            if edges > MAX_EDGES {
                return Err(format!(
                    "the records name more than {MAX_EDGES} dependencies"
                ));
            }
        }
    }
    Ok(units)
}

/// The bytes of the record file at `path` (shown as `shown`): refused when
/// missing, unreadable, or over [`MAX_RECORD`].
fn read_record(path: &Path, shown: &Path) -> Result<Vec<u8>, String> {
    let bytes = read_plain(path, MAX_RECORD + 1)
        .map_err(|e| format!("{} cannot be read: {e}", shown.display()))?
        .ok_or_else(|| format!("{} is missing", shown.display()))?;
    if bytes.len() as u64 > MAX_RECORD {
        return Err(format!("{} is over {MAX_RECORD} bytes", shown.display()));
    }
    Ok(bytes)
}

/// The units recorded in one record folder, appended to `units`.
fn read_unit_dir(
    dir: &Path,
    shown: &Path,
    profile: &Path,
    package: &str,
    meta: &str,
    units: &mut Vec<Unit>,
) -> Result<(), String> {
    let names =
        sorted_names(dir).map_err(|e| format!("{} cannot be read: {e}", shown.display()))?;
    let mut kinds = Vec::new();
    let mut side = false;
    let mut never_built = true;
    for name in &names {
        let meta_data = std::fs::symlink_metadata(dir.join(name))
            .map_err(|e| format!("{} cannot be read: {e}", shown.join(name).display()))?;
        if !meta_data.is_file() {
            return Err(format!(
                "{} is not a plain file",
                shown.join(name).display()
            ));
        }
        if name == "invoked.timestamp" || name.starts_with("output-") {
            continue;
        }
        never_built = false;
        if name.starts_with("dep-") {
            side = true;
        } else if let Some(kind) = name.strip_suffix(".json") {
            kinds.push(kind.to_owned());
        } else if !names.iter().any(|n| *n == format!("{name}.json")) {
            return Err(format!(
                "{} has no record beside it",
                shown.join(name).display()
            ));
        }
    }
    if never_built {
        // A first build that never finished: no record, nothing to keep.
        return Ok(());
    }
    if kinds.is_empty() && side {
        return Err(format!("{} has side files but no record", shown.display()));
    }
    for kind in kinds {
        let hash_path = dir.join(&kind);
        let shown_hash = shown.join(&kind);
        let hash = read_record(&hash_path, &shown_hash)?;
        let stamp = std::fs::symlink_metadata(&hash_path)
            .and_then(|m| m.modified())
            .ok();
        let fingerprint = parse_fingerprint(&hash)
            .ok_or_else(|| format!("{} is not a fingerprint", shown_hash.display()))?;
        let json_path = dir.join(format!("{kind}.json"));
        let shown_json = shown.join(format!("{kind}.json"));
        let bytes = read_record(&json_path, &shown_json)?;
        let record: Record = serde_json::from_slice(&bytes)
            .map_err(|e| format!("{} is not a fingerprint record: {e}", shown_json.display()))?;
        if record.deps.len() > MAX_DEPS_PER_UNIT {
            return Err(format!(
                "{} names more than {MAX_DEPS_PER_UNIT} dependencies",
                shown_json.display()
            ));
        }
        units.push(Unit {
            profile_dir: profile.to_path_buf(),
            package: package.to_owned(),
            meta: meta.to_owned(),
            kind,
            fingerprint,
            deps: record.deps.iter().map(|d| d.3).collect(),
            features: record.features,
            profile: record.profile,
            compile_kind: record.compile_kind,
            stamp,
        });
    }
    Ok(())
}

/// A hash file's value: `Some(None)` when empty (dirty), `Some(Some(_))`
/// for 16 hex digits, `None` otherwise.
fn parse_fingerprint(bytes: &[u8]) -> Option<Option<u64>> {
    if bytes.is_empty() {
        return Some(None);
    }
    if bytes.len() != 16 || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut le = [0u8; 8];
    for (i, pair) in bytes.chunks(2).enumerate() {
        let text = std::str::from_utf8(pair).ok()?;
        le[i] = u8::from_str_radix(text, 16).ok()?;
    }
    Some(Some(u64::from_le_bytes(le)))
}

/// `<package>-<meta>` split at its last dash, when `<meta>` is 16 lowercase
/// hex digits and the package name is not empty.
pub fn split_meta(name: &str) -> Option<(&str, &str)> {
    let (package, meta) = name.rsplit_once('-')?;
    (!package.is_empty() && is_meta(meta)).then_some((package, meta))
}

/// The metadata hash in an output's name: the first `-` followed by 16
/// lowercase hex digits and then the end of the name or a `.`
/// (`libdep-<meta>.rlib`, `app-<meta>`, `app-<meta>.app.<cgu>-cgu.0.rcgu.o`,
/// `dep-<meta>`). `None` for a name with none (an uplifted copy).
pub fn meta_in_name(name: &str) -> Option<&str> {
    let bytes = name.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if *b != b'-' || i == 0 {
            continue;
        }
        let start = i + 1;
        let end = start + 16;
        if end > bytes.len() {
            break;
        }
        let candidate = &name[start..end];
        if is_meta(candidate) && (end == bytes.len() || bytes[end] == b'.') {
            return Some(candidate);
        }
    }
    None
}

fn is_meta(text: &str) -> bool {
    text.len() == 16
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The names in `dir`, sorted; a name that is not valid UTF-8 is an error
/// (cargo writes none).
pub(crate) fn sorted_names(dir: &Path) -> std::io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let name = entry?.file_name();
        let name = name.into_string().map_err(|n| {
            std::io::Error::other(format!("{} is not a UTF-8 name", Path::new(&n).display()))
        })?;
        names.push(name);
    }
    names.sort();
    Ok(names)
}

#[cfg(test)]
#[path = "cargo_fingerprints_tests.rs"]
mod tests;
