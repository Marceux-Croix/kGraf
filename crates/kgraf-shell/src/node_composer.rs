//! The composer on a selected work node: a message sent straight to that node's work,
//! never to the planner. It goes through the box's one direct path
//! ([`crate::live_lines::send_direct`]) into the orchestrator's intake as a direct
//! change, the same as `/to <contract> <text>`, so the orchestrator keeps oversight and
//! the node shows the message (see [`crate::direct_marks`]).
//!
//! - The node must be a contract of a run, open (the worker takes the message) or
//!   verified (a follow-up goes through the delta path). A gate, a schedule or the run
//!   root has no work to talk to.
//! - The node's run must be the one open in this window, with live changes on: the
//!   hosted run is the only one that can take a message. Otherwise the composer says
//!   why it is off and sends nothing.
//! - The mode is the session composer's: at the next boundary, or interrupt now.
//!
//! Style: the composer row is CMP-FLD-5 (field, then Send); Enter sends and Shift+Enter
//! adds a line (CMP-FLD-3); labels are verbs (CMP-BTN-4); the mode is a chip pair
//! (CMP-CHIP-4).

use kgraf_orchestrator::StoredRun;

use crate::live_lines::send_direct;
use crate::orchestrator_box::{BackendState, BoxBackend, BoxModel};
use crate::run_view::records;

/// How the text reaches the worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NodeMode {
    /// At the worker's next boundary.
    #[default]
    AtBoundary,
    /// Interrupting the round in flight.
    Interrupt,
}

impl NodeMode {
    pub fn label(self) -> &'static str {
        match self {
            NodeMode::AtBoundary => "At the next boundary",
            NodeMode::Interrupt => "Interrupt now",
        }
    }
}

/// Where a message from the composer would go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The contract of the run open in this window.
    Ready { contract: String },
    /// Nothing can take a message now, and why.
    Off(&'static str),
}

/// The target of the selected work node `work_key` (`run/contract`).
pub fn target_for(work_key: &str, runs: &[StoredRun], backend: &dyn BoxBackend) -> Target {
    let Some((run, contract)) = work_key.split_once('/') else {
        return Target::Off("Only a contract takes a direct message.");
    };
    if !is_contract(work_key, runs) {
        return Target::Off("Only a contract takes a direct message.");
    }
    match backend.state() {
        BackendState::Running { run: hosted } if hosted == run => {}
        _ => return Target::Off("Open this node's run in this window to send it a message."),
    }
    if !backend.live_changes() {
        return Target::Off("Live changes are off, so this run takes no direct message.");
    }
    Target::Ready {
        contract: contract.to_owned(),
    }
}

/// What the composer decided on submit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeSend {
    Send {
        contract: String,
        text: String,
        now: bool,
    },
    /// Never sent, and why.
    Refused(&'static str),
}

/// The composer's state: the text, the mode, and the node the text was written for.
#[derive(Debug, Default)]
pub struct NodeComposer {
    pub input: String,
    pub mode: NodeMode,
    for_node: Option<String>,
}

impl NodeComposer {
    /// Tells the composer which node is selected. The text written for another node
    /// is dropped: it must never reach a node it was not written for.
    pub fn focus(&mut self, work_key: &str) {
        if self.for_node.as_deref() != Some(work_key) {
            self.input.clear();
            self.for_node = Some(work_key.to_owned());
        }
    }

    /// Takes the text for `target`, clearing it only when it is sent.
    pub fn submit(&mut self, target: &Target) -> NodeSend {
        let Target::Ready { contract } = target else {
            return NodeSend::Refused("this node takes no direct message now");
        };
        let text = self.input.trim();
        if text.is_empty() {
            return NodeSend::Refused("an empty message is not sent");
        }
        let send = NodeSend::Send {
            contract: contract.clone(),
            text: text.to_owned(),
            now: self.mode == NodeMode::Interrupt,
        };
        self.input.clear();
        send
    }
}

/// Sends what the composer decided through the box's direct path. A refusal is said in
/// the box.
pub fn deliver(model: &mut BoxModel, backend: &mut dyn BoxBackend, send: NodeSend) {
    match send {
        NodeSend::Send {
            contract,
            text,
            now,
        } => send_direct(model, backend, &contract, &text, now),
        NodeSend::Refused(why) => model.say(crate::orchestrator_box::Line::Error(why.to_owned())),
    }
}

/// Draws the composer for the selected node and returns what the user submitted this
/// frame. `target` says whether the node takes a message; when it does not, the reason
/// is shown and no field is drawn.
pub fn show(
    ui: &mut egui::Ui,
    p: &crate::theme::Palette,
    composer: &mut NodeComposer,
    contract_label: &str,
    target: &Target,
) -> Option<NodeSend> {
    use egui::RichText;
    ui.separator();
    if let Target::Off(why) = target {
        ui.label(RichText::new(*why).small().color(p.text_2));
        return None;
    }
    ui.label(
        RichText::new(format!(
            "Direct message to {contract_label}: its worker sees it, and the orchestrator keeps oversight"
        ))
        .small()
        .color(p.text_2),
    );
    ui.horizontal(|ui| {
        for mode in [NodeMode::AtBoundary, NodeMode::Interrupt] {
            if crate::chrome::chip(ui, p, mode.label(), composer.mode == mode, None).clicked() {
                composer.mode = mode;
            }
        }
    });
    let mut out = None;
    ui.horizontal(|ui| {
        let field = crate::composer_field::show(
            ui,
            p,
            "node_composer",
            &mut composer.input,
            "Write to this node's work",
            (ui.available_width() - 80.0).max(120.0),
        );
        if ui.button("Send").clicked() || field.send {
            out = Some(composer.submit(target));
        }
    });
    out
}

/// The composer for the node selected in `i`'s window: its target is read from the stored
/// runs and the hosted run, and a submitted message is delivered through the box.
pub fn show_selected(
    i: &mut crate::interaction::Interaction,
    ui: &mut egui::Ui,
    p: &crate::theme::Palette,
    work_key: &str,
) {
    i.node_composer.focus(work_key);
    let target = target_for(work_key, &i.runs.runs, i.host());
    let label = work_key.split_once('/').map_or(work_key, |(_, c)| c);
    // Only a contract has a composer: every other node (a gate, a schedule, the run
    // root) shows nothing here, so no second place to look appears for it.
    if matches!(target, Target::Off(_)) && !is_contract(work_key, &i.runs.runs) {
        return;
    }
    if let Some(send) = show(ui, p, &mut i.node_composer, label, &target) {
        let (model, host) = i.box_and_host();
        deliver(model, host, send);
    }
}

/// Whether `work_key` names a contract (open or verified) of a stored run.
fn is_contract(work_key: &str, runs: &[StoredRun]) -> bool {
    let Some((run, contract)) = work_key.split_once('/') else {
        return false;
    };
    records(runs)
        .filter(|r| r.run.as_str() == run)
        .any(|r| r.contract(contract).is_some() || r.is_verified(contract))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_view::tests::{contract, stored};
    use kgraf_core::RunId;
    use kgraf_orchestrator::{AskAnswer, ContractStatus, InboundKind, PendingAsk, RunStateRecord};

    /// A backend that records what the box sent, with a settable run and live flag.
    struct Backend {
        run: Option<String>,
        live: bool,
        sent: Vec<(InboundKind, String)>,
    }

    impl Backend {
        fn on(run: &str) -> Self {
            Self {
                run: Some(run.to_owned()),
                live: true,
                sent: Vec::new(),
            }
        }
    }

    impl BoxBackend for Backend {
        fn state(&self) -> BackendState {
            match &self.run {
                Some(run) => BackendState::Running { run: run.clone() },
                None => BackendState::Idle {
                    can_start: true,
                    reason: String::new(),
                },
            }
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
        fn answer(&mut self, _id: u64, _answer: AskAnswer) -> Result<(), String> {
            Ok(())
        }
        fn poll(&mut self) -> Vec<crate::orchestrator_box::BackendEvent> {
            Vec::new()
        }
        fn status_from_record(&self) -> Option<String> {
            None
        }
        fn live_changes(&self) -> bool {
            self.live
        }
    }

    fn runs() -> Vec<StoredRun> {
        let mut r = RunStateRecord::new(RunId::new("r1"), "build it", 0);
        r.open_contracts
            .push(contract("c1", ContractStatus::Dispatched, &["w1"]));
        r.open_contracts
            .push(contract("c2", ContractStatus::Dispatched, &["w2"]));
        r.verified_contracts.push("c0".into());
        vec![stored(r)]
    }

    #[test]
    fn the_target_is_the_selected_contract_of_the_hosted_run() {
        let b = Backend::on("r1");
        assert_eq!(
            target_for("r1/c2", &runs(), &b),
            Target::Ready {
                contract: "c2".into()
            }
        );
        // Verified work takes a follow-up.
        assert_eq!(
            target_for("r1/c0", &runs(), &b),
            Target::Ready {
                contract: "c0".into()
            }
        );
    }

    #[test]
    fn a_node_that_is_no_contract_of_a_run_takes_no_message() {
        let b = Backend::on("r1");
        for key in [
            "run:r1",
            "r1/gate/g",
            "r1/nope",
            "r9/c1",
            "work:schedules/x",
        ] {
            assert!(
                matches!(target_for(key, &runs(), &b), Target::Off(_)),
                "{key}"
            );
        }
    }

    #[test]
    fn a_run_that_is_not_hosted_here_or_with_live_changes_off_takes_no_message() {
        let mut b = Backend::on("r2");
        assert!(matches!(target_for("r1/c1", &runs(), &b), Target::Off(_)));
        b.run = None;
        assert!(matches!(target_for("r1/c1", &runs(), &b), Target::Off(_)));
        let mut b = Backend::on("r1");
        b.live = false;
        assert!(matches!(target_for("r1/c1", &runs(), &b), Target::Off(_)));
    }

    #[test]
    fn the_composer_sends_to_the_selected_node_through_the_direct_path() {
        let mut b = Backend::on("r1");
        let mut model = BoxModel::default();
        let mut c = NodeComposer::default();
        c.focus("r1/c2");
        c.input = "  use tabs  ".to_owned();
        let target = target_for("r1/c2", &runs(), &b);
        let send = c.submit(&target);
        deliver(&mut model, &mut b, send);
        // The same call `/to c2 use tabs` makes: the Direct kind, the contract first.
        assert_eq!(b.sent, [(InboundKind::Direct, "c2 use tabs".to_owned())]);
        assert!(c.input.is_empty(), "sent text is cleared");
    }

    #[test]
    fn interrupt_mode_sends_now_and_the_other_node_is_not_touched() {
        let mut b = Backend::on("r1");
        let mut model = BoxModel::default();
        let mut c = NodeComposer::default();
        c.focus("r1/c1");
        c.mode = NodeMode::Interrupt;
        c.input = "stop the migration".to_owned();
        let send = c.submit(&target_for("r1/c1", &runs(), &b));
        deliver(&mut model, &mut b, send);
        assert_eq!(
            b.sent,
            [(InboundKind::Direct, "c1 /now stop the migration".to_owned())]
        );
    }

    #[test]
    fn text_written_for_one_node_is_dropped_when_another_is_selected() {
        let mut c = NodeComposer::default();
        c.focus("r1/c1");
        c.input = "for c1 only".to_owned();
        c.focus("r1/c1");
        assert_eq!(c.input, "for c1 only", "same node keeps its text");
        c.focus("r1/c2");
        assert!(c.input.is_empty(), "another node never gets it");
    }

    #[test]
    fn an_empty_message_or_an_off_target_sends_nothing_and_keeps_the_text() {
        let mut c = NodeComposer {
            input: "   ".to_owned(),
            ..NodeComposer::default()
        };
        let ready = Target::Ready {
            contract: "c1".into(),
        };
        assert!(matches!(c.submit(&ready), NodeSend::Refused(_)));
        c.input = "keep me".to_owned();
        assert!(matches!(c.submit(&Target::Off("no")), NodeSend::Refused(_)));
        assert_eq!(c.input, "keep me");
        let mut b = Backend::on("r1");
        let mut model = BoxModel::default();
        deliver(&mut model, &mut b, NodeSend::Refused("no"));
        assert!(b.sent.is_empty());
    }

    /// The drawn composer: typing and pressing Enter submits to the node, and a node that
    /// takes no message shows the reason instead of a field (CMP-FLD-3).
    #[test]
    fn the_drawn_composer_submits_on_enter_and_an_off_node_shows_its_reason() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        type State = (NodeComposer, Target, Vec<NodeSend>);
        let make = |target: Target| {
            let mut c = NodeComposer::default();
            c.focus("r1/c2");
            let mut h = Harness::builder()
                .with_size(egui::vec2(500.0, 300.0))
                .build_ui_state(
                    |ui, (c, target, sent): &mut State| {
                        if !crate::theme::ensure(ui.ctx()) {
                            return;
                        }
                        let p = crate::theme::Palette::dark();
                        if let Some(s) = show(ui, &p, c, "c2", target) {
                            sent.push(s);
                        }
                    },
                    (c, target, Vec::new()),
                );
            h.run();
            h.run();
            h
        };
        let mut h = make(Target::Ready {
            contract: "c2".into(),
        });
        h.get_by_role(egui::accesskit::Role::MultilineTextInput)
            .focus();
        h.run();
        h.get_by_role(egui::accesskit::Role::MultilineTextInput)
            .type_text("use tabs");
        h.run();
        h.key_press(egui::Key::Enter);
        h.run();
        assert_eq!(
            h.state().2,
            [NodeSend::Send {
                contract: "c2".into(),
                text: "use tabs".into(),
                now: false
            }]
        );
        let h = make(Target::Off(
            "Live changes are off, so this run takes no direct message.",
        ));
        h.get_by_label_contains("Live changes are off");
        assert!(
            h.query_by_role(egui::accesskit::Role::MultilineTextInput)
                .is_none(),
            "no field for an off node"
        );
    }
}
