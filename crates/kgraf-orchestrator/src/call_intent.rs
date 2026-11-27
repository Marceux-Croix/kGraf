//! The ledger intent label of an orchestrator-side model call.
//!
//! A worker round states its own intent. The planner, review, re-plan,
//! delta, check and answer calls go through one path
//! ([`crate::ModelCaller`]) and are labelled here by their call kind, so a
//! node's call trace reads "why" for them as it does for a worker round.

use kgraf_provider::ReasoningProcess;

/// Why a call of `kind` is made, in a few words, or `None` for a kind that
/// is not an orchestrator-side call (a worker's kinds state their own).
pub(crate) fn intent_for_call_kind(kind: &str) -> Option<&'static str> {
    Some(match ReasoningProcess::from_call_kind(kind)? {
        ReasoningProcess::Decompose => "plan the instruction",
        ReasoningProcess::Interfaces => "write the interface contracts",
        ReasoningProcess::Reground => "check the next contract against the instruction",
        ReasoningProcess::AnswerQuestion => "answer a worker's question",
        ReasoningProcess::JudgeConnections => "judge a proposed connection",
        ReasoningProcess::Interpret => "read the corpus into a plan",
        ReasoningProcess::QuestionRoute => "route the user's question",
        ReasoningProcess::QuestionAnswer => "answer the user's question",
        ReasoningProcess::ChallengeReview => "review a challenge to an interface",
        ReasoningProcess::Triage => "decide between one contract and a plan",
        ReasoningProcess::ReplanDelta => "re-plan a change against the plan",
        ReasoningProcess::Handshake => "state an interface",
        ReasoningProcess::ConsumerTest => "test a producer's interface",
        ReasoningProcess::InterfaceReview => "review a delivery against its interface",
        // Worker calls set their own intent where they are made.
        ReasoningProcess::WorkerRound | ReasoningProcess::WorkerCompaction => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kgraf_provider::ReasoningGroup;

    /// Every call kind the orchestrator makes has a label, so a new kind
    /// cannot ship without one.
    #[test]
    fn every_orchestrator_call_kind_has_an_intent() {
        for p in ReasoningProcess::ALL {
            let got = intent_for_call_kind(p.call_kind());
            if p.group() == ReasoningGroup::Worker {
                assert_eq!(got, None, "{p:?}");
            } else {
                assert!(got.is_some_and(|s| !s.is_empty()), "{p:?}");
            }
        }
        assert_eq!(intent_for_call_kind("not-a-kind"), None);
    }
}
