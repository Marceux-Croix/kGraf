//! The state of a worktree as one `git status` reads it: the head commit,
//! whether it is detached, and every changed, untracked or ignored path.
//!
//! One git process answers all three, so a spare claim and a reuse check it
//! the same way and at the same cost.

/// The arguments of the one `git status` call [`TreeState::parse`] reads.
pub(super) const STATUS_ARGS: [&str; 5] = [
    "status",
    "--porcelain=v2",
    "--branch",
    "--ignored",
    "--untracked-files=all",
];

/// What [`STATUS_ARGS`] reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TreeState {
    /// The head commit; empty when git reported none.
    pub head: String,
    pub detached: bool,
    /// One line per changed, untracked or ignored path.
    pub changes: Vec<String>,
}

impl TreeState {
    pub(super) fn parse(report: &str) -> Self {
        let mut head = String::new();
        let mut detached = false;
        let mut changes = Vec::new();
        for line in report.lines() {
            if let Some(oid) = line.strip_prefix("# branch.oid ") {
                head = oid.to_string();
            } else if line == "# branch.head (detached)" {
                detached = true;
            } else if !line.starts_with('#') && !line.is_empty() {
                changes.push(line.to_string());
            }
        }
        Self {
            head,
            detached,
            changes,
        }
    }

    /// The first three changes, for a reason line.
    pub(super) fn first_changes(&self) -> String {
        self.changes
            .iter()
            .take(3)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("; ")
    }
}

#[cfg(test)]
#[path = "tree_state_tests.rs"]
mod tests;
