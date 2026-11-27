//! Finding the Python interpreter without starting a stub that asks the user
//! to install developer tools.
//!
//! On macOS, `/usr/bin/python3` is a shim: with the Command Line Tools (or
//! Xcode) absent, running it opens the system's install dialog. A probe that
//! runs on every project open would raise that dialog for a user who never
//! asked for Python. [`resolve`] finds the program on `PATH` by file lookup,
//! which starts nothing, and returns `None` for the shim when no developer
//! directory holds the real interpreter.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The file `program` names in a folder of `path`, if any is executable.
/// Looks only; starts nothing. Windows tries the `exe`, `cmd` and `bat`
/// extensions.
pub(crate) fn find_on_path(program: &str, path: &OsStr) -> Option<PathBuf> {
    let names: Vec<String> = if cfg!(windows) {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|ext| format!("{program}.{ext}"))
            .collect()
    } else {
        vec![program.to_owned()]
    };
    std::env::split_paths(path).find_map(|dir| {
        names
            .iter()
            .map(|n| dir.join(n))
            .find(|file| is_executable_file(file))
    })
}

fn is_executable_file(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        file.is_file()
    }
}

/// The folder that holds the system's developer-tools shims, which start
/// the install dialog when the tools are absent. Only macOS has them.
const SHIM_DIR: Option<&str> = if cfg!(target_os = "macos") {
    Some("/usr/bin")
} else {
    None
};

/// Whether `file` sits in `shim_dir`.
fn is_tools_shim(file: &Path, shim_dir: Option<&Path>) -> bool {
    shim_dir.is_some() && file.parent() == shim_dir
}

/// Whether the developer directory `dir` holds `program`, as the shim would
/// run it.
fn developer_dir_has(dir: &Path, program: &str) -> bool {
    is_executable_file(&dir.join("usr/bin").join(program))
}

/// The interpreter `program` that is safe to start, given the developer
/// directory the machine names (`developer_dir`: `DEVELOPER_DIR`, else the
/// output of `xcode-select -p`; `None` when none is set). A shim with no
/// developer directory behind it gives `None`, so nothing is started.
pub(crate) fn resolve_with(
    program: &str,
    path: &OsStr,
    developer_dir: Option<&Path>,
    shim_dir: Option<&Path>,
) -> Option<PathBuf> {
    let file = find_on_path(program, path)?;
    if is_tools_shim(&file, shim_dir)
        && !developer_dir.is_some_and(|d| developer_dir_has(d, program))
    {
        return None;
    }
    Some(file)
}

/// The developer directory of this machine, without opening a dialog:
/// `xcode-select -p` only prints a path.
#[cfg(target_os = "macos")]
fn developer_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("DEVELOPER_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let mut cmd = std::process::Command::new("/usr/bin/xcode-select");
    cmd.arg("-p")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let out = kgraf_core::child_run::output(&mut cmd).ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

#[cfg(not(target_os = "macos"))]
fn developer_dir() -> Option<PathBuf> {
    None
}

/// [`resolve_with`] on this process's `PATH` and this machine's developer
/// directory. Only asks the machine for the directory when the program is a
/// shim.
pub(crate) fn resolve(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let shim_dir = SHIM_DIR.map(Path::new);
    let file = find_on_path(program, &path)?;
    if !is_tools_shim(&file, shim_dir) {
        return Some(file);
    }
    resolve_with(program, &path, developer_dir().as_deref(), shim_dir)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tool(dir: &Path, name: &str) -> PathBuf {
        std::fs::create_dir_all(dir).expect("mkdir");
        let file = dir.join(name);
        std::fs::write(&file, "#!/bin/sh\n").expect("write");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        file
    }

    #[test]
    fn a_program_is_found_by_lookup_and_a_plain_file_is_not_one() {
        let d = tempfile::tempdir().expect("dir");
        let bin = d.path().join("bin");
        let file = tool(&bin, "python3");
        std::fs::write(bin.join("notexec"), "x").expect("write");
        let path = std::env::join_paths([&bin]).expect("path");
        assert_eq!(find_on_path("python3", &path), Some(file));
        assert_eq!(find_on_path("notexec", &path), None);
        assert_eq!(find_on_path("absent", &path), None);
    }

    #[test]
    fn a_program_outside_the_shim_folder_resolves_without_a_developer_directory() {
        let d = tempfile::tempdir().expect("dir");
        let file = tool(&d.path().join("bin"), "python3");
        let path = std::env::join_paths([d.path().join("bin")]).expect("path");
        let other = d.path().join("shims");
        assert_eq!(
            resolve_with("python3", &path, None, Some(&other)),
            Some(file)
        );
    }

    /// A program in the shim folder resolves only when a developer directory
    /// holds the real one: otherwise nothing may start it.
    #[test]
    fn a_shim_resolves_only_with_a_developer_directory_behind_it() {
        let d = tempfile::tempdir().expect("dir");
        let shims = d.path().join("shims");
        let shim = tool(&shims, "python3");
        let path = std::env::join_paths([&shims]).expect("path");
        let dev = d.path().join("dev");
        assert_eq!(resolve_with("python3", &path, None, Some(&shims)), None);
        assert_eq!(
            resolve_with("python3", &path, Some(&dev), Some(&shims)),
            None
        );
        tool(&dev.join("usr/bin"), "python3");
        assert_eq!(
            resolve_with("python3", &path, Some(&dev), Some(&shims)),
            Some(shim)
        );
    }
}
