//! Recording the slice names that matched several nodes at dispatch: traced
//! once per change, and kept on the contract so the worker's brief says that
//! some of its slices were not given.

use super::*;

impl RunLoop {
    /// Set the contract's recorded slice ambiguities to `ambiguous`. When they
    /// changed, each is traced as a notice (a dispatch round that finds the
    /// same ones traces nothing) and the record is saved.
    pub(super) async fn note_slice_ambiguities(
        &mut self,
        contract: OpenContract,
        ambiguous: Vec<String>,
    ) -> Result<OpenContract, OrchestratorError> {
        if ambiguous == contract.slice_ambiguities {
            return Ok(contract);
        }
        for detail in &ambiguous {
            let at = self.now();
            self.trace(TraceEvent::Notice {
                at_ms: at,
                contract: contract.contract.clone(),
                worker: String::new(),
                detail: detail.clone(),
            })
            .await?;
        }
        if let Some(c) = self.record.contract_mut(&contract.contract) {
            c.slice_ambiguities.clone_from(&ambiguous);
        }
        self.save()?;
        Ok(OpenContract {
            slice_ambiguities: ambiguous,
            ..contract
        })
    }
}
