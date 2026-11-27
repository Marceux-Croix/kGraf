//! The orchestrator box while a run is open and live changes are on
//! (decision 0100, section 4): every line is routed by rule, a line the rules
//! read two ways is held for one confirm card, and the confirm rate is kept
//! per case so a case that nags is visible.
//!
//! The rules are `kgraf_orchestrator::line_route`'s. This file sends what they
//! decide and draws the one card. A line is acknowledged at once by the port
//! as any line is; a held line is not sent until the card is answered.

use crate::orchestrator_box::{BackendState, BoxBackend, BoxModel, Line};
use kgraf_orchestrator::InboundKind;
use kgraf_orchestrator::line_route::{
    Channel, LineContext, Reading, Routed, SelectedNode, UncertainCase, route,
};
use std::collections::BTreeMap;
use std::time::Instant;

/// The node the user last selected on the graph.
#[derive(Clone, Debug)]
struct Selection {
    contract: String,
    files: Vec<String>,
    at: Instant,
}

/// An uncertain line held for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirm {
    pub text: String,
    pub case: UncertainCase,
    pub first: Reading,
    pub second: Reading,
}

/// Lines routed, and how many of each uncertain case were put to the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rate {
    pub lines: u64,
    pub confirms: u64,
}

/// The box's state for live routing.
#[derive(Debug, Default)]
pub struct LiveLines {
    selection: Option<Selection>,
    pending: Option<Confirm>,
    lines: u64,
    confirms: BTreeMap<UncertainCase, u64>,
}

impl LiveLines {
    /// The user selected `contract` on the graph.
    pub fn select(&mut self, contract: &str, files: Vec<String>) {
        self.selection = Some(Selection {
            contract: contract.to_owned(),
            files,
            at: Instant::now(),
        });
    }

    /// The selection was cleared.
    pub fn deselect(&mut self) {
        self.selection = None;
    }

    pub fn pending(&self) -> Option<&Confirm> {
        self.pending.as_ref()
    }

    /// Confirm rate per case: confirms per box line.
    pub fn rates(&self) -> BTreeMap<UncertainCase, Rate> {
        UncertainCase::ALL
            .iter()
            .map(|c| {
                (
                    *c,
                    Rate {
                        lines: self.lines,
                        confirms: self.confirms.get(c).copied().unwrap_or(0),
                    },
                )
            })
            .collect()
    }

    fn context(&self, backend: &dyn BoxBackend, channel: Channel) -> LineContext {
        let (contracts, files) = backend.routing_facts();
        LineContext {
            channel,
            selected: self.selection.as_ref().map(|s| SelectedNode {
                contract: s.contract.clone(),
                files: s.files.clone(),
                selected_ago_ms: u64::try_from(s.at.elapsed().as_millis()).unwrap_or(u64::MAX),
            }),
            card_open: !backend.pending_asks().is_empty()
                || !backend.pending_questions().is_empty(),
            contracts,
            files,
        }
    }
}

/// Route `line` typed in the box while a run is open, and send it (or hold it
/// for the confirm card).
pub fn submit(model: &mut BoxModel, backend: &mut dyn BoxBackend, line: &str) {
    let ctx = model.live.context(backend, Channel::Box);
    model.live.lines += 1;
    let routed = route(line, &ctx);
    dispatch(model, backend, routed);
}

/// Send what the rules decided.
fn dispatch(model: &mut BoxModel, backend: &mut dyn BoxBackend, routed: Routed) {
    match routed {
        Routed::Empty => {}
        Routed::Refused(why) => model.say(Line::Error(why)),
        Routed::Question(text) => match backend.route_question(&text) {
            Ok(()) => model.say(Line::Notice(
                "taken as a question: the answer route".to_owned(),
            )),
            Err(e) => model.say(Line::Error(format!("not routed: {e}"))),
        },
        // The prefix keeps the port's own routing from reading it again.
        Routed::Note(text) => model.send_line(backend, InboundKind::Note, &format!("/note {text}")),
        Routed::Change { text, now } => {
            let text = if now { format!("/now {text}") } else { text };
            model.send_line(backend, InboundKind::Change, &text);
        }
        Routed::Direct {
            contract,
            text,
            now,
        } => send_direct(model, backend, &contract, &text, now),
        Routed::Uncertain {
            case,
            text,
            first,
            second,
        } => {
            *model.live.confirms.entry(case).or_default() += 1;
            model.say(Line::Notice(
                "that line can be read two ways; choose one below".to_owned(),
            ));
            model.live.pending = Some(Confirm {
                text,
                case,
                first,
                second,
            });
        }
    }
}

/// Send `text` straight to work node `contract`: `/now` interrupts the round in flight, and
/// otherwise the text is injected at the worker's next boundary. The box's `/to` and the
/// node composer share this one path into the orchestrator's intake.
pub(crate) fn send_direct(
    model: &mut BoxModel,
    backend: &mut dyn BoxBackend,
    contract: &str,
    text: &str,
    now: bool,
) {
    let text = if now {
        format!("/now {text}")
    } else {
        text.to_owned()
    };
    model.send_line(backend, InboundKind::Direct, &format!("{contract} {text}"));
}

/// The user answered the card: `first` takes the preselected reading.
pub fn answer_confirm(model: &mut BoxModel, backend: &mut dyn BoxBackend, first: bool) {
    let Some(c) = model.live.pending.take() else {
        return;
    };
    let reading = if first { c.first } else { c.second };
    let routed = match reading {
        Reading::Question => Routed::Question(c.text),
        Reading::Change | Reading::AnswerCard => Routed::Change {
            text: c.text,
            now: false,
        },
        Reading::ToNode(contract) => Routed::Direct {
            contract,
            text: c.text,
            now: false,
        },
    };
    dispatch(model, backend, routed);
}

/// `/note`, `/now` and `/to` lines, by the same rules.
pub fn submit_command(model: &mut BoxModel, backend: &mut dyn BoxBackend, line: &str) {
    submit(model, backend, line);
}

/// `/close` and `/new`: end the session of a run that stays open.
pub fn close(model: &mut BoxModel, backend: &mut dyn BoxBackend, new: bool) {
    if !matches!(backend.state(), BackendState::Running { .. }) {
        model.say(Line::Error("no run is open in this window".to_owned()));
        return;
    }
    match backend.close() {
        Ok(()) if new => model.say(Line::Notice(
            "the session closes when the run is complete; work in progress is not cut. Then \
             start the next run with /run <instruction>"
                .to_owned(),
        )),
        Ok(()) => model.say(Line::Notice(
            "the session closes when the run is complete; work in progress is not cut".to_owned(),
        )),
        Err(e) => model.say(Line::Error(format!("not closed: {e}"))),
    }
}

fn reading_label(r: &Reading) -> String {
    match r {
        Reading::Question => "Ask it as a question".to_owned(),
        Reading::Change => "Change the plan".to_owned(),
        Reading::ToNode(c) => format!("Send it to {c}"),
        Reading::AnswerCard => "Answer the open card".to_owned(),
    }
}

/// The confirm card: the held line and its two readings, the first
/// preselected and filled (CMP-BTN-2).
pub fn confirm_card(
    ui: &mut egui::Ui,
    model: &mut BoxModel,
    backend: &mut dyn BoxBackend,
    p: &crate::theme::Palette,
) {
    use egui::RichText;
    let Some(c) = model.live.pending.clone() else {
        return;
    };
    let mut choice = None;
    egui::Frame::new()
        .fill(p.additive)
        .corner_radius(crate::theme::radius::CARD)
        .inner_margin(egui::Margin {
            left: 14,
            right: 14,
            top: 10,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("This line can mean two things")
                    .font(crate::theme::medium(13.0))
                    .color(p.text),
            );
            ui.label(RichText::new(&c.text).color(p.text));
            ui.horizontal_wrapped(|ui| {
                if crate::chrome::filled_button(ui, p, &reading_label(&c.first)).clicked() {
                    choice = Some(true);
                }
                if crate::chrome::tonal_button(ui, p, &reading_label(&c.second)).clicked() {
                    choice = Some(false);
                }
            });
        });
    ui.add_space(8.0);
    if let Some(first) = choice {
        answer_confirm(model, backend, first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrator_box::BackendEvent;
    use kgraf_orchestrator::PendingAsk;

    /// A running, live backend that records what the box sent.
    #[derive(Default)]
    struct Recorder {
        sent: Vec<(InboundKind, String)>,
        routed: Vec<String>,
        closed: bool,
    }

    impl BoxBackend for Recorder {
        fn state(&self) -> BackendState {
            BackendState::Running { run: "r1".into() }
        }
        fn send(&mut self, kind: InboundKind, text: &str) -> Result<String, String> {
            self.sent.push((kind, text.to_owned()));
            Ok(format!("m{}", self.sent.len()))
        }
        fn start(&mut self, _instruction: &str) -> Result<(), String> {
            Ok(())
        }
        fn compact(&mut self, _target: Option<String>) -> Result<(), String> {
            Ok(())
        }
        fn pending_asks(&self) -> Vec<PendingAsk> {
            Vec::new()
        }
        fn answer(
            &mut self,
            _id: u64,
            _answer: kgraf_orchestrator::AskAnswer,
        ) -> Result<(), String> {
            Ok(())
        }
        fn poll(&mut self) -> Vec<BackendEvent> {
            Vec::new()
        }
        fn status_from_record(&self) -> Option<String> {
            None
        }
        fn route_question(&mut self, text: &str) -> Result<(), String> {
            self.routed.push(text.to_owned());
            Ok(())
        }
        fn live_changes(&self) -> bool {
            true
        }
        fn close(&mut self) -> Result<(), String> {
            self.closed = true;
            Ok(())
        }
    }

    fn running() -> Recorder {
        Recorder::default()
    }

    fn submit_line(m: &mut BoxModel, b: &mut Recorder, text: &str) {
        submit(m, b, text);
    }

    #[test]
    fn a_plain_line_is_a_change_a_question_goes_to_the_answer_route_and_note_is_a_note() {
        let mut m = BoxModel::default();
        let mut b = running();
        submit_line(&mut m, &mut b, "use postgres for the store");
        submit_line(&mut m, &mut b, "how far along is it?");
        submit_line(&mut m, &mut b, "/note the db is slow");
        assert_eq!(
            b.sent,
            [
                (InboundKind::Change, "use postgres for the store".to_owned()),
                (InboundKind::Note, "/note the db is slow".to_owned()),
            ]
        );
        assert_eq!(b.routed, ["how far along is it?".to_owned()]);
    }

    #[test]
    fn to_and_now_send_a_direct_message_and_an_interrupting_change() {
        let mut m = BoxModel::default();
        let mut b = running();
        submit_line(&mut m, &mut b, "/to c3 use tabs");
        submit_line(&mut m, &mut b, "/now stop the migration");
        assert_eq!(
            b.sent,
            [
                (InboundKind::Direct, "c3 use tabs".to_owned()),
                (InboundKind::Change, "/now stop the migration".to_owned()),
            ]
        );
    }

    #[test]
    fn an_uncertain_line_is_held_until_one_card_click_and_the_first_reading_leads() {
        let mut m = BoxModel::default();
        let mut b = running();
        submit_line(&mut m, &mut b, "why not rename the store to db?");
        assert!(b.sent.is_empty(), "held, not sent");
        let held = m.live.pending().expect("a card").clone();
        assert_eq!(held.first, Reading::Change);
        answer_confirm(&mut m, &mut b, true);
        assert_eq!(
            b.sent,
            [(
                InboundKind::Change,
                "why not rename the store to db?".to_owned()
            )]
        );
        assert!(m.live.pending().is_none());
    }

    #[test]
    fn the_second_reading_sends_the_other_kind() {
        let mut m = BoxModel::default();
        let mut b = running();
        submit_line(&mut m, &mut b, "why not rename the store to db?");
        answer_confirm(&mut m, &mut b, false);
        assert_eq!(b.routed, ["why not rename the store to db?".to_owned()]);
        assert!(b.sent.is_empty());
    }

    #[test]
    fn a_line_naming_the_selected_node_is_confirmed_and_one_that_does_not_is_sent() {
        let mut m = BoxModel::default();
        let mut b = running();
        m.live.select("c3", vec!["src/store.rs".into()]);
        // Not within five seconds of the selection: made old by hand.
        if let Some(s) = m.live.selection.as_mut() {
            s.at = Instant::now() - std::time::Duration::from_secs(60);
        }
        submit_line(&mut m, &mut b, "tighten src/store.rs error handling");
        assert!(m.live.pending().is_some(), "names the node's file");
        m.live.pending = None;
        submit_line(&mut m, &mut b, "use postgres for the store");
        assert_eq!(b.sent.len(), 1, "an unrelated line is sent");
    }

    #[test]
    fn the_confirm_rate_is_kept_per_case() {
        let mut m = BoxModel::default();
        let mut b = running();
        submit_line(&mut m, &mut b, "use postgres");
        submit_line(&mut m, &mut b, "why not rename the store to db?");
        let rates = m.live.rates();
        let r = rates[&UncertainCase::QuestionAndChangeCues];
        assert_eq!((r.lines, r.confirms), (2, 1));
        assert_eq!(rates[&UncertainCase::SelectedNode].confirms, 0);
    }

    #[test]
    fn close_ends_the_session_and_says_so() {
        let mut m = BoxModel::default();
        let mut b = running();
        close(&mut m, &mut b, false);
        assert!(b.closed);
        assert!(matches!(m.lines().last(), Some(Line::Notice(_))));
    }
}
