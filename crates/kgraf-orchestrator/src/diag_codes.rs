//! The diagnostics code of each `OrchestratorError` variant (decision 0069).

use crate::orchestrator::OrchestratorError;

kgraf_diag::impl_diag_code!(OrchestratorError, "kgraf-orchestrator", {
    NoRoutes => "KG-0401",
    DuplicateRoute => "KG-0404",
    RunBusy => "KG-0405",
    RunExists => "KG-0402",
    Budget => "KG-0403",
    Store => "KG-0406",
    NoRecord => "KG-0407",
    AlreadyCompleted => "KG-0408",
    Plan => "KG-0409",
    Trace => "KG-0410",
    Graph => "KG-0411",
    Ledger => "KG-0412",
    Comms => "KG-0413",
    Contracts => "KG-0414",
    Interpret => "KG-0415",
    Frugality => "KG-0416",
    WithAnalyticsFailure => "KG-0417",
    Build => "KG-0418",
    MissingCredential => "KG-0419",
    Invariant => "KG-0420",
    PlanReviewUnattended => "KG-0421",
    ReopenRefused => "KG-0422",
    NothingChanged => "KG-0423",
});

#[cfg(test)]
mod diag_code_tests_orchestrator_error {
    use super::*;

    /// Every code the enum names is a glossary entry of this crate.
    #[test]
    fn every_orchestrator_error_code_is_a_glossary_entry_of_kgraf_orchestrator() {
        assert_eq!(
            kgraf_diag::unlisted_codes(OrchestratorError::DIAG_CODES, "kgraf-orchestrator"),
            Vec::<String>::new()
        );
    }
}
