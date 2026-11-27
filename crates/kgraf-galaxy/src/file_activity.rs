//! What this run did to one file, as its node says it: reads, edits, the
//! tokens of the requests that touched only it, and the agents that did so.
//!
//! The shell counts these from tool calls in the worker transcripts and the
//! ledger rows of the requests that made them (`kgraf-shell/src/file_activity.rs`).
//!
//! **Tokens.** One request carries a whole context and may name several
//! files, and the provider reports no split inside it. So the tokens shown
//! are those of the requests whose tool calls named this file and no other
//! (`solo`), summed as the ledger stores them. A request that named more than
//! one file counts under `shared_rounds` and is not divided: a division would
//! be an estimate.

use std::collections::BTreeSet;

use crate::call_trace::grouped;

/// This run's activity on one path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileActivity {
    pub reads: u32,
    pub edits: u32,
    /// Input plus output tokens of the requests that touched only this file.
    pub solo_tokens: u64,
    /// Requests that touched only this file.
    pub solo_rounds: u32,
    /// Requests that touched this file and others; their tokens are not divided.
    pub shared_rounds: u32,
    /// Agent ids that read or edited it, sorted.
    pub agents: BTreeSet<String>,
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl FileActivity {
    pub fn is_empty(&self) -> bool {
        self.reads == 0 && self.edits == 0
    }

    /// One line for the node's label.
    pub fn summary(&self) -> String {
        format!(
            "{}, {}, {}",
            plural(self.reads as usize, "read"),
            plural(self.edits as usize, "edit"),
            plural(self.agents.len(), "agent"),
        )
    }

    /// The card text: the counts, the tokens with what they cover, the agents.
    pub fn card_text(&self) -> String {
        let agents = self.agents.iter().cloned().collect::<Vec<_>>().join(", ");
        format!(
            "file activity this run: {}\n  tokens in the {} that touched only this file: {}\n  \
             {} touched it with other files (tokens not divided)\n  agents: {agents}",
            self.summary(),
            plural(self.solo_rounds as usize, "request"),
            grouped(self.solo_tokens),
            plural(self.shared_rounds as usize, "more request"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_names_counts_tokens_and_agents() {
        let a = FileActivity {
            reads: 3,
            edits: 1,
            solo_tokens: 12_000,
            solo_rounds: 2,
            shared_rounds: 1,
            agents: ["w1".to_owned(), "w2".to_owned()].into(),
        };
        let t = a.card_text();
        assert!(t.contains("3 reads, 1 edit, 2 agents"));
        assert!(t.contains("2 requests that touched only this file: 12,000"));
        assert!(t.contains("1 more request touched it with other files"));
        assert!(t.contains("agents: w1, w2"));
    }

    #[test]
    fn an_untouched_file_is_empty() {
        assert!(FileActivity::default().is_empty());
    }
}
