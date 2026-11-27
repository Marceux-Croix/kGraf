//! What a click on a count pill asks the shell to open (STG-DRAW-8).

use crate::fold::{Badge, Carrier};
use crate::project::ProjectModel;

/// What a click on a count pill asks the shell to open: the work items the pill stands
/// for (STG-DRAW-8), as plan keys, sorted. The shell knows their cards (asks and
/// failures pinned below the graph) and opens them (CMP-CARD-5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardRequest {
    /// The node that carried the pill.
    pub carrier: u32,
    pub keys: Vec<String>,
}

/// The request for the pill on `carrier`: the plan keys of the notices that need the
/// user and stack there. `None` when the pill holds none that a plan node names.
pub fn card_request(model: &ProjectModel, badges: &[Badge], carrier: u32) -> Option<CardRequest> {
    let badge = badges.iter().find(|b| b.at == Carrier::Node(carrier))?;
    let mut keys: Vec<String> = badge
        .sources
        .iter()
        .filter(|n| n.kind.needs_attention())
        .filter_map(|n| model.plan_at(n.slot).map(|p| p.key.clone()))
        .collect();
    keys.sort();
    keys.dedup();
    (!keys.is_empty()).then_some(CardRequest { carrier, keys })
}
