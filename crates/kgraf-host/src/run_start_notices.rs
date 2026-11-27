//! The run-start notices that come from the run's configuration alone: a
//! verify command that cannot fail, and spend caps an old run file still sets.

use crate::config::RunConfig;
use crate::host::Notice;

/// The sentence for caps the run file sets, or `None` when it sets none.
pub(crate) fn caps_sentence(config: &RunConfig) -> Option<String> {
    let set: Vec<&str> = [
        ("cap_run", config.cap_run.is_some()),
        ("cap_task", config.cap_task.is_some()),
        ("cap_hour", config.cap_hour.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, is_set)| is_set.then_some(name))
    .collect();
    (!set.is_empty()).then(|| {
        format!(
            "The run file sets {} ({}), but kGraf does not limit spend (decision 0080); \
             {} ignored, not applied.",
            if set.len() == 1 { "a cap" } else { "caps" },
            set.join(", "),
            if set.len() == 1 { "it is" } else { "they are" },
        )
    })
}

/// Say each configuration notice that applies, through `notices`, and return
/// the sentences for the run's trace.
pub(crate) fn announce(
    config: &RunConfig,
    notices: &mut (dyn FnMut(Notice) + Send),
) -> Vec<String> {
    let mut sentences = Vec::new();
    if let Some(sentence) = crate::vacuous_verify::notice_sentence(&config.verify) {
        notices(Notice::VerifyVacuous(sentence.clone()));
        sentences.push(sentence);
    }
    if let Some(sentence) = caps_sentence(config) {
        notices(Notice::CapsIgnored(sentence.clone()));
        sentences.push(sentence);
    }
    if let Some(sentence) = crate::local_priority_notice::start_sentence(config) {
        notices(Notice::LocalPriorityOff(sentence.clone()));
        sentences.push(sentence);
    }
    sentences
}

impl Notice {
    /// The plain sentence the desktop shows for a notice made here, or `None`
    /// for any other notice.
    pub fn plain_text(&self) -> Option<&str> {
        match self {
            Notice::VerifyVacuous(s) | Notice::CapsIgnored(s) | Notice::LocalPriorityOff(s) => {
                Some(s)
            }
            _ => None,
        }
    }
}
