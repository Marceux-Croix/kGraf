//! The size of one build folder as the host last measured it, and the disk
//! reading admission takes from the host.
//!
//! Admission (`kgraf_orchestrator::disk_admission`) does no file-system I/O.
//! This module is its probe. The estimate of one folder is the newest warm
//! pool entry's size, else the largest released build folder seen; both are
//! measured where the host already works on a folder off the async threads
//! (a release into the pool, and a background walk at open), never inside an
//! admission decision.

use kgraf_orchestrator::disk_admission::DiskProbe;
use kgraf_sandbox::build_folder::is_real_dir;
use kgraf_sandbox::warm_pool::WARM_DIR;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The scratch folder of the worktree base, one folder per workspace, each
/// holding that workspace's build folder (`kgraf_sandbox::workspace_build_dir`).
/// A test pins this name against a real workspace.
pub(crate) const SCRATCH_DIR: &str = ".scratch";

/// What the host measured of build folders. `0` is "not measured".
#[derive(Default)]
pub(crate) struct BuildSizes {
    newest_entry: AtomicU64,
    largest_released: AtomicU64,
}

impl BuildSizes {
    /// The size of one build folder to plan with, or `None` when no folder
    /// was measured yet.
    pub(crate) fn estimate(&self) -> Option<u64> {
        let entry = self.newest_entry.load(Ordering::Relaxed);
        let released = self.largest_released.load(Ordering::Relaxed);
        [entry, released].into_iter().find(|b| *b > 0)
    }

    /// A build folder was released (or kept) with this size.
    pub(crate) fn note_released(&self, bytes: u64) {
        self.largest_released.fetch_max(bytes, Ordering::Relaxed);
    }

    /// A build folder joined the warm pool, or the newest entry was
    /// measured, with this size.
    pub(crate) fn note_entry(&self, bytes: u64) {
        self.newest_entry.store(bytes, Ordering::Relaxed);
    }

    /// Measure the newest entry of the pool under `base`, on a thread of its
    /// own, so a large folder never delays the open. Until it ends there is
    /// no estimate, which leaves admission as the count rules make it.
    pub(crate) fn measure_pool_in_background(self: &Arc<Self>, base: &Path) {
        let dir = base.join(WARM_DIR);
        if !dir.is_dir() {
            return;
        }
        let sizes = self.clone();
        let spawned = std::thread::Builder::new()
            .name("kgraf-pool-size".into())
            .spawn(move || {
                if let Some(entry) = newest_entry(&dir) {
                    let bytes = tree_bytes(&entry);
                    // A release in the meantime is newer than this reading.
                    if sizes.newest_entry.load(Ordering::Relaxed) == 0 {
                        sizes.note_entry(bytes);
                    }
                }
            });
        if let Err(e) = spawned {
            eprintln!("kgraf: the warm build pool's size was not measured: {e}");
        }
    }
}

/// The newest complete entry of the pool in `dir`: entry names start with
/// the time they were made, so the greatest name is the newest.
fn newest_entry(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("entry-"))
        .max_by_key(|e| e.file_name())
        .map(|e| e.path())
}

/// The bytes a folder takes on disk, without following links. A folder that
/// cannot be read counts what could be read.
pub(crate) fn tree_bytes(root: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            // `DirEntry::metadata` does not follow a link.
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(allocated(&meta));
            }
        }
    }
    total
}

#[cfg(unix)]
fn allocated(meta: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks().saturating_mul(512)
}

#[cfg(not(unix))]
fn allocated(meta: &std::fs::Metadata) -> u64 {
    meta.len()
}

/// The host's disk reading for admission: the volume of the worktree base,
/// the folders under it, and the measured size of one.
pub(crate) struct HostDiskProbe {
    base: PathBuf,
    sizes: Arc<BuildSizes>,
}

impl HostDiskProbe {
    pub(crate) fn new(base: PathBuf, sizes: Arc<BuildSizes>) -> Self {
        Self { base, sizes }
    }
}

impl DiskProbe for HostDiskProbe {
    fn free_bytes(&self) -> Result<u64, String> {
        // The base is made at the first run; its volume is the nearest
        // folder that exists.
        let probe = self
            .base
            .ancestors()
            .find(|p| p.is_dir())
            .unwrap_or(&self.base);
        kgraf_sandbox::free_bytes(probe)
            .map_err(|e| format!("free space of {}: {e}", probe.display()))
    }

    fn build_estimate(&self) -> Option<u64> {
        self.sizes.estimate()
    }

    /// Build folders under live or kept worktrees. The warm pool's entries
    /// are not counted: they are the seed, not a folder an attempt grows.
    fn live_build_folders(&self) -> usize {
        std::fs::read_dir(self.base.join(SCRATCH_DIR))
            .map(|rd| {
                rd.flatten()
                    .filter(|e| is_real_dir(&e.path().join(kgraf_sandbox::BUILD_DIR)))
                    .count()
            })
            .unwrap_or(0)
    }
}

/// Count free disk and build folders in `admission` for the project whose
/// state folder is `state` (its worktree base is `<state>/worktrees`), and
/// start measuring the newest pool entry. Returns the sizes the host's runs
/// note released folders in.
pub(crate) fn count_disk_in_admission(
    admission: &kgraf_orchestrator::Admission,
    state: &Path,
) -> Arc<BuildSizes> {
    let base = state.join("worktrees");
    let sizes = Arc::new(BuildSizes::default());
    sizes.measure_pool_in_background(&base);
    let probe = Arc::new(HostDiskProbe::new(base, sizes.clone()));
    admission
        .gate()
        .set_disk_rule(kgraf_orchestrator::disk_admission::DiskRule::new(probe));
    sizes
}
