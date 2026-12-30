//! Free disk and live build folders in admission.
//!
//! Each attempt of a work item builds in a folder of its own, often many
//! gigabytes. Admission that counts only work items and agents can fill the
//! volume the build folders live on. [`DiskRule`] lowers the number of work
//! items admitted at once as free disk falls, and holds new admissions under
//! a hard floor. It is a pre-flight rule like the other limits: running work
//! is never stopped, and nothing here limits spend.
//!
//! The rule does no file-system I/O. The host supplies a [`DiskProbe`]: free
//! bytes on the volume of the project's worktree base, the size of one build
//! folder as last measured, and the count of live build folders.
//!
//! **The rule.** With `free` bytes, `floor` ([`DISK_FOLDER_FLOOR_BYTES`]) and
//! an estimate of one folder, the new folders allowed are
//! `(free - floor) / estimate`. Each admitted work item takes at least one,
//! so that is the number of work items allowed, but never fewer than one
//! while `free` is at or above [`DISK_HARD_FLOOR_BYTES`]. Under the hard floor
//! no new work item starts. With no estimate, only the hard floor applies.
//!
//! **Said once per crossing.** A change between plenty, reduced, held and
//! unreadable queues one notice ([`DiskRule::take_notices`]); a reading that
//! stays in the same state says nothing.
//!
//! **Cost.** One probe read per admission decision at most: a reading is kept
//! for [`DISK_READ_TTL`] and used for every decision in that time.

use kgraf_sandbox::warm_pool::POOL_MIN_FREE_BYTES;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Free bytes the volume keeps before admission counts folders: the warm
/// pool's own floor, so the two agree on when space is short (the pool stops
/// taking folders at the same line).
pub const DISK_FOLDER_FLOOR_BYTES: u64 = POOL_MIN_FREE_BYTES;

/// Under this many free bytes no new work item starts: 8 GiB is room for the
/// build in flight and the operating system, not for another build folder.
pub const DISK_HARD_FLOOR_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// How long one disk reading serves admission decisions. A statvfs and a
/// folder count are cheap, but a dispatch round asks once per contract.
pub const DISK_READ_TTL: Duration = Duration::from_secs(1);

/// What the host knows about the disk, read at admission.
pub trait DiskProbe: Send + Sync {
    /// Free bytes on the volume of the project's worktree base.
    fn free_bytes(&self) -> Result<u64, String>;
    /// The size of one build folder, as the host last measured it for this
    /// project. `None` when none was measured yet.
    fn build_estimate(&self) -> Option<u64>;
    /// Build folders that exist now (live and kept for reuse).
    fn live_build_folders(&self) -> usize;
}

/// The disk state admission is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskState {
    /// The disk does not lower admission.
    Plenty,
    /// Fewer work items are admitted at once than the cap.
    Reduced,
    /// No new work item starts.
    Held,
    /// Free space could not be read; admission is not limited by disk.
    Unreadable,
}

/// What admission may do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskLimit {
    pub state: DiskState,
    /// Work items allowed at once (0 when held).
    pub allowed: usize,
    pub free: u64,
    pub live_folders: usize,
}

/// The pure rule: the state and the work items allowed at once, under `cap`.
pub fn allowed_items(free: u64, estimate: Option<u64>, cap: usize) -> (DiskState, usize) {
    if free < DISK_HARD_FLOOR_BYTES {
        return (DiskState::Held, 0);
    }
    let Some(estimate) = estimate.filter(|e| *e > 0) else {
        return (DiskState::Plenty, cap);
    };
    let spare = free.saturating_sub(DISK_FOLDER_FLOOR_BYTES) / estimate;
    let allowed = usize::try_from(spare).unwrap_or(usize::MAX).max(1);
    if allowed >= cap {
        (DiskState::Plenty, cap)
    } else {
        (DiskState::Reduced, allowed)
    }
}

struct Reading {
    at: Instant,
    free: Result<u64, String>,
    estimate: Option<u64>,
    live: usize,
}

/// The disk rule of one [`crate::AdmissionGate`].
pub struct DiskRule {
    probe: Arc<dyn DiskProbe>,
    ttl: Duration,
    reading: Option<Reading>,
    state: DiskState,
    notices: Vec<String>,
}

impl std::fmt::Debug for DiskRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiskRule")
            .field("state", &self.state)
            .finish()
    }
}

fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

impl DiskRule {
    pub fn new(probe: Arc<dyn DiskProbe>) -> Self {
        Self::with_ttl(probe, DISK_READ_TTL)
    }

    /// A rule that keeps a reading for `ttl` (zero reads at every decision).
    pub fn with_ttl(probe: Arc<dyn DiskProbe>, ttl: Duration) -> Self {
        Self {
            probe,
            ttl,
            reading: None,
            state: DiskState::Plenty,
            notices: Vec::new(),
        }
    }

    /// The limit now, for a gate whose work-item cap is `cap`. Reads the
    /// probe when the last reading is older than the ttl, and queues a notice
    /// when the state changed.
    pub fn limit(&mut self, cap: usize) -> DiskLimit {
        let stale = self
            .reading
            .as_ref()
            .is_none_or(|r| r.at.elapsed() >= self.ttl);
        if stale {
            self.reading = Some(Reading {
                at: Instant::now(),
                free: self.probe.free_bytes(),
                estimate: self.probe.build_estimate(),
                live: self.probe.live_build_folders(),
            });
        }
        let Some(reading) = &self.reading else {
            // Unreachable: a reading was just made. Not limited, never a panic.
            return DiskLimit {
                state: DiskState::Unreadable,
                allowed: cap,
                free: 0,
                live_folders: 0,
            };
        };
        let live = reading.live;
        let (state, allowed, free) = match &reading.free {
            Ok(free) => {
                let (state, allowed) = allowed_items(*free, reading.estimate, cap);
                (state, allowed, *free)
            }
            Err(_) => (DiskState::Unreadable, cap, 0),
        };
        if state != self.state {
            let note = Self::notice(
                state,
                free,
                reading.estimate,
                live,
                allowed,
                reading.free.as_ref().err(),
            );
            self.state = state;
            self.notices.push(note);
        }
        DiskLimit {
            state,
            allowed,
            free,
            live_folders: live,
        }
    }

    fn notice(
        state: DiskState,
        free: u64,
        estimate: Option<u64>,
        live: usize,
        allowed: usize,
        why: Option<&String>,
    ) -> String {
        match state {
            DiskState::Plenty => format!(
                "disk: {} free; work item limits are back to the cap ({live} build folders live)",
                gib(free)
            ),
            DiskState::Reduced => format!(
                "disk: {} free with {live} build folders live (about {} each); no more than \
                 {allowed} work items run at once until space is freed; running work continues",
                gib(free),
                gib(estimate.unwrap_or(0)),
            ),
            DiskState::Held => format!(
                "disk: only {} free, under {}; no new work item starts until space is freed \
                 ({live} build folders live); running work continues",
                gib(free),
                gib(DISK_HARD_FLOOR_BYTES),
            ),
            DiskState::Unreadable => format!(
                "disk: free space could not be read ({}); admission is not limited by disk",
                why.map(String::as_str).unwrap_or_default()
            ),
        }
    }

    /// The notices queued since the last call.
    pub fn take_notices(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notices)
    }
}
