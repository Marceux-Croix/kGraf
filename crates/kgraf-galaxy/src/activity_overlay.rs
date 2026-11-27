//! The two read-only overlays on the graph: what an agent's context holds
//! and what this run did to each file. Both draw on nodes (the card text of a
//! selected node, a file node's label), never on a surface of their own: the
//! graph is the one place to look.

use std::collections::HashMap;

use kgraf_graph::NodeKind;

use crate::context_breakdown::ContextBreakdown;
use crate::file_activity::FileActivity;
use crate::project::ProjectModel;

/// The figures the shell reads from the ledger and the transcripts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivityOverlay {
    /// By agent id (the worker id the ledger rows carry).
    pub by_agent: HashMap<String, ContextBreakdown>,
    /// By work-node key, `<run>/<contract>`: the contract's newest agent.
    pub by_task: HashMap<String, ContextBreakdown>,
    /// By file path as the tools name it (relative, `/` separators).
    pub files: HashMap<String, FileActivity>,
}

impl ActivityOverlay {
    /// The breakdown for the agent or work node drawn at `slot`.
    pub fn context_at(&self, model: &ProjectModel, slot: u32) -> Option<&ContextBreakdown> {
        if let Some(holder) = model.agent_at(slot) {
            // The holder carries a process nonce after `@`; the ledger's agent id does not.
            let id = holder.rsplit_once('@').map_or(holder, |(h, _)| h);
            if let Some(b) = self.by_agent.get(id) {
                return Some(b);
            }
        }
        model.plan_at(slot).and_then(|n| self.by_task.get(&n.key))
    }

    /// The activity of the file node drawn at `slot`, when it has any.
    pub fn file_at(&self, model: &ProjectModel, slot: u32) -> Option<&FileActivity> {
        let (path, kind) = model.code_path_at(slot)?;
        if kind != NodeKind::File {
            return None;
        }
        self.files
            .get(path.strip_prefix("./").unwrap_or(path))
            .filter(|a| !a.is_empty())
    }

    /// The card text for the selected node, if it has either overlay.
    pub fn card_for(&self, model: &ProjectModel, slot: u32) -> Option<String> {
        if let Some(b) = self.context_at(model, slot) {
            return Some(b.card_text());
        }
        self.file_at(model, slot).map(FileActivity::card_text)
    }

    /// The one-line summary on a file node's label.
    pub fn file_summary(&self, model: &ProjectModel, slot: u32) -> Option<String> {
        self.file_at(model, slot).map(FileActivity::summary)
    }
}
