//! The toolchain stamp kept beside a reused build folder.
//!
//! A build folder is reused only with the toolchain that built it. Cargo
//! already rebuilds a unit whose compiler changed, but a reused folder is
//! where any build tool can be misled, so the stamp is a second, independent
//! check: when it does not match, the folder is not reused at all.
//!
//! The stamp is never made by running a program the worker chose. A tree's
//! `rust-toolchain.toml` can name a toolchain by path, so running `rustc` in a
//! worker's tree would run whatever binary the worker put there, outside the
//! sandbox. [`RustToolchain`] runs `rustc -vV` in the user's own checkout and
//! only reads the bytes of the tree's toolchain files.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The file beside a build folder that holds its toolchain stamp.
pub const STAMP_FILE: &str = "toolchain-stamp";

/// The toolchain files whose bytes a stamp includes. Read, never run.
const TOOLCHAIN_FILES: [&str; 2] = ["rust-toolchain.toml", "rust-toolchain"];

/// A toolchain file larger than this is recorded by its size only: real ones
/// are a few lines, and the stamp stays small.
const MAX_TOOLCHAIN_FILE: u64 = 4096;

/// Names the toolchain that builds in a tree. Two equal ids mean a build
/// folder made under one is fit for the other.
pub trait ToolchainProbe: Send + Sync {
    /// The id for the tree at `tree`, or why none can be given (the caller
    /// then does not reuse the build folder).
    fn id(&self, tree: &Path) -> Result<String, String>;

    /// The compiler that builds in `tree`, by its `commit-hash:` line, or why
    /// it cannot be named here. By default read from [`Self::id`].
    fn compiler(&self, tree: &Path) -> Compiler {
        match self.id(tree) {
            Ok(id) => compiler_in(&id),
            Err(e) => Compiler::Unnamed(e),
        }
    }
}

/// The compiler a tree builds with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compiler {
    /// Its `commit-hash: <hash>` line from `rustc -vV`.
    Named(String),
    /// Why it cannot be named (no rustc, a pin other than the checkout's).
    Unnamed(String),
}

fn compiler_in(id: &str) -> Compiler {
    match id.lines().find(|l| l.starts_with("commit-hash: ")) {
        Some(line) => Compiler::Named(line.to_owned()),
        None => Compiler::Unnamed("no rustc reports a commit".into()),
    }
}

/// `rustc -vV` in the user's checkout, plus the bytes of the tree's toolchain
/// files. Where no `rustc` is installed the compiler part says so, so a
/// project with no Rust still reuses its trees.
#[derive(Debug, Clone)]
pub struct RustToolchain {
    /// The user's checkout: a directory whose toolchain choice is the user's.
    repo: PathBuf,
}

impl RustToolchain {
    pub fn new(repo: &Path) -> Self {
        Self {
            repo: repo.to_path_buf(),
        }
    }

    fn rustc_vv(&self) -> Result<String, String> {
        let mut cmd = Command::new("rustc");
        cmd.arg("-vV")
            .current_dir(&self.repo)
            // A pinned toolchain that is not installed is an answer, not a
            // download.
            .env("RUSTUP_AUTO_INSTALL", "0");
        // Through the spawn lock, so this child never inherits a descriptor
        // a sandboxed command is being started with.
        let out = kgraf_core::child_run::output(&mut cmd);
        match out {
            Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).into()),
            Ok(out) => Err(format!(
                "rustc -vV failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok("no rustc\n".into()),
            Err(e) => Err(format!("rustc -vV could not start: {e}")),
        }
    }
}

impl ToolchainProbe for RustToolchain {
    fn id(&self, tree: &Path) -> Result<String, String> {
        let mut id = self.rustc_vv()?;
        id.push_str(&toolchain_files(tree)?);
        Ok(id)
    }

    /// `rustc -vV` runs in the user's checkout (never in a worker's tree), so
    /// it names the tree's compiler only when the tree pins what the checkout
    /// pins.
    fn compiler(&self, tree: &Path) -> Compiler {
        match (toolchain_files(tree), toolchain_files(&self.repo)) {
            (Ok(a), Ok(b)) if a == b => {}
            (Ok(_), Ok(_)) => {
                return Compiler::Unnamed(
                    "the tree pins another toolchain than the checkout".into(),
                );
            }
            (Err(e), _) | (_, Err(e)) => return Compiler::Unnamed(e),
        }
        match self.rustc_vv() {
            Ok(text) => compiler_in(&text),
            Err(e) => Compiler::Unnamed(e),
        }
    }
}

/// The bytes of each toolchain file at the top of `tree`, one block per file.
/// A link is recorded as a link, never followed.
fn toolchain_files(tree: &Path) -> Result<String, String> {
    let mut text = String::new();
    for name in TOOLCHAIN_FILES {
        let path = tree.join(name);
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
        };
        if !meta.is_file() {
            text.push_str(&format!("{name}: not a plain file\n"));
        } else if meta.len() > MAX_TOOLCHAIN_FILE {
            text.push_str(&format!("{name}: {} bytes\n", meta.len()));
        } else {
            let bytes = crate::nofollow::read_plain(&path, MAX_TOOLCHAIN_FILE)
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?
                .unwrap_or_default();
            text.push_str(&format!(
                "{name}:\n{}\n",
                String::from_utf8_lossy(&bytes).trim_end()
            ));
        }
    }
    Ok(text)
}

/// The most a stamp or a compiler record may hold.
const MAX_RECORD: u64 = 1 << 20;

/// Write `id` as the stamp of the build folder `build` (beside it), by a new
/// file renamed over the old: whatever was there, a link included, is
/// replaced, never written through.
pub fn write_stamp(build: &Path, id: &str) -> std::io::Result<()> {
    crate::nofollow::replace_file(&stamp_path(build), id.as_bytes())
}

/// The stamp of the build folder `build`; `None` when it has none. Anything
/// but a plain file with one link is an error, never read through.
pub fn read_stamp(build: &Path) -> std::io::Result<Option<String>> {
    Ok(crate::nofollow::read_plain(&stamp_path(build), MAX_RECORD)?
        .map(|b| String::from_utf8_lossy(&b).into_owned()))
}

/// `<parent of build>/toolchain-stamp`.
pub fn stamp_path(build: &Path) -> PathBuf {
    build.parent().unwrap_or(Path::new(".")).join(STAMP_FILE)
}

/// Whether cargo's own record of the compiler that made `build`
/// (`.rustc_info.json`, which holds that compiler's `rustc -vV`) names the
/// compiler of `tree`. `Ok(Some(note))`: nothing could be compared, and why.
/// An unknown commit (`commit-hash: unknown`, some distribution builds)
/// cannot be compared either: a note, as for an unnamed compiler.
pub fn built_by(
    build: &Path,
    tree: &Path,
    probe: &dyn ToolchainProbe,
) -> Result<Option<String>, String> {
    let hash = match probe.compiler(tree) {
        Compiler::Named(hash) => hash,
        Compiler::Unnamed(why) => {
            return Ok(Some(format!("the builder was not checked: {why}")));
        }
    };
    if hash == "commit-hash: unknown" {
        // Some distribution builds report no commit: nothing to compare, as
        // with no compiler at all.
        return Ok(Some(
            "the builder was not checked: the compiler reports no commit".into(),
        ));
    }
    let info = build.join(".rustc_info.json");
    let text = match crate::nofollow::read_plain(&info, MAX_RECORD) {
        Ok(Some(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
        Ok(None) => {
            return Ok(Some(
                "the builder was not checked: no compiler record".into(),
            ));
        }
        Err(e) => return Err(format!("its compiler record cannot be read: {e}")),
    };
    if text.contains(&hash) {
        Ok(None)
    } else {
        Err(format!(
            "it was built by another compiler than the one now named ({hash})"
        ))
    }
}

#[cfg(test)]
#[path = "toolchain_stamp_tests.rs"]
mod tests;
