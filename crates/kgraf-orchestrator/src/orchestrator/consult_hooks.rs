//! The triage consult, seen from the run loop (decision 0102). The consult
//! itself and its comparison are in `consult.rs`; this file starts it beside
//! the triage call and records what it returned: one `consult` trace step,
//! the route's tally on the graph, a notice when it failed, and its ledger row
//! charged to the run's spend. Nothing here changes what the triage answer
//! leads to.

use super::*;
use crate::consult::{self, ConsultOutcome, ConsultPoint, ConsultTally};
use crate::triage::{AnswerSize, Size};

/// A consult ready to run beside the triage call: the run's model routes
/// and the route named for triage.
pub(super) struct PendingConsult {
    kinds: Arc<crate::model_kinds::ModelKindCalls>,
    route: String,
    deadline: std::time::Duration,
}

impl PendingConsult {
    /// The route it asks.
    pub(super) fn route(&self) -> &str {
        &self.route
    }

    /// Run it on the triage request's text and named files.
    pub(super) async fn run(self, request: String, named: Vec<String>) -> ConsultOutcome {
        consult::consult_triage(&self.kinds, &self.route, &request, &named, self.deadline).await
    }
}

impl RunLoop {
    /// The consult to start beside a triage call with `triage_ms` of deadline,
    /// when the run names a decider for triage. `None` otherwise, and then
    /// nothing about the triage call changes.
    pub(super) fn triage_consult(&self, triage_ms: u64) -> Option<PendingConsult> {
        let kinds = self.model_kinds.clone()?;
        let route = kinds.consult_route(ConsultPoint::Triage)?.to_owned();
        Some(PendingConsult {
            kinds,
            route,
            deadline: consult::consult_deadline(triage_ms),
        })
    }

    /// Record one consult beside the triage call's answer (`None`: the call
    /// failed): its tally, its trace step, a notice when it gave no answer,
    /// and its row in the run's spend.
    pub(super) async fn record_consult(
        &mut self,
        outcome: ConsultOutcome,
        triage: Option<AnswerSize>,
    ) -> Result<(), OrchestratorError> {
        let agreement = consult::compare(&outcome, triage);
        let key = consult::tally_key(outcome.route());
        let mut tally: ConsultTally = self.meta_json(&key)?;
        tally.count(agreement, &outcome);
        self.set_meta_json(&key, &tally)?;
        if let Some(notice) = outcome.failure() {
            self.notices
                .insert(kgraf_secrets::scrub_persist_owned(notice));
        }
        let detail = consult::detail(&outcome, triage, agreement, &tally);
        self.trace_triage("consult", Size::Ask, detail).await?;
        self.settle_model_tool_calls()
    }
}
