//! A message the user sends straight to one work node (decision 0100,
//! section 7a): the node's composer, or `/to <contract> <text>`. It skips the
//! orchestrator's planner, and the orchestrator keeps oversight.
//!
//! ```text
//!   row folded (node_message) --rules read the text--> small | big | refused
//!
//!   small  running : injected at the next boundary (or at once, /now); the
//!                    contract's instruction takes the text as an additive
//!                    amendment, so a retry, the retry digest, the verifier
//!                    and a resume read it; the worker's tool calls are
//!                    watched until the attempt ends (rules 2 to 4)
//!          queued/held: the amendment alone; the watch rides the first
//!                    attempt that carries it
//!          verified: a follow-up, through the delta path
//!   big    the worker keeps going inside its scope and is told to report a
//!          `direct_change` shortfall; one `replan_delta` call reconciles
//!   refused (a conflict, rule 2): said to the user and the worker; if the
//!          attempt may have touched what another worker holds, it is
//!          stopped, nothing of it is merged, and a new attempt starts from
//!          the tip with the stopped attempt's digest and without the text
//! ```
//!
//! No planner call is made on the small path. Every message is a row of the
//! change log (`source = direct`) and a trace record, and shows on its node.

use super::*;
use crate::challenge::ContractReply;
use crate::delta::{AppliedOps, ChangeSource, ChangeState, DeltaClass};
use crate::direct_change::{
    DirectScope, DirectWatch, Verdict, already_reconciled, amend_instruction, direct_target,
    injected_text, judge_text, path_tokens, reconciles_mark,
};
use crate::run_intake::NODE_NOW_SUFFIX;
use kgraf_graph::IntakeRow;

/// A rule fired on one tool call of a watched worker.
pub(crate) struct Observed {
    pub contract: String,
    /// The change-log number of the direct message the watch belongs to.
    pub message: u32,
    pub verdict: Verdict,
}

/// The watches of one attempt, filled by the loop and read by the attempt's
/// task as the worker's events pass.
#[derive(Clone, Default)]
pub(crate) struct WatchSlot {
    watches: Arc<Mutex<Vec<DirectWatch>>>,
}

impl WatchSlot {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<DirectWatch>> {
        self.watches.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(super) fn add(&self, watch: DirectWatch) {
        self.lock().push(watch);
    }

    /// The verdicts one worker event fires: a tool call that began.
    pub(crate) fn observe(&self, event: &WorkerEvent) -> Vec<(u32, Verdict)> {
        let WorkerEvent::ToolCallStarted { tool, input, .. } = event else {
            return Vec::new();
        };
        let mut fired = Vec::new();
        for watch in self.lock().iter_mut() {
            if let Some(v) = watch.observe(tool, input) {
                fired.push((watch.change, v));
            }
        }
        fired
    }
}

/// What an attempt's task needs to report a rule that fired.
#[derive(Clone)]
pub(crate) struct WatchHandle {
    pub slot: WatchSlot,
    pub tx: mpsc::Sender<LoopMsg>,
    pub contract: String,
}

impl WatchHandle {
    /// Judge one event; tell the loop of each rule it fires.
    pub(crate) async fn observe(&self, event: &WorkerEvent) {
        for (message, verdict) in self.slot.observe(event) {
            let _ = self
                .tx
                .send(LoopMsg::DirectObserved(Box::new(Observed {
                    contract: self.contract.clone(),
                    message,
                    verdict,
                })))
                .await;
        }
    }
}

/// Loop-only state of direct messages.
#[derive(Default)]
pub(super) struct DirectRuntime {
    /// Each live attempt's watches.
    pub(super) slots: BTreeMap<AgentId, WatchSlot>,
    /// Watches waiting for the next attempt of a queued or held contract.
    pub(super) pending: BTreeMap<String, Vec<DirectWatch>>,
}

impl RunLoop {
    /// The facts the rules read for `contract`.
    fn direct_scope(&self, contract: &OpenContract) -> DirectScope {
        let (interface_paths, interface_names) = self
            .contracts
            .as_ref()
            .map(|d| d.interface_facts(&contract.contract))
            .unwrap_or_default();
        let routes = self
            .s
            .routes
            .iter()
            .flat_map(|r| [r.name.clone(), r.model().to_owned()])
            .filter(|n| !n.is_empty())
            .collect();
        DirectScope {
            contract: contract.contract.clone(),
            writes: contract.writes.iter().map(|w| w.path.clone()).collect(),
            others: self
                .record
                .open_contracts
                .iter()
                .filter(|o| o.contract != contract.contract)
                .map(|o| {
                    (
                        o.contract.clone(),
                        o.writes.iter().map(|w| w.path.clone()).collect(),
                    )
                })
                .collect(),
            interface_paths,
            interface_names,
            routes,
            acceptance_command: self
                .record
                .plan_specs
                .get(&contract.contract)
                .map(|s| s.acceptance.clone())
                .filter(|a| !a.trim().is_empty()),
            // The files the acceptance names that the contract does not
            // write: its tests, which a message must not change.
            test_files: self
                .record
                .plan_specs
                .get(&contract.contract)
                .map(|s| {
                    path_tokens(&s.acceptance)
                        .into_iter()
                        .filter(|p| {
                            !contract
                                .writes
                                .iter()
                                .any(|w| kgraf_runtime::same_path(Path::new(&w.path), Path::new(p)))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            roots: contract
                .workspace
                .iter()
                .cloned()
                .chain(self.s.workspaces.repo_root())
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
        }
    }

    /// Whether message `message` already has its one reconciliation, read
    /// from the change log, so a resume does not start it again.
    fn is_reconciled(&self, message: u32) -> bool {
        already_reconciled(
            self.record
                .changes
                .iter()
                .filter(|c| c.source == ChangeSource::Direct)
                .map(|c| (c.number, c.text.as_str())),
            message,
        )
    }

    /// An intake row of kind `node_message`, with `live_changes` on.
    pub(super) async fn fold_node_message(
        &mut self,
        row: &IntakeRow,
    ) -> Result<(), OrchestratorError> {
        let started = std::time::Instant::now();
        self.fold_node_message_inner(row).await?;
        // B15, the loop's share: from the row folded to the text handed to the
        // worker's injector. The worker's own round after it is model time.
        let us = i64::try_from(started.elapsed().as_micros()).unwrap_or(i64::MAX);
        self.emit_latency(
            crate::latency::LatencyKind::NodeNoteDelivered,
            crate::latency::attribute(us, &[], &[]),
            None,
        )
        .await
    }

    async fn fold_node_message_inner(&mut self, row: &IntakeRow) -> Result<(), OrchestratorError> {
        let (target, now) = match row.target.strip_suffix(NODE_NOW_SUFFIX) {
            Some(t) => (t.to_owned(), true),
            None => (row.target.clone(), false),
        };
        let text = row.body.clone();
        let session = self.record.reopens;
        // The user's own words reach the change log even when nothing can be
        // done with them, so the refusal is on the record.
        let Some(contract) = self.record.contract(&target).cloned() else {
            if self.record.is_verified(&target) {
                // Verified work is no longer held: a follow-up, through the
                // delta path.
                let number = self.take_change(
                    ChangeSource::Direct,
                    &format!(
                        "A direct message from the user for contract `{target}`, which is \
                         verified: {text}"
                    ),
                    None,
                    Received::now(),
                    session,
                )?;
                return self
                    .trace_direct(
                        number,
                        "verified",
                        &target,
                        "a follow-up through the delta path",
                    )
                    .await;
            }
            let number = self.take_change(
                ChangeSource::Direct,
                &format!("[to contract {target}] {text}"),
                None,
                Received::now(),
                session,
            )?;
            return self
                .refuse_direct(
                    number,
                    &target,
                    format!(
                        "contract `{target}` is not open in this run, so nothing took the message"
                    ),
                    None,
                )
                .await;
        };
        // The attempts have all ended and the result is being decided: text
        // added now would reach neither the work being checked nor, if it
        // passes, a later attempt. Said, never dropped quietly.
        if self.in_flight.get(&target).is_some_and(|f| {
            being_checked(
                f.running,
                f.cancels.is_empty(),
                f.queued,
                f.handed_back.is_some(),
            )
        }) {
            let number = self.take_change(
                ChangeSource::Direct,
                &format!("[to contract {target}] {text}"),
                None,
                Received::now(),
                session,
            )?;
            return self
                .refuse_direct(
                    number,
                    &target,
                    format!(
                        "contract `{target}` is being checked now, so the message would not \
                         reach its work; send it again once the check has ended"
                    ),
                    None,
                )
                .await;
        }
        let scope = self.direct_scope(&contract);
        let verdict = judge_text(&text, &scope);
        let running: Vec<AgentId> = self
            .in_flight
            .get(&target)
            .map(|f| f.cancels.keys().cloned().collect())
            .unwrap_or_default();
        let mode = if now {
            InjectMode::Interrupt
        } else {
            InjectMode::AtBoundary
        };
        match verdict.clone() {
            Verdict::Refused(rule) => {
                let number = self.take_change(
                    ChangeSource::Direct,
                    &format!("[to contract {target}] {text}"),
                    None,
                    Received::now(),
                    session,
                )?;
                let reason = rule.reason();
                for w in &running {
                    self.deliver_to_worker(
                        w,
                        format!("direct-{number}-{w}"),
                        InboxKind::Note,
                        mode,
                        &injected_text(&text, &verdict),
                    );
                }
                self.refuse_direct(number, &target, reason, Some(rule.number()))
                    .await
            }
            Verdict::Big(rule) => {
                // The worker goes on inside its scope; the plan is reconciled
                // by one background delta that reads the text and the reason.
                let number = self.take_change(
                    ChangeSource::Direct,
                    &format!(
                        "A direct message from the user for contract `{target}`, judged a big \
                         change because {}: {text}",
                        rule.reason()
                    ),
                    None,
                    Received::now(),
                    session,
                )?;
                let body = injected_text(&text, &verdict);
                for w in &running {
                    self.deliver_to_worker(
                        w,
                        format!("direct-{number}-{w}"),
                        InboxKind::Note,
                        mode,
                        &body,
                    );
                }
                self.watch_attempts(&target, &scope, number, &running);
                self.trace_direct(number, "big", &target, &rule.reason())
                    .await
            }
            Verdict::Small => {
                let number = self.take_change(
                    ChangeSource::Direct,
                    &format!("[to contract {target}] {text}"),
                    None,
                    Received::now(),
                    session,
                )?;
                self.amend_directly(&target, &text);
                let body = injected_text(&text, &verdict);
                for w in &running {
                    self.deliver_to_worker(
                        w,
                        format!("direct-{number}-{w}"),
                        InboxKind::Note,
                        mode,
                        &body,
                    );
                }
                self.watch_attempts(&target, &scope, number, &running);
                if let Some(c) = self.record.changes.get_mut(number as usize - 1) {
                    c.state = ChangeState::Applied;
                    c.class = Some(DeltaClass::Additive);
                    c.outside_done = true;
                    c.applied = Some(AppliedOps {
                        amended: vec![target.clone()],
                        ..AppliedOps::default()
                    });
                }
                self.save()?;
                let state = if running.is_empty() {
                    "an amendment of its instruction"
                } else {
                    "injected, and an amendment of its instruction"
                };
                self.trace_direct(number, "small", &target, state).await
            }
        }
    }

    /// Append the user's text to the contract's instruction, additively: the
    /// old instruction stays first, so every later reader sees the same text.
    fn amend_directly(&mut self, id: &str, text: &str) {
        let Some(c) = self.record.contract_mut(id) else {
            return;
        };
        let new = amend_instruction(&c.instruction, text);
        c.instruction.clone_from(&new);
        if let Some(last) = c.lineage_tasks.last_mut() {
            last.clone_from(&new);
        }
        if let Some(spec) = self.record.plan_specs.get_mut(id) {
            spec.instruction = new;
        }
    }

    /// Take the amendment back out of the instruction, for a refused message
    /// that was already applied.
    fn withdraw_amendment(&mut self, id: &str, text: &str) {
        let tail = format!("\n\nFrom the user, directly: {text}");
        let strip = |s: &mut String| {
            if let Some(at) = s.rfind(&tail) {
                s.replace_range(at..at + tail.len(), "");
            }
        };
        if let Some(c) = self.record.contract_mut(id) {
            strip(&mut c.instruction);
            if let Some(last) = c.lineage_tasks.last_mut() {
                strip(last);
            }
        }
        if let Some(spec) = self.record.plan_specs.get_mut(id) {
            strip(&mut spec.instruction);
        }
    }

    /// Watch the work of the attempts that carry message `number`: the live
    /// ones now, a queued contract's first attempt when it starts.
    fn watch_attempts(
        &mut self,
        contract: &str,
        scope: &DirectScope,
        number: u32,
        running: &[AgentId],
    ) {
        let watch = DirectWatch::new(scope.clone(), number);
        if running.is_empty() {
            self.direct
                .pending
                .entry(contract.to_owned())
                .or_default()
                .push(watch);
            return;
        }
        for w in running {
            if let Some(slot) = self.direct.slots.get(w) {
                slot.add(watch.clone());
            }
        }
    }

    /// Forget the watches waiting for contracts that are no longer open: no
    /// attempt of them will start to carry them.
    pub(super) fn prune_pending_watches(&mut self) {
        let open: BTreeSet<&str> = self
            .record
            .open_contracts
            .iter()
            .map(|c| c.contract.as_str())
            .collect();
        self.direct
            .pending
            .retain(|id, _| open.contains(id.as_str()));
    }

    /// An attempt of `contract` starts: the watches waiting for it join it.
    pub(super) fn attach_pending_watches(&mut self, contract: &str, slot: &WatchSlot) {
        for watch in self.direct.pending.remove(contract).unwrap_or_default() {
            slot.add(watch);
        }
    }

    async fn trace_direct(
        &mut self,
        number: u32,
        step: &str,
        contract: &str,
        detail: &str,
    ) -> Result<(), OrchestratorError> {
        let at_ms = self.now();
        self.trace(TraceEvent::Change {
            at_ms,
            number,
            step: format!("direct_{step}"),
            class: None,
            detail: format!("to {contract}: {detail}"),
        })
        .await
    }

    /// Say a refusal to the user and record it: the message is never applied.
    async fn refuse_direct(
        &mut self,
        number: u32,
        contract: &str,
        reason: String,
        rule: Option<u8>,
    ) -> Result<(), OrchestratorError> {
        let why = match rule {
            Some(r) => format!("{reason} (rule {r})"),
            None => reason,
        };
        let why = kgraf_secrets::scrub_persist_owned(why);
        self.notices.insert(format!(
            "your message to {contract} was refused and not applied: {why}"
        ));
        if let Some(c) = self.record.changes.get_mut(number as usize - 1) {
            c.state = ChangeState::Refused {
                reason: why.clone(),
            };
            c.outside_done = true;
        }
        self.save()?;
        self.trace_direct(number, "refused", contract, &why).await
    }

    /// A rule fired on a tool call of a watched worker.
    pub(super) async fn on_direct_observed(
        &mut self,
        o: Observed,
    ) -> Result<(), OrchestratorError> {
        let Some(change) = self.record.changes.get(o.message as usize - 1).cloned() else {
            return Ok(());
        };
        match o.verdict {
            Verdict::Small => Ok(()),
            Verdict::Big(rule) => {
                self.start_reconcile(
                    &o.contract,
                    o.message,
                    &change.text,
                    &format!("the worker's own work: {}", rule.reason()),
                )
                .await
            }
            Verdict::Refused(rule) => {
                let reason = rule.reason();
                // A reconciliation of this message that the plan already took
                // in cannot be undone here: the message is not marked
                // refused, the user is told, and the conflicting attempt still
                // restarts. One not yet applied is cancelled, so the refused
                // text never reaches the plan.
                let mut taken_in = false;
                let marks = reconciles_mark(o.message);
                for i in 0..self.record.changes.len() {
                    let c = &self.record.changes[i];
                    if c.source != ChangeSource::Direct || !c.text.contains(&marks) {
                        continue;
                    }
                    if c.state == ChangeState::Applied {
                        taken_in = true;
                    } else if c.state.is_open() {
                        let number = c.number;
                        self.drop_change_card(number);
                        // Not counted: the user's message was refused, not
                        // the planner's answer.
                        self.leave_unapplied(
                            i,
                            ChangeState::Refused {
                                reason: kgraf_secrets::scrub_persist_owned(format!(
                                    "the message it reconciles was refused: {reason}"
                                )),
                            },
                            false,
                        )
                        .await?;
                    }
                }
                let text = change
                    .text
                    .strip_prefix(&format!("[to contract {}] ", o.contract))
                    .unwrap_or(&change.text)
                    .to_owned();
                if taken_in {
                    self.notices
                        .insert(kgraf_secrets::scrub_persist_owned(format!(
                            "your message to {} conflicts with another contract's work ({reason}), \
                             but the plan already took it in; the attempt that touched that work \
                             was stopped and a new one starts from the branch tip",
                            o.contract
                        )));
                } else {
                    self.withdraw_amendment(&o.contract, &text);
                    // Through `leave_unapplied`: the message's own change can
                    // be a delta change with a started contract, which is
                    // cut with it. Not counted: the user's message was
                    // refused, not the planner's answer.
                    let own = o.message as usize - 1;
                    if own < self.record.changes.len() {
                        self.leave_unapplied(
                            own,
                            ChangeState::Refused {
                                reason: kgraf_secrets::scrub_persist_owned(format!(
                                    "{reason} (rule {})",
                                    rule.number()
                                )),
                            },
                            false,
                        )
                        .await?;
                        self.record.changes[own].applied = None;
                    }
                    self.notices
                        .insert(kgraf_secrets::scrub_persist_owned(format!(
                            "your message to {} was refused and undone: {reason}; its attempt \
                             was stopped and a new one starts from the branch tip without your \
                             text",
                            o.contract
                        )));
                }
                self.restart_attempt(
                    &o.contract,
                    o.message,
                    &format!(
                        "this attempt was stopped because a direct message from the user was \
                         refused ({reason}); the message is not part of the contract"
                    ),
                );
                self.save()?;
                self.trace_direct(o.message, "refused", &o.contract, &reason)
                    .await
            }
        }
    }

    /// Stop `contract`'s attempt and start another from the tip, with the
    /// stopped attempt's digest in its brief and none of its edits merged.
    fn restart_attempt(&mut self, contract: &str, number: u32, note: &str) {
        let Some(flight) = self.in_flight.get_mut(contract) else {
            return;
        };
        if flight.cut.is_none() {
            flight.cut = Some(number);
            flight.queued = 0;
            flight.restart = Some(note.to_owned());
            for n in flight.cancels.values() {
                n.notify_one();
            }
        }
        self.live.cutting.insert(contract.to_owned(), number);
    }

    /// Start the one background `replan_delta` of a big direct change, once.
    async fn start_reconcile(
        &mut self,
        contract: &str,
        message: u32,
        text: &str,
        reason: &str,
    ) -> Result<(), OrchestratorError> {
        if self.is_reconciled(message) {
            return Ok(());
        }
        let session = self.record.reopens;
        let number = self.take_change(
            ChangeSource::Direct,
            &format!(
                "A direct message from the user for contract `{contract}` is a big change: \
                 {reason}. The message: {text} {}",
                reconciles_mark(message)
            ),
            None,
            Received::now(),
            session,
        )?;
        self.trace_direct(number, "big", contract, reason).await
    }

    /// A worker's `report_shortfall` of kind `direct_change`: the worker says
    /// the user's message is more than its contract holds. The worker is not
    /// stopped; the reconciliation starts if it has not.
    pub(super) async fn on_direct_shortfall(
        &mut self,
        worker: &AgentId,
        contract: &str,
        need: &str,
        why: &str,
    ) -> Result<ContractReply, OrchestratorError> {
        let newest = self
            .record
            .changes
            .iter()
            .rev()
            .find(|c| {
                c.source == ChangeSource::Direct
                    && direct_target(&c.text) == Some(contract)
                    && !crate::direct_change::is_reconciliation(&c.text)
                    && matches!(
                        c.state,
                        ChangeState::Applied
                            | ChangeState::Received
                            | ChangeState::Planning
                            | ChangeState::Answered
                    )
            })
            .map(|c| (c.number, c.text.clone()));
        // The kind is in every worker's schema for the whole run (one prefix,
        // decision 0043), so the report is judged here, per contract.
        let Some((message, text)) = newest else {
            // The newest direct message to this contract, if one ended.
            let ended = self
                .record
                .changes
                .iter()
                .rev()
                .find(|c| {
                    c.source == ChangeSource::Direct
                        && direct_target(&c.text) == Some(contract)
                        && !crate::direct_change::is_reconciliation(&c.text)
                })
                .map(|c| &c.state);
            return Ok(ContractReply::ShortfallInvalid(
                crate::direct_report_refusal::reply(ended),
            ));
        };
        let detail = kgraf_secrets::scrub_persist_owned(format!(
            "the worker {worker} reports the direct message is a bigger change: {need} {why}"
        ));
        self.start_reconcile(contract, message, &text, &detail)
            .await?;
        Ok(ContractReply::ShortfallAnswered(
            "noted: the plan is being reconciled with the user's message; keep working inside \
             your write scope"
                .into(),
        ))
    }
}

/// Whether a flight's result is being checked: an attempt has ended (so no
/// worker holds a cancel), no further attempt waits, and no handed-back
/// worker waits for its next round. A message sent then reaches neither the
/// checked work nor a later attempt. A flight between two rounds of a
/// worker is not being checked: the next round reads the message.
fn being_checked(running: usize, no_cancels: bool, queued: u32, handed_back: bool) -> bool {
    running > 0 && no_cancels && queued == 0 && !handed_back
}

#[cfg(test)]
mod tests {
    use super::being_checked;

    #[test]
    fn only_a_flight_whose_attempts_all_ended_with_none_to_come_is_being_checked() {
        assert!(being_checked(1, true, 0, false));
        // A worker runs: its next boundary reads the message.
        assert!(!being_checked(1, false, 0, false));
        // Another attempt is queued: it reads the message.
        assert!(!being_checked(1, true, 1, false));
        // A handed-back worker continues: its next round reads it.
        assert!(!being_checked(1, true, 0, true));
        assert!(!being_checked(0, true, 0, false));
    }
}
