//! A worker that cannot be started the same way twice on one brief.
//!
//! A spawn error (`spawn: ...`) names why a worker could not be built from its
//! brief and environment. When the next attempt at the same contract fails
//! with exactly the same text, another attempt fails the same way: the second
//! failure is tagged ([`REPEAT_PREFIX`]) so the round is not retried, and the
//! contract is held with what to do, as for a brief whose pinned context
//! cannot fit.

use std::collections::BTreeMap;

/// Starts the text of a spawn error the runner returned.
pub const SPAWN_PREFIX: &str = "spawn: ";

/// Starts the failure text of an attempt whose spawn error equals the previous
/// attempt's at the same contract.
pub const REPEAT_PREFIX: &str = "spawn failed the same way again: ";

/// The last spawn error of each contract, in this process. A resume starts
/// with none, so it may spend one more attempt before it holds.
#[derive(Debug, Default)]
pub struct SpawnMemory {
    last: BTreeMap<String, String>,
}

impl SpawnMemory {
    /// Note the failure `error` of an attempt at `contract`. When it is a spawn
    /// error equal to the previous attempt's, the tagged text to use instead;
    /// otherwise `None`. Any other failure clears what was remembered, so only
    /// back-to-back identical spawn errors count.
    pub fn observe(&mut self, contract: &str, error: &str) -> Option<String> {
        if !error.starts_with(SPAWN_PREFIX) {
            self.last.remove(contract);
            return None;
        }
        match self.last.insert(contract.to_owned(), error.to_owned()) {
            Some(previous) if previous == error => Some(format!("{REPEAT_PREFIX}{error}")),
            _ => None,
        }
    }

    /// The contract's attempts ended in a way that needs no memory of it.
    pub fn forget(&mut self, contract: &str) {
        self.last.remove(contract);
    }
}

/// The held reason for a tagged failure, or `None` when `error` is not one.
pub fn hold_reason(error: &str) -> Option<String> {
    let detail = error.strip_prefix(REPEAT_PREFIX)?;
    let detail = kgraf_secrets::scrub_persist(detail).into_owned();
    Some(format!(
        "{}. The worker could not be started, and the next attempt failed the same way, so it \
         was not retried. Fix the cause named above, then resume it",
        detail.trim_end_matches('.')
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_identical_spawn_error_is_tagged_and_held() {
        let mut m = SpawnMemory::default();
        assert_eq!(
            m.observe("a", "spawn: no skill `x`"),
            None,
            "the first is retried"
        );
        let tagged = m.observe("a", "spawn: no skill `x`").expect("tagged");
        assert!(tagged.starts_with(REPEAT_PREFIX));
        let reason = hold_reason(&tagged).expect("held");
        assert!(
            reason.contains("not retried") && reason.contains("no skill `x`"),
            "{reason}"
        );
    }

    #[test]
    fn a_different_error_or_another_contract_is_not_a_repeat() {
        let mut m = SpawnMemory::default();
        assert_eq!(m.observe("a", "spawn: one"), None);
        assert_eq!(m.observe("a", "spawn: two"), None, "another text");
        assert_eq!(m.observe("b", "spawn: two"), None, "another contract");
        // Something else in between breaks the run of identical failures.
        assert_eq!(m.observe("a", "failed: model ended"), None);
        assert_eq!(m.observe("a", "spawn: two"), None);
        assert_eq!(hold_reason("spawn: two"), None);
    }
}
