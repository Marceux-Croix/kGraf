//! A tiny real cargo workspace for the build-folder prune tests: `app` (a
//! library, a binary, a build script and an integration test) and `app2`
//! depend on `vend`, a registry package served from a local directory source
//! in [`VEND_VERSIONS`] with an optional feature, and `app` on `util`, a path
//! package with two features. Builds run offline.

#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use kgraf_sandbox::cargo_fingerprints::read_units;

/// The versions of `vend` the local source serves.
pub const VEND_VERSIONS: [&str; 5] = ["0.1.0", "0.2.0", "0.3.0", "0.4.0", "0.5.0"];

pub struct Project {
    pub tmp: tempfile::TempDir,
    pub ws: PathBuf,
    pub target: PathBuf,
}

pub fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The fixture workspace in a new temporary folder, building into `target`
/// there.
pub fn project() -> Project {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let vendor = root.join("vendor");
    for v in VEND_VERSIONS {
        let dir = vendor.join(format!("vend-{v}"));
        write(
            &dir.join("Cargo.toml"),
            &format!(
                "[package]\nname = \"vend\"\nversion = \"{v}\"\nedition = \"2021\"\n\n\
                 [features]\nextra = []\n"
            ),
        );
        write(
            &dir.join("src/lib.rs"),
            "pub fn v() -> u32 { if cfg!(feature = \"extra\") { 2 } else { 1 } }\n",
        );
        // A directory source checks each package against this record.
        write(
            &dir.join(".cargo-checksum.json"),
            &format!("{{\"files\":{{}},\"package\":\"{}\"}}", "0".repeat(64)),
        );
    }
    let ws = root.join("ws");
    write(
        &ws.join(".cargo/config.toml"),
        &format!(
            "[source.crates-io]\nreplace-with = \"vendored\"\n\n\
             [source.vendored]\ndirectory = {:?}\n",
            vendor.display().to_string()
        ),
    );
    write(
        &ws.join("Cargo.toml"),
        "[workspace]\nmembers = [\"app\", \"app2\", \"util\"]\nresolver = \"2\"\n",
    );
    write(
        &ws.join("util/Cargo.toml"),
        "[package]\nname = \"util\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
         [features]\na = []\nb = []\n",
    );
    write(&ws.join("util/src/lib.rs"), "pub fn u() -> u32 { 3 }\n");
    write(
        &ws.join("app/build.rs"),
        "fn main() { println!(\"cargo:rerun-if-changed=build.rs\"); }\n",
    );
    write(
        &ws.join("app/src/lib.rs"),
        "pub fn a() -> u32 { vend::v() + util::u() }\n",
    );
    write(
        &ws.join("app/src/main.rs"),
        "fn main() { println!(\"{}\", app::a()); }\n",
    );
    write(
        &ws.join("app/tests/it.rs"),
        "#[test]\nfn t() { assert!(app::a() > 0); }\n",
    );
    write(
        &ws.join("app2/Cargo.toml"),
        "[package]\nname = \"app2\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
         [dependencies]\nvend = { version = \"0.1.0\", features = [\"extra\"] }\n",
    );
    write(
        &ws.join("app2/src/lib.rs"),
        "pub fn b() -> u32 { vend::v() }\n",
    );
    let p = Project {
        target: root.join("target"),
        ws,
        tmp,
    };
    set_vend(&p, "0.1.0", "[]");
    p
}

/// Point `app` at `vend` `version` with `features` (a TOML list).
pub fn set_vend(p: &Project, version: &str, features: &str) {
    write_app(
        p,
        &format!(
            "vend = {{ version = \"={version}\", features = {features} }}\n\
             util = {{ path = \"../util\" }}\n"
        ),
        "",
    );
}

/// Write `app`'s manifest with `deps` and `dev_deps` (TOML lines).
pub fn write_app(p: &Project, deps: &str, dev_deps: &str) {
    write(
        &p.ws.join("app/Cargo.toml"),
        &format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\n{deps}\n[dev-dependencies]\n{dev_deps}"
        ),
    );
}

/// Run cargo `args` in the fixture with `target` as its build folder; the
/// targets it compiled (not fresh), from its JSON report.
pub fn cargo(p: &Project, target: &Path, args: &[&str]) -> Vec<String> {
    let out = std::process::Command::new(env!("CARGO"))
        .current_dir(&p.ws)
        .args(args)
        .args(["--offline", "-j", "1", "--message-format=json"])
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_INCREMENTAL", "0")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("CARGO_BUILD_RUSTFLAGS")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "cargo {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.contains("\"reason\":\"compiler-artifact\"") && l.contains("\"fresh\":false"))
        .map(|l| {
            l.split("\"package_id\":\"")
                .nth(1)
                .and_then(|r| r.split('"').next())
                .unwrap_or(l)
                .to_owned()
        })
        .collect()
}

/// `cargo build` and `cargo test --no-run` of `app`.
pub fn build_app(p: &Project, target: &Path) -> Vec<String> {
    let mut built = cargo(p, target, &["build", "-p", "app"]);
    built.extend(cargo(p, target, &["test", "-p", "app", "--no-run"]));
    built
}

/// Every path under `dir`, relative to it, never through a link.
pub fn listing(dir: &Path) -> BTreeSet<PathBuf> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeSet<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            out.insert(path.strip_prefix(root).unwrap().to_path_buf());
            if e.file_type().unwrap().is_dir() {
                walk(root, &path, out);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(dir, dir, &mut out);
    out
}

/// The metadata hashes of `package`'s units in `target`.
pub fn metas(target: &Path, package: &str) -> BTreeSet<String> {
    read_units(target)
        .unwrap()
        .into_iter()
        .filter(|u| u.package == package)
        .map(|u| u.meta)
        .collect()
}
