//! Which intake row an inbound message becomes (decision 0100, section 4).
//!
//! With live changes off every line is a note, as it always was. With them on,
//! the channel's own kind decides first (the box routes with the line router
//! and sends `Change` or `Direct`), and a plain note is routed by the same
//! rules here, so a terminal or a pipe gets them too. A line nobody can
//! confirm takes its first reading, and the acknowledgment says so.

use crate::line_route::{self, Channel, LineContext, Routed};
use crate::port::{InboundKind, InboundMessage};
use crate::run_intake::{IntakeKind, NODE_NOW_SUFFIX, RUN_NOW_TARGET, RUN_TARGET};

/// The row an inbound message is appended as. `kind` is `None` for a status
/// question, which is answered from the snapshot and appends nothing.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Inbound {
    pub kind: Option<IntakeKind>,
    pub target: String,
    pub body: String,
    /// Said after the acknowledgment.
    pub notice: Option<String>,
}

impl Inbound {
    fn row(kind: IntakeKind, target: &str, body: String) -> Self {
        Self {
            kind: Some(kind),
            target: target.to_owned(),
            body,
            notice: None,
        }
    }
}

/// Strip a leading `/now`, saying whether there was one.
fn strip_now(text: &str) -> (String, bool) {
    let t = text.trim();
    match t.strip_prefix("/now") {
        Some(rest) if rest.is_empty() || rest.starts_with(char::is_whitespace) => {
            (rest.trim().to_owned(), true)
        }
        _ => (t.to_owned(), false),
    }
}

fn change(text: String, now: bool) -> Inbound {
    let target = if now { RUN_NOW_TARGET } else { RUN_TARGET };
    Inbound::row(IntakeKind::Change, target, text)
}

fn node(contract: &str, text: String, now: bool) -> Inbound {
    let target = if now {
        format!("{contract}{NODE_NOW_SUFFIX}")
    } else {
        contract.to_owned()
    };
    Inbound::row(IntakeKind::NodeMessage, &target, text)
}

/// Route `m`. `stored` is its text, scrubbed for storage.
pub(super) fn route_inbound(m: &InboundMessage, stored: String, live: bool) -> Inbound {
    match m.kind {
        InboundKind::StatusQuestion => Inbound {
            kind: None,
            target: RUN_TARGET.to_owned(),
            body: stored,
            notice: None,
        },
        InboundKind::Change if live => {
            let (text, now) = strip_now(&stored);
            change(text, now)
        }
        InboundKind::Direct if live => {
            // The channel names the node (`direct:<contract>`); a box that has
            // one channel puts the contract first in the text.
            let (contract, rest) = match m.channel.strip_prefix("direct:") {
                Some(c) => (c.to_owned(), stored.as_str()),
                None => {
                    let (c, rest) = stored
                        .split_once(char::is_whitespace)
                        .unwrap_or((&stored, ""));
                    (c.to_owned(), rest)
                }
            };
            let (text, now) = strip_now(rest);
            node(&contract, text, now)
        }
        InboundKind::Note if live => from_line(&stored),
        // Live changes off: every line is a note.
        _ => Inbound::row(IntakeKind::Note, RUN_TARGET, stored),
    }
}

fn from_line(stored: &str) -> Inbound {
    let ctx = LineContext::plain(Channel::Stdin);
    let (routed, mut notice) = line_route::take_first_reading(line_route::route(stored, &ctx));
    let mut inbound = match routed {
        Routed::Change { text, now } => change(text, now),
        Routed::Direct {
            contract,
            text,
            now,
        } => node(&contract, text, now),
        Routed::Note(text) => Inbound::row(IntakeKind::Note, RUN_TARGET, text),
        // The answer route is the box's; a line here is kept as information.
        Routed::Question(text) => {
            notice = Some(
                "taken as a question; kGraf answers questions in the orchestrator box, so it is \
                 kept as a note"
                    .to_owned(),
            );
            Inbound::row(IntakeKind::Note, RUN_TARGET, text)
        }
        // A line with no meaning to the router stays what it was: a note.
        Routed::Empty | Routed::Refused(_) | Routed::Uncertain { .. } => {
            Inbound::row(IntakeKind::Note, RUN_TARGET, stored.to_owned())
        }
    };
    inbound.notice = notice;
    inbound
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::UntrustedText;

    fn msg(kind: InboundKind, channel: &str, text: &str) -> InboundMessage {
        InboundMessage {
            id: "m1".into(),
            channel: channel.into(),
            received_ms: 0,
            kind,
            text: UntrustedText::new(text),
        }
    }

    fn route(kind: InboundKind, channel: &str, text: &str, live: bool) -> Inbound {
        route_inbound(&msg(kind, channel, text), text.to_owned(), live)
    }

    #[test]
    fn with_live_changes_off_every_line_is_a_note_whatever_its_kind() {
        for kind in [InboundKind::Note, InboundKind::Change, InboundKind::Direct] {
            let r = route(kind, "direct:c1", "use postgres", false);
            assert_eq!(r.kind, Some(IntakeKind::Note));
            assert_eq!(r.target, RUN_TARGET);
        }
    }

    #[test]
    fn a_status_question_appends_nothing() {
        let r = route(InboundKind::StatusQuestion, "box", "status", true);
        assert_eq!(r.kind, None);
    }

    #[test]
    fn a_box_change_and_a_node_message_keep_their_kind_and_read_now() {
        let r = route(InboundKind::Change, "box", "/now stop the migration", true);
        assert_eq!(r.kind, Some(IntakeKind::Change));
        assert_eq!(r.target, RUN_NOW_TARGET);
        assert_eq!(r.body, "stop the migration");
        let r = route(InboundKind::Direct, "direct:c3", "use tabs", true);
        assert_eq!(r.kind, Some(IntakeKind::NodeMessage));
        assert_eq!(r.target, "c3");
        let r = route(InboundKind::Direct, "direct:c3", "/now use tabs", true);
        assert_eq!(r.target, "c3!now");
        assert_eq!(r.body, "use tabs");
    }

    #[test]
    fn a_plain_line_from_a_terminal_is_routed_by_the_rules() {
        let r = route(
            InboundKind::Note,
            "stdin",
            "use postgres for the store",
            true,
        );
        assert_eq!(r.kind, Some(IntakeKind::Change));
        let r = route(InboundKind::Note, "stdin", "/note the db is slow", true);
        assert_eq!(r.kind, Some(IntakeKind::Note));
        assert_eq!(r.body, "the db is slow");
        let r = route(InboundKind::Note, "stdin", "/to c2 use tabs", true);
        assert_eq!(r.kind, Some(IntakeKind::NodeMessage));
        assert_eq!(r.target, "c2");
    }

    #[test]
    fn a_question_from_a_terminal_is_kept_as_a_note_and_says_so() {
        let r = route(InboundKind::Note, "stdin", "how far along is it?", true);
        assert_eq!(r.kind, Some(IntakeKind::Note));
        assert!(r.notice.expect("a notice").contains("question"));
    }

    #[test]
    fn an_uncertain_line_nobody_can_confirm_takes_its_first_reading_and_says_so() {
        let r = route(
            InboundKind::Note,
            "stdin",
            "why not rename the store to db?",
            true,
        );
        assert_eq!(r.kind, Some(IntakeKind::Change));
        assert!(
            r.notice
                .expect("a notice")
                .contains("nobody was there to confirm")
        );
    }
}
