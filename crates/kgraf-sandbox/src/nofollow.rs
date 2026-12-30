//! File access for host-side code on paths a worker could have written.
//!
//! The rule: the host never reads, writes or changes a file in a worker's
//! tree, scratch or build folder through a link, and never acts on a file
//! another path shares (a hard link to a file outside). Each helper opens
//! the last path component with `O_NOFOLLOW` and checks the opened file
//! itself (`fstat`), so what it acts on is what it checked, even if the path
//! changes after the check. The parent folders on such paths are kGraf's own
//! (the workspace base and its `.scratch`), which no worker can replace.
//!
//! Windows: there is no `O_NOFOLLOW`; a link is refused by a check of the
//! path before the open, and the link count is not read (documented limit).

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

/// Open the plain file at `path` without following a link, for reading or
/// writing (never creating). Refused unless the opened file is a regular file
/// with one link.
pub fn open_plain(path: &Path, write: bool) -> std::io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(write);
    no_follow(&mut opts);
    #[cfg(not(unix))]
    refuse_link(path)?;
    let file = opts.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(std::io::Error::other(format!(
            "{} is not a plain file",
            path.display()
        )));
    }
    if links(&meta) > 1 {
        return Err(std::io::Error::other(format!(
            "{} shares its contents with another path ({} links)",
            path.display(),
            links(&meta)
        )));
    }
    Ok(file)
}

/// The bytes of the plain file at `path` (see [`open_plain`]); `None` when
/// nothing is there. At most `max` bytes are read.
pub fn read_plain(path: &Path, max: u64) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(_) => {}
    }
    let mut bytes = Vec::new();
    open_plain(path, false)?.take(max).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

/// Replace whatever is at `path` (a file, a link, nothing) by a new file
/// holding `bytes`: written to a new file beside it (created exclusively, so
/// never through a link), then renamed over it. A rename replaces a link
/// itself and never writes through it.
pub fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // A random part, so a worker cannot plant the name in advance; a name
    // taken anyway is tried once more with a new one.
    let mut tries = 0;
    let (temp, mut file) = loop {
        let temp = parent.join(format!(".{name}.kgraf-{}", random_part()?));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        no_follow(&mut opts);
        match opts.open(&temp) {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries == 0 => tries += 1,
            Err(e) => return Err(e),
        }
    };
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let renamed = written.and_then(|()| std::fs::rename(&temp, path));
    if renamed.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    renamed
}

/// 16 random hex digits from the operating system.
fn random_part() -> std::io::Result<String> {
    let mut b = [0u8; 8];
    getrandom::fill(&mut b).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

#[cfg(unix)]
fn no_follow(opts: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    // Non-blocking: a FIFO planted at the path must not hang the open.
    opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
}

#[cfg(not(unix))]
fn no_follow(_opts: &mut OpenOptions) {}

#[cfg(not(unix))]
fn refuse_link(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(std::io::Error::other(format!(
            "{} is a link",
            path.display()
        ))),
        _ => Ok(()),
    }
}

#[cfg(unix)]
pub(crate) fn links(meta: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.nlink()
}

#[cfg(not(unix))]
pub(crate) fn links(_meta: &std::fs::Metadata) -> u64 {
    1
}

#[cfg(test)]
#[path = "nofollow_tests.rs"]
mod tests;
