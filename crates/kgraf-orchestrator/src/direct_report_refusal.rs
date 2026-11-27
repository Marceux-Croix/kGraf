//! The reply to a worker's `direct_change` report when no direct message to
//! its contract is open: it says whether one was sent and how it ended, so a
//! worker told of a message that was then refused or left pending is not told
//! that none was sent.

use crate::delta::ChangeState;

/// The reply text. `ended` is the state of the newest direct message to the
/// contract when there is one and it is no longer open.
pub(crate) fn reply(ended: Option<&ChangeState>) -> String {
    let what = match ended {
        Some(ChangeState::Refused { .. }) => {
            "the user's direct message to your contract was refused, so it is no longer open"
        }
        Some(ChangeState::Pending { .. }) => {
            "the user's direct message to your contract is waiting for an answer from the \
             user and is not open to you"
        }
        _ => "no direct message from the user is open for your contract",
    };
    format!(
        "kind direct_change was refused: {what}. Use kind permission or instructions if your \
         brief cannot be done as given; otherwise continue your contract as it is"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_that_ended_says_how_it_ended() {
        let refused = reply(Some(&ChangeState::Refused { reason: "x".into() }));
        assert!(
            refused.contains("was refused, so it is no longer open"),
            "{refused}"
        );
        let pending = reply(Some(&ChangeState::Pending { reason: "x".into() }));
        assert!(pending.contains("waiting for an answer"), "{pending}");
        for text in [&refused, &pending] {
            assert!(!text.contains("no direct message"), "{text}");
            assert!(text.contains("permission") && text.contains("instructions"));
        }
    }

    #[test]
    fn no_message_says_none_is_open() {
        let none = reply(None);
        assert!(
            none.contains("no direct message from the user is open"),
            "{none}"
        );
    }
}
