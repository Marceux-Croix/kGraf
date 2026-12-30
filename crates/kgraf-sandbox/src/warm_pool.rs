//! A bounded pool of warm build folders per project, kept across runs.
//!
//! Why: a run's first attempts would otherwise build cold, and every
//! released worktree beyond the one a run reuses would delete its build
//! folder. The pool keeps a few of those folders and seeds a new worktree's
//! build folder from one by copy-on-write clone (decision 0060: one folder
//! per worktree, never shared; a clone is a copy, not a share).
//!
//! Layout, under the workspace base (`<base>/.warm`, which startup cleanup
//! treats as kGraf's own):
//!
//! ```text
//! .warm/.lock                       every pool step holds it exclusively
//! .warm/entry-<nanos>-<pid>-<n>/    one complete entry
//!     target/                       the build folder
//!     toolchain-stamp               the toolchain that made it
//!     last-used                     when it last seeded or joined, in ns
//! .warm/.incoming-<pid>-<n>/        an entry being made
//! .warm/.evicting-<name>/           an entry being deleted
//! .warm/.probe-<pid>-<n>/           the clone probe's scratch
//! ```
//!
//! An entry joins only by one rename of a complete `.incoming-` folder, so a
//! process stopped halfway leaves a hidden folder, never a half entry. Every
//! step holds the lock, so when [`WarmPool::open`] holds it no other step is
//! halfway: every hidden folder then is a leftover, and it is removed.
//!
//! Every build folder is untrusted (a worker wrote it): only a real folder
//! joins, only cargo's cache folders in it are kept, and an entry whose
//! build folder is not a real folder is never cloned. A pool on a file
//! system with no copy-on-write clone takes nothing ([`clone_works`]).
//!
//! Limits ([`PoolLimits`]): at most `max_entries`, least recently used
//! evicted first; and a free-disk floor. With free space under the floor the
//! pool evicts until it is above or empty, and takes nothing new: build
//! folders are large, and a full disk fails every build.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use kgraf_core::flock::HeldLock;

use crate::build_dir::{SeedReport, clone_target_dir};
use crate::build_folder::{is_real_dir, keep_cache_only, remove_tree};
use crate::error::WorkspaceError;
use crate::toolchain_stamp::{STAMP_FILE, read_stamp, write_stamp};

/// The pool's folder in the workspace base.
pub const WARM_DIR: &str = ".warm";

/// Default entry count. Each entry is a full build folder (often gigabytes);
/// two cover the common case of a run seeding parallel workers from the
/// newest folder while one older folder stays for a toolchain or base that
/// differs.
pub const POOL_MAX_ENTRIES: usize = 2;

/// Default free-disk floor, 32 GiB: room for at least one more full build of
/// a large workspace beside the pool, so the pool never takes the space a
/// build needs.
pub const POOL_MIN_FREE_BYTES: u64 = 32 * 1024 * 1024 * 1024;

/// The longest a pool step waits for the lock. Its longest holder is a seed
/// that clones a large folder, or an eviction that deletes one: minutes on a
/// slow disk.
const LOCK_WAIT: Duration = Duration::from_secs(30 * 60);

const LOCK_FILE: &str = ".lock";
const ENTRY_PREFIX: &str = "entry-";
const INCOMING_PREFIX: &str = ".incoming-";
const EVICTING_PREFIX: &str = ".evicting-";
const PROBE_PREFIX: &str = ".probe-";
const BUILD: &str = "target";
const USED_FILE: &str = "last-used";

/// The pool's bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolLimits {
    /// Most entries kept. Zero keeps none.
    pub max_entries: usize,
    /// Under this many free bytes the pool evicts and takes nothing new.
    pub min_free_bytes: u64,
}

impl Default for PoolLimits {
    fn default() -> Self {
        Self {
            max_entries: POOL_MAX_ENTRIES,
            min_free_bytes: POOL_MIN_FREE_BYTES,
        }
    }
}

/// Reads the free bytes on the file system holding a path.
pub type FreeSpace = Box<dyn Fn(&Path) -> std::io::Result<u64> + Send + Sync>;

/// What [`WarmPool::insert`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolInsert {
    /// The build folder is now this entry.
    Added { entry: PathBuf, evicted: usize },
    /// Not taken; the build folder is where it was, for the caller to
    /// delete.
    Refused { reason: String, evicted: usize },
}

/// What [`WarmPool::seed`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolSeed {
    /// The destination is a clone of this entry's build folder.
    Seeded { from: PathBuf, report: SeedReport },
    /// The pool has no entry.
    Empty,
    /// No entry was made with this toolchain.
    NoMatch { entries: usize },
    /// An entry matched but no clone could be made; the destination is
    /// absent and the build starts cold.
    Cold(String),
}

/// Says whether a copy-on-write clone of a folder works in a given folder.
pub type CloneProbe = Box<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

/// Deletes one pool folder (replaced in tests).
type Remover = fn(&Path) -> std::io::Result<()>;

/// What [`WarmPool::open`] found left over.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Leftovers {
    /// Half-made, half-deleted or damaged folders it removed.
    pub removed: Vec<PathBuf>,
    /// Those it could not remove, and why; skipped, never an entry.
    pub kept: Vec<(PathBuf, String)>,
}

/// One project's pool of warm build folders.
pub struct WarmPool {
    dir: PathBuf,
    limits: PoolLimits,
    free: FreeSpace,
    clone_probe: CloneProbe,
    /// The probe's answer, asked once per pool.
    clone_works: OnceLock<Result<(), String>>,
    remove: Remover,
}

impl std::fmt::Debug for WarmPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WarmPool")
            .field("dir", &self.dir)
            .field("limits", &self.limits)
            .finish()
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Whether a copy-on-write clone of a folder can be made in `dir`: a tiny
/// folder is cloned there and removed. A pool on a file system with no
/// clone could never seed, so it takes no folder.
pub fn clone_works(dir: &Path) -> Result<(), String> {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let probe = dir.join(format!("{PROBE_PREFIX}{}-{n}", std::process::id()));
    let from = probe.join("from");
    let made = std::fs::create_dir_all(from.join("d"))
        .and_then(|()| std::fs::write(from.join("d/f"), b"probe"))
        .map_err(|e| format!("cannot make a clone probe in {}: {e}", dir.display()));
    let result = made.and_then(|()| {
        clone_target_dir(&from, &probe.join("to"))
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    let _ = remove_tree(&probe);
    result
}

impl WarmPool {
    /// The pool of the workspace base `base`, with the default limits, the
    /// real free-space reading and the real clone probe. Also returns what it
    /// found left over (see the module doc).
    pub fn open(base: &Path) -> Result<(Self, Leftovers), WorkspaceError> {
        Self::open_with(
            base,
            PoolLimits::default(),
            Box::new(|p: &Path| crate::free_space::free_bytes(p)),
        )
    }

    /// [`Self::open`] with given limits and free-space reading.
    pub fn open_with(
        base: &Path,
        limits: PoolLimits,
        free: FreeSpace,
    ) -> Result<(Self, Leftovers), WorkspaceError> {
        Self::open_inner(base, limits, free, remove_tree)
    }

    fn open_inner(
        base: &Path,
        limits: PoolLimits,
        free: FreeSpace,
        remove: Remover,
    ) -> Result<(Self, Leftovers), WorkspaceError> {
        let dir = base.join(WARM_DIR);
        std::fs::create_dir_all(&dir).map_err(|e| WorkspaceError::io(&dir, e))?;
        let pool = Self {
            dir,
            limits,
            free,
            clone_probe: Box::new(clone_works),
            clone_works: OnceLock::new(),
            remove,
        };
        let _lock = pool.lock()?;
        let mut found = Leftovers::default();
        for path in pool.children()? {
            let name = file_name(&path);
            let leftover = name.starts_with(INCOMING_PREFIX)
                || name.starts_with(EVICTING_PREFIX)
                || name.starts_with(PROBE_PREFIX);
            // An entry is complete by construction; one damaged since (its
            // build folder gone or a link, its stamp gone) can never seed,
            // so it goes too. Removing it removes a link, never its target.
            let damaged = name.starts_with(ENTRY_PREFIX)
                && !(is_real_dir(&path.join(BUILD)) && path.join(STAMP_FILE).is_file());
            if leftover || damaged {
                match (pool.remove)(&path) {
                    Ok(()) => found.removed.push(path),
                    // One folder the host cannot delete must not turn the
                    // pool off: it is said and skipped.
                    Err(e) => found.kept.push((path, e.to_string())),
                }
            }
        }
        Ok((pool, found))
    }

    /// Replace the clone probe (tests: a file system with no clone).
    pub fn with_clone_probe(mut self, probe: CloneProbe) -> Self {
        self.clone_probe = probe;
        self.clone_works = OnceLock::new();
        self
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The complete entries, least recently used first.
    pub fn entries(&self) -> Result<Vec<PathBuf>, WorkspaceError> {
        let mut entries: Vec<(u128, PathBuf)> = self
            .children()?
            .into_iter()
            .filter(|p| file_name(p).starts_with(ENTRY_PREFIX))
            .map(|p| (last_used(&p), p))
            .collect();
        entries.sort();
        Ok(entries.into_iter().map(|(_, p)| p).collect())
    }

    /// Whether this pool's file system makes copy-on-write clones, asked
    /// once.
    pub fn clones(&self) -> Result<(), String> {
        self.clone_works
            .get_or_init(|| (self.clone_probe)(&self.dir))
            .clone()
    }

    /// Take the build folder `build`, made with toolchain `toolchain`, as a
    /// new entry, within the limits (see the module doc). Only cargo's cache
    /// folders join ([`keep_cache_only`]). On [`PoolInsert::Refused`] and on
    /// an error `build` is left where it was (or, once moved in, removed).
    pub fn insert(&self, build: &Path, toolchain: &str) -> Result<PoolInsert, WorkspaceError> {
        let _lock = self.lock()?;
        // Refusals that need no eviction come first: a refused folder never
        // costs a good entry.
        if !is_real_dir(build) {
            return Ok(PoolInsert::Refused {
                reason: format!("{} is not a real build folder", build.display()),
                evicted: 0,
            });
        }
        if let Err(why) = self.clones() {
            return Ok(PoolInsert::Refused {
                reason: format!("no copy-on-write clone can be made here, so no seed: {why}"),
                evicted: 0,
            });
        }
        if self.limits.max_entries == 0 {
            return Ok(PoolInsert::Refused {
                reason: "the pool keeps no entries".into(),
                evicted: 0,
            });
        }
        let mut entries = self.entries()?;
        let mut evicted = 0;
        let free = (self.free)(&self.dir).map_err(|e| WorkspaceError::io(&self.dir, e))?;
        if free < self.limits.min_free_bytes {
            let mut free = free;
            while free < self.limits.min_free_bytes && !entries.is_empty() {
                self.evict(&entries.remove(0))?;
                evicted += 1;
                free = (self.free)(&self.dir).map_err(|e| WorkspaceError::io(&self.dir, e))?;
            }
            return Ok(PoolInsert::Refused {
                reason: format!(
                    "{free} bytes free, under the pool's floor of {} bytes",
                    self.limits.min_free_bytes
                ),
                evicted,
            });
        }
        while entries.len() >= self.limits.max_entries {
            self.evict(&entries.remove(0))?;
            evicted += 1;
        }
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let incoming = self
            .dir
            .join(format!("{INCOMING_PREFIX}{}-{n}", std::process::id()));
        std::fs::create_dir(&incoming).map_err(|e| WorkspaceError::io(&incoming, e))?;
        let into = incoming.join(BUILD);
        if let Err(e) = std::fs::rename(build, &into) {
            let _ = std::fs::remove_dir(&incoming);
            return Err(WorkspaceError::io(build, e));
        }
        // From here the build folder is in the pool's hidden folder: a
        // failure removes it with that folder (or the next open does).
        let finished = (|| {
            // Checked again where no worker can reach it any more.
            if !is_real_dir(&into) {
                return Err(WorkspaceError::io(
                    &into,
                    std::io::Error::other("the build folder is not a real folder"),
                ));
            }
            keep_cache_only(&into).map_err(|e| WorkspaceError::io(&into, e))?;
            write_stamp(&into, toolchain).map_err(|e| WorkspaceError::io(&into, e))?;
            write_used(&incoming)?;
            let entry = self.dir.join(format!(
                "{ENTRY_PREFIX}{}-{}-{n}",
                now_nanos(),
                std::process::id()
            ));
            std::fs::rename(&incoming, &entry).map_err(|e| WorkspaceError::io(&entry, e))?;
            Ok(entry)
        })();
        match finished {
            Ok(entry) => Ok(PoolInsert::Added { entry, evicted }),
            Err(e) => {
                let _ = (self.remove)(&incoming);
                Err(e)
            }
        }
    }

    /// Make `dest` (absent) a copy-on-write clone of the most recently used
    /// entry made with `toolchain`. A clone that fails leaves `dest` absent
    /// and says why ([`PoolSeed::Cold`]); a byte copy is never made, since it
    /// would cost more than the build it saves. An entry whose build folder
    /// is not a real folder is never cloned: it is evicted.
    pub fn seed(&self, dest: &Path, toolchain: &str) -> Result<PoolSeed, WorkspaceError> {
        let _lock = self.lock()?;
        let entries = self.entries()?;
        if entries.is_empty() {
            return Ok(PoolSeed::Empty);
        }
        let mut chosen = None;
        for entry in entries.iter().rev() {
            if !is_real_dir(&entry.join(BUILD)) {
                self.evict(entry)?;
                continue;
            }
            let stamp = read_stamp(&entry.join(BUILD)).map_err(|e| WorkspaceError::io(entry, e))?;
            if stamp.as_deref() == Some(toolchain) {
                chosen = Some(entry.clone());
                break;
            }
        }
        let Some(from) = chosen else {
            return Ok(PoolSeed::NoMatch {
                entries: entries.len(),
            });
        };
        match clone_target_dir(&from.join(BUILD), dest) {
            Ok(report) => {
                write_used(&from)?;
                Ok(PoolSeed::Seeded { from, report })
            }
            Err(e) => Ok(PoolSeed::Cold(format!(
                "no clone of the warm build folder {}: {e}",
                from.display()
            ))),
        }
    }

    /// Hide an entry by rename, then delete it: a stop halfway leaves a
    /// hidden folder the next open removes, never a damaged entry.
    fn evict(&self, entry: &Path) -> Result<(), WorkspaceError> {
        let hidden = self
            .dir
            .join(format!("{EVICTING_PREFIX}{}", file_name(entry)));
        std::fs::rename(entry, &hidden).map_err(|e| WorkspaceError::io(entry, e))?;
        (self.remove)(&hidden).map_err(|e| WorkspaceError::io(&hidden, e))
    }

    fn lock(&self) -> Result<HeldLock, WorkspaceError> {
        let path = self.dir.join(LOCK_FILE);
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| WorkspaceError::io(&path, e))?;
        kgraf_core::waits::lock_file(
            &file,
            kgraf_core::waits::FileLockMode::Exclusive,
            &format!("the warm build pool lock {}", path.display()),
            LOCK_WAIT,
        )
        .map_err(|e| WorkspaceError::from_lock(&path, e))?;
        Ok(HeldLock::new(file))
    }

    fn children(&self) -> Result<Vec<PathBuf>, WorkspaceError> {
        let mut dirs = Vec::new();
        for entry in std::fs::read_dir(&self.dir).map_err(|e| WorkspaceError::io(&self.dir, e))? {
            let entry = entry.map_err(|e| WorkspaceError::io(&self.dir, e))?;
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push(entry.path());
            }
        }
        Ok(dirs)
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}

/// When `entry` last joined or seeded; 0 (evicted first) when unreadable.
fn last_used(entry: &Path) -> u128 {
    std::fs::read_to_string(entry.join(USED_FILE))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

fn write_used(entry: &Path) -> Result<(), WorkspaceError> {
    let path = entry.join(USED_FILE);
    std::fs::write(&path, now_nanos().to_string()).map_err(|e| WorkspaceError::io(&path, e))
}

#[cfg(test)]
#[path = "warm_pool_tests.rs"]
mod tests;
