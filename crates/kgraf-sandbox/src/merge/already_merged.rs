//! An attempt commit the integration branch already merged.
//!
//! A merge moves the branch (`update-ref`) before it marks the attempt
//! merged and removes its ref and worktree. A process stopped between the two
//! leaves an attempt that is still `Committed` while its merge commit is on
//! the branch. Merging it again must not add a second merge commit: the
//! existing one is found and the attempt is settled with it.

use super::safe_git::Target;
use super::{MergeBack, MergeError};

impl MergeBack {
    /// The merge commit on the first-parent line of `tip` whose second parent
    /// is `commit`, with its first parent (the tip it merged onto). `None`
    /// when `commit` is not on the branch, or reached it some other way.
    pub(super) fn merge_of(
        &self,
        tip: &str,
        commit: &str,
    ) -> Result<Option<(String, String)>, MergeError> {
        // One git process on every merge (measured about 15 ms on a large
        // repository with the machine busy, small beside a worker's run); the
        // history walk below runs only for a commit already on the branch.
        if !self.is_ancestor(commit, tip)? {
            return Ok(None);
        }
        let listed = self.git.ok(
            &Target::Repo,
            &[],
            ["rev-list", "--first-parent", "--merges", "--parents", tip],
            None,
        )?;
        Ok(find(&listed, commit))
    }
}

/// From `rev-list --parents` lines (`<merge> <first> <second> ...`), the
/// merge whose second parent is `commit`, and its first parent.
fn find(listed: &str, commit: &str) -> Option<(String, String)> {
    listed.lines().find_map(|line| {
        let mut ids = line.split(' ');
        let merge = ids.next()?;
        let first = ids.next()?;
        (ids.next()? == commit).then(|| (merge.to_owned(), first.to_owned()))
    })
}

#[cfg(test)]
#[path = "already_merged_tests.rs"]
mod tests;
