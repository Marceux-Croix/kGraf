//! The start-of-run sentence for interactive priority that is turned on and
//! cannot act (decision 0100, section 3).
//!
//! The end-of-run report also says why the mechanism was off, but a user who
//! turned the setting on needs to hear at the start that it will do nothing
//! until a slot count is set. The measured-slowdown reason is not named here:
//! no call has been measured at the start, and the setting waits for it by
//! design.

use crate::config::RunConfig;
use kgraf_orchestrator::local_priority::{LocalPriority, OffReason};

/// The sentence for a run whose setting is on but cannot take effect, or
/// `None` when it is off, or can act once calls are measured.
pub(crate) fn start_sentence(config: &RunConfig) -> Option<String> {
    let cfg = config.local_priority_config();
    if !cfg.enabled {
        return None;
    }
    let why = LocalPriority::new(cfg, 0).off_reason()?;
    let fix = match why {
        OffReason::SlotsUnknown => {
            " Set the server's slot count (`--local-slots`, `local_slots` in the run file, \
             or Settings > General) to turn it on."
        }
        OffReason::SingleSlot(_) => " It needs a server with 2 or more slots.",
        OffReason::NoSharedLocalRoute => " The planner and a worker must use the same local route.",
        OffReason::NotEnabled | OffReason::NotSlowerWhenOverlapped(_) => return None,
    };
    Some(format!("{why}.{fix}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(priority: Option<bool>, slots: Option<u32>, routes: &[&str]) -> RunConfig {
        let mut c = RunConfig::new(
            "/p",
            routes.iter().map(|r| (*r).to_owned()).collect(),
            "p.json",
        );
        c.local_priority = priority;
        c.local_slots = slots;
        c
    }

    #[test]
    fn a_setting_that_cannot_act_says_what_to_set() {
        let said = start_sentence(&config(Some(true), None, &["ollama:m"])).expect("said");
        assert!(said.contains("slot count is not configured"), "{said}");
        assert!(said.contains("--local-slots"), "{said}");
        assert!(said.contains("Settings"), "{said}");

        let single = start_sentence(&config(Some(true), Some(1), &["ollama:m"])).expect("said");
        assert!(single.contains("1 slot"), "{single}");

        let hosted = start_sentence(&config(Some(true), Some(4), &["kimi:m"])).expect("said");
        assert!(hosted.contains("no local server shared"), "{hosted}");
    }

    #[test]
    fn a_setting_that_is_off_or_can_act_says_nothing() {
        assert_eq!(start_sentence(&config(None, None, &["ollama:m"])), None);
        assert_eq!(
            start_sentence(&config(Some(false), None, &["ollama:m"])),
            None
        );
        assert_eq!(
            start_sentence(&config(Some(true), Some(4), &["ollama:m"])),
            None,
            "waits for the measurement, which is no reason to say anything yet"
        );
    }
}
