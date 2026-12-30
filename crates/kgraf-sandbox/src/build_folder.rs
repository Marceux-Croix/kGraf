//! The rules a worker-written build folder must meet before kGraf keeps,
//! moves, pools or clones it, and how such a folder is deleted.
//!
//! A worker's shell writes its build folder, so the folder is untrusted data:
//! - It may be a link. A link named `target` that points at a folder the
//!   sandbox denies would make a later clone copy that folder into another
//!   worker's readable scratch folder. Only a real directory is ever kept
//!   ([`is_real_dir`]); inside a kept folder only regular files and real
//!   folders stay (links, FIFOs and sockets are removed).
//! - It may hold state cargo does not fingerprint (`target/tmp`, `doc`,
//!   `criterion`, `nextest`, uplifted binaries). Only cargo's own per-unit
//!   records and outputs, and its record of the compiler, are kept
//!   ([`keep_cache_only`]). Call it only on a folder no worker can reach.
//! - It may carry files the host cannot delete as they are (no write
//!   permission, a user immutable flag). [`remove_tree`] restores both first.

use std::path::Path;

/// The per-profile folders cargo fingerprints and reuses.
pub const CACHE_DIRS: [&str; 4] = ["deps", "build", ".fingerprint", "incremental"];

/// Whether `path` is a real directory: not a link, and on Windows not any
/// other reparse point (a junction or a mount point).
pub fn is_real_dir(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => meta.is_dir() && !is_reparse(&meta),
        Err(_) => false,
    }
}

#[cfg(windows)]
fn is_reparse(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse(meta: &std::fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

/// Reduce the build folder `build` (a real directory) to cargo's reusable
/// cache: in each profile folder (`<build>/<profile>` or
/// `<build>/<triple>/<profile>`, one that holds `deps` or `.fingerprint`)
/// only [`CACHE_DIRS`] stay; every other entry, every link and every reparse
/// point anywhere in what stays, is removed.
pub fn keep_cache_only(build: &Path) -> std::io::Result<()> {
    for entry in read_dir(build)? {
        let path = entry.path();
        if is_real_dir(&path) && is_profile(&path) {
            prune_profile(&path)?;
        } else if is_real_dir(&path) && read_dir(&path)?.iter().any(|e| is_profile(&e.path())) {
            // A target triple's folder: its profiles stay, pruned.
            for inner in read_dir(&path)? {
                let p = inner.path();
                if is_real_dir(&p) && is_profile(&p) {
                    prune_profile(&p)?;
                } else {
                    remove_any(&p)?;
                }
            }
        } else if entry.file_name() == RUSTC_INFO && is_single_plain_file(&path) {
            // Cargo's own record of the compiler that built the folder:
            // kept so a later check has something to compare.
        } else {
            remove_any(&path)?;
        }
    }
    Ok(())
}

/// Cargo's record of the compiler it ran, at the top of a build folder.
pub const RUSTC_INFO: &str = ".rustc_info.json";

fn is_single_plain_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && crate::nofollow::links(&m) == 1)
}

fn is_profile(dir: &Path) -> bool {
    is_real_dir(&dir.join("deps")) || is_real_dir(&dir.join(".fingerprint"))
}

fn prune_profile(profile: &Path) -> std::io::Result<()> {
    for entry in read_dir(profile)? {
        let path = entry.path();
        let name = entry.file_name();
        let kept = CACHE_DIRS.iter().any(|d| name == *d);
        if kept && is_real_dir(&path) {
            remove_odd_in(&path)?;
        } else {
            remove_any(&path)?;
        }
    }
    Ok(())
}

/// Remove everything under `dir` that is not a regular file or a real
/// folder: links, reparse points, FIFOs, sockets. A FIFO kept and copied
/// would hang the next tool that reads it. Never follows a link.
fn remove_odd_in(dir: &Path) -> std::io::Result<()> {
    for entry in read_dir(dir)? {
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() || is_reparse(&meta) {
            remove_link(&path)?;
        } else if meta.is_dir() {
            remove_odd_in(&path)?;
        } else if !meta.is_file() {
            std::fs::remove_file(&path)?;
        }
    }
    Ok(())
}

fn remove_link(path: &Path) -> std::io::Result<()> {
    // A directory link on Windows is removed as a directory.
    std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
}

fn remove_any(path: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() && !is_reparse(&meta) {
        remove_tree(path)
    } else if meta.file_type().is_symlink() || is_reparse(&meta) {
        remove_link(path)
    } else {
        std::fs::remove_file(path)
    }
}

fn read_dir(dir: &Path) -> std::io::Result<Vec<std::fs::DirEntry>> {
    std::fs::read_dir(dir)?.collect()
}

/// Delete the tree at `path` (absent is no error). When a plain delete
/// fails, write permission is restored on its folders and user flags are
/// cleared, never through a link and never on a file another path shares,
/// and the delete is tried again. Call it only on a folder no worker process
/// can reach: a kGraf-only folder, or a tree whose processes have ended.
pub fn remove_tree(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => {}
    }
    make_removable(path);
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Best effort: what cannot be changed is reported by the delete after it.
/// Only folders get their permission back (unlinking a file needs write
/// permission on its folder, not on the file). A file keeps its mode; one
/// with a single link has its user flags cleared (an immutable file cannot
/// be unlinked), one with more links is left alone: it is also a file
/// outside the tree.
///
/// Every step works on a file descriptor opened with `O_NOFOLLOW` relative
/// to its parent's descriptor, and checks that the opened item is the one it
/// examined, so a component swapped for a link meanwhile is never followed.
#[cfg(unix)]
fn make_removable(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let (Ok(parent), Ok(name)) = (
        std::ffi::CString::new(parent.as_os_str().as_bytes()),
        std::ffi::CString::new(name.as_bytes()),
    ) else {
        return;
    };
    // SAFETY: `parent` is a valid C string; the descriptor is closed below.
    let pfd = unsafe {
        libc::open(
            parent.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    if pfd < 0 {
        return;
    }
    fix_child(pfd, &name);
    // SAFETY: `pfd` was opened above and is not used after this.
    unsafe { libc::close(pfd) };
}

#[cfg(not(unix))]
fn make_removable(_path: &Path) {
    // Windows: a folder's read-only attribute does not stop a delete, and a
    // file's is left as it is (documented limit: such a file stays, and the
    // failed delete is reported).
}

/// The identity of what `fstatat` or `fstat` found.
#[cfg(unix)]
fn ident(st: &libc::stat) -> (u64, u64) {
    #[allow(clippy::unnecessary_cast)]
    (st.st_dev as u64, st.st_ino as u64)
}

/// Make the child `name` of the folder open at `pfd` removable (see
/// [`make_removable`]), and everything in it when it is a folder.
#[cfg(unix)]
fn fix_child(pfd: libc::c_int, name: &std::ffi::CStr) {
    // SAFETY: `stat` is written by the call; `name` is a valid C string.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstatat(pfd, name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
        return;
    }
    let kind = st.st_mode & libc::S_IFMT;
    if kind == libc::S_IFREG {
        #[allow(clippy::unnecessary_cast)]
        if st.st_nlink as u64 == 1 {
            clear_file_flags(pfd, name, ident(&st));
        }
        return;
    }
    if kind != libc::S_IFDIR {
        // A link, a device, a FIFO: never touched.
        return;
    }
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    // SAFETY: valid descriptor and C string.
    let mut fd = unsafe { libc::openat(pfd, name.as_ptr(), flags) };
    if fd < 0 {
        // No read permission: give it back without opening for reading.
        add_owner_rwx(pfd, name, ident(&st));
        fd = unsafe { libc::openat(pfd, name.as_ptr(), flags) };
        if fd < 0 {
            return;
        }
    }
    // SAFETY: `fd` is open; `now` is written by the call.
    let mut now: libc::stat = unsafe { std::mem::zeroed() };
    let same = unsafe { libc::fstat(fd, &mut now) } == 0 && ident(&now) == ident(&st);
    if same {
        // SAFETY: `fd` is an open folder this process checked.
        unsafe {
            libc::fchmod(fd, (now.st_mode & 0o7777) | 0o700);
        }
        #[cfg(any(target_os = "macos", target_os = "freebsd"))]
        unsafe {
            libc::fchflags(fd, 0);
        }
        for child in names_in(fd) {
            fix_child(fd, &child);
        }
    }
    // SAFETY: `fd` was opened above.
    unsafe { libc::close(fd) };
}

/// The entries of the folder open at `fd`, without `.` and `..`.
#[cfg(unix)]
fn names_in(fd: libc::c_int) -> Vec<std::ffi::CString> {
    let mut names = Vec::new();
    // SAFETY: `dup` gives `fdopendir` its own descriptor, which `closedir`
    // closes; each entry's name is a NUL-terminated string valid until the
    // next `readdir`.
    unsafe {
        let own = libc::dup(fd);
        if own < 0 {
            return names;
        }
        let dir = libc::fdopendir(own);
        if dir.is_null() {
            libc::close(own);
            return names;
        }
        loop {
            let entry = libc::readdir(dir);
            if entry.is_null() {
                break;
            }
            let name = std::ffi::CStr::from_ptr((*entry).d_name.as_ptr());
            let bytes = name.to_bytes();
            if bytes != b"." && bytes != b".." {
                names.push(name.to_owned());
            }
        }
        libc::closedir(dir);
    }
    names
}

/// Give the owner read, write and search on the folder `name` in `pfd`,
/// never through a link: by `fchmodat` with no-follow on macOS, and through
/// an `O_PATH` descriptor on Linux (which `fchmodat` cannot do there).
#[cfg(unix)]
fn add_owner_rwx(pfd: libc::c_int, name: &std::ffi::CStr, expect: (u64, u64)) {
    let mode = 0o700;
    #[cfg(any(target_os = "macos", target_os = "freebsd"))]
    {
        let _ = expect;
        // SAFETY: valid descriptor and C string.
        unsafe {
            libc::fchmodat(pfd, name.as_ptr(), mode, libc::AT_SYMLINK_NOFOLLOW);
        }
    }
    #[cfg(target_os = "linux")]
    {
        // SAFETY: valid descriptor and C string; the descriptor is closed.
        unsafe {
            let fd = libc::openat(
                pfd,
                name.as_ptr(),
                libc::O_PATH | libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_CLOEXEC,
            );
            if fd < 0 {
                return;
            }
            let mut st: libc::stat = std::mem::zeroed();
            if libc::fstat(fd, &mut st) == 0 && ident(&st) == expect {
                let proc_path = format!("/proc/self/fd/{fd}");
                if let Ok(c) = std::ffi::CString::new(proc_path) {
                    libc::chmod(c.as_ptr(), mode);
                }
            }
            libc::close(fd);
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "freebsd", target_os = "linux")))]
    {
        let _ = (pfd, name, mode, expect);
    }
}

/// Clear the user flags (`uchg`, `uappnd`) of a single-link file, through a
/// descriptor checked to be the file examined. macOS and BSD only.
#[cfg(unix)]
fn clear_file_flags(pfd: libc::c_int, name: &std::ffi::CStr, expect: (u64, u64)) {
    #[cfg(any(target_os = "macos", target_os = "freebsd"))]
    // SAFETY: valid descriptor and C string; the descriptor is closed.
    unsafe {
        let fd = libc::openat(
            pfd,
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
        );
        if fd < 0 {
            return;
        }
        let mut st: libc::stat = std::mem::zeroed();
        #[allow(clippy::unnecessary_cast)]
        if libc::fstat(fd, &mut st) == 0
            && ident(&st) == expect
            && st.st_nlink as u64 == 1
            && st.st_flags != 0
        {
            libc::fchflags(fd, 0);
        }
        libc::close(fd);
    }
    #[cfg(not(any(target_os = "macos", target_os = "freebsd")))]
    {
        let _ = (pfd, name, expect);
    }
}

#[cfg(test)]
#[path = "build_folder_tests.rs"]
mod tests;
