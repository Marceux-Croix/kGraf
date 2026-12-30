//! Making a released tree's build folder fit to keep: checked, reduced to
//! cargo's cache, and stamped, out of every worker's reach.
//!
//! The tree's scratch folder is a worker's writable root, so the host acts
//! on its build folder only while no process started in the tree runs (the
//! tree's hold is taken exclusively, as a removal takes it), and only after
//! the folder is moved into a kGraf-only folder beside the scratch folders:
//! a link swapped in while kGraf works there is impossible, since nothing
//! but kGraf can reach that folder. The folder and its stamp are then moved
//! back, the stamp by a rename that replaces whatever the worker left there.
//! In the staging folder, variants past the variant cap, what was built
//! against them, and outputs no cargo record accounts for (what a build that
//! never finished left) are removed ([`crate::build_prune`]).

use std::sync::atomic::{AtomicU64, Ordering};

use super::recycle::{BUILD_DIR, workspace_build_dir};
use super::{SCRATCH, Workspace, WorkspaceManager};
use crate::build_folder::{is_real_dir, keep_cache_only, remove_tree};
use crate::build_prune::{Pruned, prune_old_outputs};
use crate::error::WorkspaceError;
use crate::toolchain_stamp::{STAMP_FILE, ToolchainProbe, built_by, write_stamp};

/// What [`WorkspaceManager::keep_build`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeepBuild {
    /// The build folder is fit to keep; `note` says what could not be
    /// compared (the builder check skipped), when anything; `pruned` says
    /// which unaccounted outputs were removed, or why none were.
    Kept {
        note: Option<String>,
        pruned: Pruned,
    },
    /// Not fit; the caller removes the tree as before.
    NotKept(String),
    /// A process started in the tree still runs: nothing was touched, and
    /// the tree is left for startup cleanup.
    Busy(String),
}

/// Prefix of the kGraf-only folder a build folder is prepared in. Not a
/// workspace name, so startup cleanup removes one a crash left.
const STAGING_PREFIX: &str = ".keep-";

static NEXT: AtomicU64 = AtomicU64::new(0);

impl WorkspaceManager {
    /// Check, reduce and stamp `ws`'s build folder for keeping (see the
    /// module doc). `toolchain` names the toolchain now; the stamp records it.
    pub fn keep_build(
        &self,
        ws: &Workspace,
        toolchain: &dyn ToolchainProbe,
    ) -> Result<KeepBuild, WorkspaceError> {
        let _lock = self.shared()?;
        let _guard = self.guard(&ws.root)?;
        let _held = match self.quiet(&ws.root, &ws.hold, true) {
            Ok(held) => held,
            Err(WorkspaceError::Busy { reason, .. }) => return Ok(KeepBuild::Busy(reason)),
            Err(e) => return Err(e),
        };
        let build = workspace_build_dir(ws);
        if !is_real_dir(&build) {
            return Ok(KeepBuild::NotKept("it is not a real folder".into()));
        }
        let staging = self.base.join(SCRATCH).join(format!(
            "{STAGING_PREFIX}{}-{}-{}",
            ws.name,
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&staging).map_err(|e| WorkspaceError::io(&staging, e))?;
        let staged = staging.join(BUILD_DIR);
        let outcome = (|| -> Result<KeepBuild, WorkspaceError> {
            std::fs::rename(&build, &staged).map_err(|e| WorkspaceError::io(&build, e))?;
            // Checked again where no worker can reach it.
            if !is_real_dir(&staged) {
                return Ok(KeepBuild::NotKept("it is not a real folder".into()));
            }
            let note = match built_by(&staged, &ws.root, toolchain) {
                Ok(note) => note,
                Err(why) => return Ok(KeepBuild::NotKept(why)),
            };
            let id = match toolchain.id(&ws.root) {
                Ok(id) => id,
                Err(e) => {
                    return Ok(KeepBuild::NotKept(format!(
                        "the toolchain cannot be named: {e}"
                    )));
                }
            };
            keep_cache_only(&staged).map_err(|e| WorkspaceError::io(&staged, e))?;
            let pruned = prune_old_outputs(&staged, &staging);
            write_stamp(&staged, &id).map_err(|e| WorkspaceError::io(&staged, e))?;
            // Back where the next attempt finds it; the stamp's rename
            // replaces anything the worker left at its name.
            std::fs::rename(&staged, &build).map_err(|e| WorkspaceError::io(&build, e))?;
            let stamp = ws.scratch.join(STAMP_FILE);
            std::fs::rename(staging.join(STAMP_FILE), &stamp)
                .map_err(|e| WorkspaceError::io(&stamp, e))?;
            Ok(KeepBuild::Kept { note, pruned })
        })();
        // Whatever is left in the staging folder (all of it, when the folder
        // was not kept) goes: the caller removes the tree in that case.
        let cleaned = remove_tree(&staging).map_err(|e| WorkspaceError::io(&staging, e));
        let outcome = outcome?;
        cleaned?;
        Ok(outcome)
    }
}
