//! A change typed while the run is running (decision 0100, section 4): taken
//! from the intake table, batched, planned with one `replan_delta` call, and
//! applied between loop steps to work that is queued, held or running.
//!
//! ```text
//!   row folded --> change (received) --> delta call --> answered
//!   answered --mode asks--> card shown, loop goes on --yes--> next
//!   answered --closes a running contract--> cut asked, the loop goes on
//!        --every cut worker has finished--> applied (discard happens now)
//! ```
//!
//! **The loop is never held by a person.** A card that asks is shown once and
//! polled at each loop step. A contract the change would close stays out of
//! dispatch while the card waits and while its worker winds down.
//!
//! **Live remove and supersede wait for `Finished`.** The worker is cancelled
//! the moment the user said yes, but the contract is closed, its worktree
//! released and its leases dropped only once the worker's task has ended and
//! its result reached the loop; a result that arrives for a cut contract is
//! dropped unverified and unmerged.
//!
//! **Where a change reaches a worker before the delta answer.** A change that
//! names a file a running worker writes goes into that worker's inbox at once
//! (as a note, at its next boundary, or at once with `/now`). The delta then
//! decides the plan.
//!
//! **Staying attached.** With `stay_attached` the loop does not end at
//! `Completed`: it waits for the next change, and ends at `/close` (or a
//! stop). The model copies of a completed run are forgotten and the active
//! mark is cleared only when it ends.

use super::delta_hooks::CardAnswer;
use super::*;
use crate::delta::{self, ChangeSource, ChangeState, RecordedChange};
use crate::direct_change::path_tokens;
use crate::run_intake::RUN_NOW_TARGET;
use kgraf_graph::IntakeRow;
use std::collections::BTreeSet;

/// Loop-only state of live changes.
#[derive(Default)]
pub(super) struct LiveRuntime {
    /// The change whose card waits, and the contracts its answer touches:
    /// they are not dispatched meanwhile.
    pub(super) parked: Option<(u32, BTreeSet<String>)>,
    /// Changes the user said yes to (a card answered), so a step that applies
    /// the change again does not ask again.
    pub(super) approved: BTreeSet<u32>,
    /// The change whose card is on the desk.
    pub(super) card_shown: Option<u32>,
    /// An answer taken from the desk while the change was waiting, kept for
    /// the step that applies it.
    pub(super) card_answer: Option<(u32, bool)>,
    /// Contracts a change cut, waiting for their workers to finish.
    pub(super) cutting: BTreeMap<String, u32>,
    /// Changes typed with `/now`: their redirects interrupt.
    pub(super) now_changes: BTreeSet<u32>,
    /// The run is complete and the loop waits for the next change.
    pub(super) idle: bool,
    /// The user closed the session.
    pub(super) close_requested: bool,
    /// Changes whose delta call was refused by a rate limit once: the one
    /// further attempt is made, never a third.
    pub(super) delta_retried: BTreeSet<u32>,
    /// When each such change's further attempt may start, Unix ms.
    pub(super) delta_retry_at: BTreeMap<u32, i64>,
}

impl LiveRuntime {
    /// Whether `contract` waits for a live change and is not dispatched.
    pub(super) fn holds(&self, contract: &str) -> bool {
        self.cutting.contains_key(contract)
            || self
                .parked
                .as_ref()
                .is_some_and(|(_, ids)| ids.contains(contract))
    }
}

impl RunLoop {
    /// An intake row of kind `change`, with `live_changes` on: reach a
    /// running worker the line names, then batch the line into the change
    /// that has not been planned yet, or start one.
    pub(super) async fn fold_live_change(
        &mut self,
        row: &IntakeRow,
    ) -> Result<(), OrchestratorError> {
        let started = std::time::Instant::now();
        let now = row.target == RUN_NOW_TARGET;
        let reached = self.reach_named_workers(row.id, &row.body, now);
        let session = self.record.reopens;
        let text = kgraf_secrets::intake(&row.body);
        let unplanned = self.record.changes.iter().rposition(|c| {
            c.source == ChangeSource::Change
                && c.session == session
                && c.state == ChangeState::Received
                && c.calls.is_empty()
                && c.reasks == 0
                && c.conflict_reasks == 0
        });
        let number = match unplanned {
            // Lines that arrive while a delta call runs are sent together in
            // the next call: one more paragraph of the same change.
            Some(i) => {
                let c = &mut self.record.changes[i];
                c.text.push_str("\n\n");
                c.text.push_str(&text);
                let number = c.number;
                self.save()?;
                number
            }
            None => self.take_change(
                ChangeSource::Change,
                &row.body,
                None,
                Received::now(),
                session,
            )?,
        };
        if now {
            self.live.now_changes.insert(number);
        }
        let at_ms = self.now();
        self.trace(TraceEvent::Change {
            at_ms,
            number,
            step: "live_received".into(),
            class: None,
            detail: format!(
                "a line typed while the run runs{}; {} running worker(s) named in it were told at once",
                if now { " (/now)" } else { "" },
                reached
            ),
        })
        .await?;
        if reached > 0 {
            let us = i64::try_from(started.elapsed().as_micros()).unwrap_or(i64::MAX);
            self.emit_latency(
                crate::latency::LatencyKind::NodeFilesRedirect,
                crate::latency::attribute(us, &[], &[]),
                None,
            )
            .await?;
        }
        Ok(())
    }

    /// Put `text` in the inbox of every running worker whose contract writes
    /// a file the text names, as a note at its next boundary (or at once for
    /// `/now`). Returns how many workers were reached.
    fn reach_named_workers(&mut self, row: i64, text: &str, now: bool) -> usize {
        let named = path_tokens(text);
        if named.is_empty() {
            return 0;
        }
        let mut targets: Vec<AgentId> = Vec::new();
        for (id, flight) in &self.in_flight {
            let Some(c) = self.record.contract(id) else {
                continue;
            };
            let writes_named = c.writes.iter().any(|w| {
                named
                    .iter()
                    .any(|n| kgraf_runtime::same_path(Path::new(&w.path), Path::new(n)))
            });
            if writes_named {
                targets.extend(flight.cancels.keys().cloned());
            }
        }
        let mode = if now {
            InjectMode::Interrupt
        } else {
            InjectMode::AtBoundary
        };
        let body = format!(
            "The user typed this while the plan was being changed; it names files you write. \
             The plan will be updated from it.\n{text}"
        );
        let mut reached = 0;
        for worker in targets {
            let id = format!("live-{row}-{worker}");
            if self.deliver_to_worker(&worker, id, InboxKind::Note, mode, &body) {
                reached += 1;
            }
        }
        reached
    }

    /// Write one user row into `worker`'s inbox and inject it now or at the
    /// next boundary. `false`: already written (a repeat after a restart), or
    /// the inbox could not be written (said as a notice).
    pub(super) fn deliver_to_worker(
        &mut self,
        worker: &AgentId,
        row_id: String,
        kind: InboxKind,
        mode: InjectMode,
        text: &str,
    ) -> bool {
        let store = sessions::sessions_of(&self.s);
        if store.inbox_item(&row_id).ok().flatten().is_some() {
            return false;
        }
        self.ensure_session_row(worker);
        let now = self.now();
        let item = kgraf_core::session::InboxItem {
            id: row_id,
            session: worker.clone(),
            source: InboxSource::User,
            kind,
            mode,
            // Raw: the inbox store takes it in, and the injection reads its
            // model-facing copy.
            text: text.to_owned(),
            received_ms: now,
            not_before_ms: now,
            delivered: None,
        };
        if let Err(e) = store.push_inbox(&item) {
            self.notices.insert(format!(
                "a message for {worker} could not be recorded, so its next round does not see \
                 it: {e}"
            ));
            return false;
        }
        self.inject_now_or_later(worker, &item);
        true
    }

    /// Run the open changes one step: forget the cuts of changes that ended,
    /// and advance each open change. Called by the loop between steps.
    pub(super) async fn advance_live_changes(&mut self) -> Result<(), OrchestratorError> {
        if self.stopping {
            return Ok(());
        }
        // At every step, with live changes or not (a resumed run whose change
        // ended unapplied makes no change step): a change that ended
        // unapplied keeps no started contract, whose merge would wait for an
        // apply that never comes.
        self.cut_streams_of_unapplied().await?;
        if !self.config.live_changes {
            return Ok(());
        }
        let open: BTreeSet<u32> = self
            .record
            .changes
            .iter()
            .filter(|c| c.state.is_open() || (c.state == ChangeState::Applied && !c.outside_done))
            .map(|c| c.number)
            .collect();
        // A contract a change cut and did not close goes back to the queue,
        // but only once its worker has ended: until then the entry stays, so
        // the contract is held and the result still finds the cut.
        let released = released_cuts(&self.live.cutting, &open, |id| {
            self.in_flight.contains_key(id)
        });
        for id in &released {
            self.live.cutting.remove(id);
        }
        self.live.delta_retried.retain(|n| open.contains(n));
        self.live.delta_retry_at.retain(|n, _| open.contains(n));
        self.prune_pending_watches();
        for id in released {
            self.return_cut_contract(&id).await?;
        }
        if self
            .live
            .parked
            .as_ref()
            .is_some_and(|(n, _)| !open.contains(n))
        {
            self.live.parked = None;
        }
        if open.is_empty() {
            return Ok(());
        }
        self.advance_changes().await?;
        // New work reopened a run that had completed.
        if self.record.status == RunStatus::Running {
            self.leave_idle();
        }
        Ok(())
    }

    /// Take change `number`'s card off the desk, if it is the one shown: the
    /// change ended (refused, pending or cancelled) without the user's answer.
    pub(super) fn drop_change_card(&mut self, number: u32) {
        if self.live.card_shown == Some(number) {
            self.perms.desk.clear_change();
            self.live.card_shown = None;
        }
        if self.live.card_answer.is_some_and(|(n, _)| n == number) {
            self.live.card_answer = None;
        }
    }

    /// Whether live change `change` still waits: for its card, or for the
    /// workers it cut to finish. A card answer taken here is kept for the
    /// step that applies it. Nothing waits once the run stops, its time is
    /// up, or the permission mode no longer asks.
    pub(super) fn live_change_waits(&mut self, change: &delta::RecordedChange) -> bool {
        if self
            .live
            .cutting
            .iter()
            .any(|(id, n)| *n == change.number && self.in_flight.contains_key(id))
        {
            return true;
        }
        if self.live.card_shown != Some(change.number) {
            return false;
        }
        let timeup = self
            .run_deadline
            .as_ref()
            .is_some_and(|d| d.limit_left_ms(self.now()) == 0);
        if self.stop_requested() || self.stopping || timeup {
            return false;
        }
        if let Some(class) = change.class
            && !delta::needs_yes(
                self.perms.control.mode(),
                class,
                change.source.is_users_yes()
                    && !crate::direct_change::is_reconciliation(&change.text),
            )
        {
            return false;
        }
        if self
            .live
            .card_answer
            .is_some_and(|(n, _)| n == change.number)
        {
            return false;
        }
        match self.perms.desk.take_change_answer() {
            Some(a) => {
                self.live.card_answer = Some((change.number, a));
                false
            }
            None => true,
        }
    }

    /// A contract a change cut whose change ended without closing it: its
    /// stopped attempt is given up, and it waits in the queue again from the
    /// branch tip, as a contract no worker ever ran.
    async fn return_cut_contract(&mut self, id: &str) -> Result<(), OrchestratorError> {
        let Some(old) = self.record.contract(id).cloned() else {
            return Ok(());
        };
        if old.status != ContractStatus::Dispatched || self.in_flight.contains_key(id) {
            return Ok(());
        }
        for worker in &old.workers {
            self.s.workspaces.discard_stopped(&old, worker).await;
            self.ensure_session_row(worker);
            if let Err(e) = self.retire_session(worker, SessionOutcome::Cancelled) {
                self.notices.insert(format!(
                    "the session of {worker} could not be marked ended: {e}"
                ));
            }
        }
        if let Some(c) = self.record.contract_mut(id) {
            c.workspace = None;
            c.base = None;
            forget_workers(c);
            c.renewals += 1;
            c.status = ContractStatus::Planned;
            c.retry_at_ms = None;
        }
        let holder = self.holder(&old);
        self.release_leases_if_unused(&holder)?;
        self.save()?;
        let at_ms = self.now();
        self.trace(TraceEvent::Notice {
            at_ms,
            contract: id.to_owned(),
            worker: String::new(),
            detail: format!(
                "{id}: the change that stopped its worker ended without closing it; it runs \
                 again from the branch tip"
            ),
        })
        .await
    }

    /// Whether a change still needs the loop: the run does not end while one
    /// does.
    pub(super) fn live_changes_open(&self) -> bool {
        self.config.live_changes
            && !self.live.close_requested
            && self
                .record
                .changes
                .iter()
                .any(|c| c.state.is_open() || (c.state == ChangeState::Applied && !c.outside_done))
    }

    /// Cut the running workers of the contracts `prepared` closes, once the
    /// user said yes, and say whether any is still winding down. The contract
    /// is closed only when none is (the caller applies then).
    pub(super) async fn cut_closed_contracts(
        &mut self,
        prepared: &crate::delta::Prepared,
        number: u32,
    ) -> Result<bool, OrchestratorError> {
        let mut waiting = false;
        let mut newly: Vec<String> = Vec::new();
        for id in prepared.closed_ids() {
            let Some(flight) = self.in_flight.get_mut(&id) else {
                continue;
            };
            if flight.cut.is_none() {
                flight.cut = Some(number);
                // No further attempt of a cut contract starts.
                flight.queued = 0;
                for n in flight.cancels.values() {
                    n.notify_one();
                }
                newly.push(id.clone());
            }
            self.live.cutting.insert(id, number);
            waiting = true;
        }
        for id in newly {
            let at_ms = self.now();
            self.trace(TraceEvent::Change {
                at_ms,
                number,
                step: "cut".into(),
                class: None,
                detail: format!(
                    "{id}: its worker was told to stop; the contract closes when the worker has \
                     finished, and what it made is not merged"
                ),
            })
            .await?;
        }
        Ok(waiting)
    }

    /// A result that reached the loop for a contract the user's change cut:
    /// nothing of it is verified or merged, the attempt's slot and holds go
    /// back, and the contract waits, still dispatched, for the change to
    /// close it. Returns the flight to the map while workers still run.
    pub(super) async fn finish_cut_attempt(
        &mut self,
        contract: OpenContract,
        mut flight: InFlight,
    ) -> Result<(), OrchestratorError> {
        let id = contract.contract.clone();
        flight.running = flight.running.saturating_sub(1);
        if flight.running > 0 {
            self.in_flight.insert(id, flight);
            return Ok(());
        }
        self.return_holds(&mut flight);
        self.end_unaccepted_processes(&id, &mut flight, &[]).await?;
        if let Some(note) = flight.restart.take() {
            self.restart_from_tip(&id, &flight, note).await?;
        }
        let at_ms = self.now();
        self.trace(TraceEvent::Change {
            at_ms,
            number: flight.cut.unwrap_or(0),
            step: "cut_finished".into(),
            class: None,
            detail: format!("{id}: its worker has finished; its result was dropped"),
        })
        .await?;
        self.save()
    }

    /// The stopped attempts of `id` are given up and the contract starts
    /// again from the branch tip: a fresh worker and worktree, the stopped
    /// attempts' digest and `note` in the brief, none of their edits merged.
    async fn restart_from_tip(
        &mut self,
        id: &str,
        flight: &InFlight,
        note: String,
    ) -> Result<(), OrchestratorError> {
        let inputs: Vec<(PathBuf, Vec<PathBuf>)> = flight
            .attempts
            .iter()
            .map(|a| {
                (
                    self.files.worker_transcript(a.worker.as_str()),
                    a.result
                        .as_ref()
                        .map(|r| r.changed_paths.clone())
                        .unwrap_or_default(),
                )
            })
            .collect();
        let digest = blocking(move || attempts_digest(&inputs));
        for a in &flight.attempts {
            self.s.workspaces.release(&a.workspace, false).await;
            if let Err(e) = self.retire_session(&a.worker, SessionOutcome::Cancelled) {
                self.notices.insert(format!(
                    "the session of {} could not be marked ended: {e}",
                    a.worker
                ));
            }
        }
        if let Some(c) = self.record.contract_mut(id) {
            c.last_stop = Some(kgraf_secrets::scrub_persist_owned(note));
            c.last_attempt_digest = digest;
            c.workspace = None;
            c.base = None;
            forget_workers(c);
            // A new worker id, so the new attempt opens a transcript of its own
            // and never continues the stopped one.
            c.renewals += 1;
            c.status = ContractStatus::Planned;
            c.retry_at_ms = None;
        }
        if let Some(c) = self.record.contract(id).cloned() {
            let holder = self.holder(&c);
            self.release_leases_if_unused(&holder)?;
        }
        self.live.cutting.remove(id);
        Ok(())
    }

    /// The delta call of a change a person is waiting on: in the interactive
    /// class of the shared rate limiter. A 429 is not slept on here, which
    /// would hold the loop: [`Self::retry_limited_delta`] schedules the one
    /// further attempt for a later step.
    pub(super) async fn interactive_delta_call(
        &self,
        request: &crate::plan::DeltaRequest,
    ) -> Result<crate::plan::DeltaOutput, PlanError> {
        delta_call(&*self.s.decomposer, self.config.live_changes, request, None).await
    }

    /// A delta call refused by a rate limit: when it has not been tried again,
    /// schedule the one further attempt (bounded by the vendor's retry-after
    /// and the route's wait limit, never the workers' backoff) for a later
    /// step and say `true`. A second refusal leaves the change pending.
    pub(super) fn retry_limited_delta(&mut self, number: u32, error: &PlanError) -> bool {
        use kgraf_provider::InteractiveRetry;
        if !self.config.live_changes || self.live.delta_retried.contains(&number) {
            return false;
        }
        let Some(retry_after) = rate_limit_wait(error) else {
            return false;
        };
        if !retry_within_ceiling(retry_after) {
            return false;
        }
        let mut retry = InteractiveRetry::new();
        let Some(wait) = retry.next_attempt(retry_after, RATE_LIMIT_RETRY_CEILING) else {
            return false;
        };
        self.live.delta_retried.insert(number);
        let wait_ms = i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
        self.live
            .delta_retry_at
            .insert(number, self.now().saturating_add(wait_ms));
        true
    }

    /// Whether change `number`'s one further delta attempt is still waiting
    /// out its rate limit.
    pub(super) fn delta_retry_waits(&self, number: u32) -> bool {
        self.live
            .delta_retry_at
            .get(&number)
            .is_some_and(|at| *at > self.now())
    }

    /// Show the card of change `number` once and poll its answer. The loop is
    /// not held: [`CardAnswer::Waiting`] sends the caller back to the loop,
    /// which asks again at its next step.
    pub(super) async fn poll_change_card(
        &mut self,
        change: &RecordedChange,
        prepared: &delta::Prepared,
        users_yes: bool,
    ) -> Result<CardAnswer, OrchestratorError> {
        let desk = self.perms.desk.clone();
        if self.live.card_shown != Some(change.number) {
            self.live.card_shown = Some(change.number);
            desk.show_change(crate::review_desk::ChangeView {
                run: self.run_id(),
                number: change.number,
                class: prepared.class.as_str().to_owned(),
                mode: self.perms.control.mode().as_str().to_owned(),
                change: change.text.clone(),
                ops: prepared.summary(),
                stops_run: false,
            });
            let at_ms = self.now();
            self.trace(TraceEvent::Change {
                at_ms,
                number: change.number,
                step: "asked".into(),
                class: Some(prepared.class.as_str().to_owned()),
                detail: format!(
                    "your permission mode ({}) asks before a {} change applies; the run goes on \
                     meanwhile",
                    self.perms.control.mode().as_str(),
                    prepared.class.as_str()
                ),
            })
            .await?;
        }
        // An answer kept for another change stays kept.
        let kept = take_kept_answer(&mut self.live.card_answer, change.number);
        let taken = match kept {
            Some(a) => Some(a),
            None => desk.take_change_answer(),
        };
        let answer = if let Some(a) = taken {
            Some(if a { CardAnswer::Yes } else { CardAnswer::No })
        } else if !delta::needs_yes(self.perms.control.mode(), prepared.class, users_yes) {
            Some(CardAnswer::Yes)
        } else if self.stop_requested() || self.stopping {
            Some(CardAnswer::Stopped)
        } else if self
            .run_deadline
            .as_ref()
            .is_some_and(|d| d.limit_left_ms(self.now()) == 0)
        {
            Some(CardAnswer::TimeUp)
        } else {
            None
        };
        match answer {
            Some(a) => {
                desk.clear_change();
                self.live.card_shown = None;
                if matches!(a, CardAnswer::Yes) {
                    self.live.approved.insert(change.number);
                }
                Ok(a)
            }
            None => Ok(CardAnswer::Waiting),
        }
    }

    /// The loop reached the end of the run's work while attached: it waits
    /// for the next change instead of ending. Said once.
    pub(super) async fn enter_idle(&mut self, status: RunStatus) -> Result<(), OrchestratorError> {
        if self.live.idle {
            return Ok(());
        }
        self.live.idle = true;
        self.record.status = status;
        self.save()?;
        let at_ms = self.now();
        self.trace(TraceEvent::Notice {
            at_ms,
            contract: String::new(),
            worker: String::new(),
            detail: "the run's work is complete; the session stays open for changes until it is \
                     closed"
                .to_owned(),
        })
        .await
    }

    /// New work reopened an idle run.
    pub(super) fn leave_idle(&mut self) {
        self.live.idle = false;
    }
}

/// A change's delta call: with live changes on, in the interactive class of
/// the shared rate limiter; off, the call as it always was. With `tap`, the
/// call streams its added contracts to it.
pub(super) async fn delta_call(
    decomposer: &dyn crate::plan::Decomposer,
    live_changes: bool,
    request: &crate::plan::DeltaRequest,
    tap: Option<&crate::plan_tap::PlanTap>,
) -> Result<crate::plan::DeltaOutput, PlanError> {
    use kgraf_provider::{Priority, within_priority};
    let call = async {
        match tap {
            Some(tap) => decomposer.replan_delta_streaming(request, tap).await,
            None => decomposer.replan_delta(request).await,
        }
    };
    // Live changes off: no class, no retry.
    if !live_changes {
        return call.await;
    }
    within_priority(Priority::Interactive, call).await
}

/// Take the answer kept for change `number`, and leave one kept for another
/// change where it is.
fn take_kept_answer(kept: &mut Option<(u32, bool)>, number: u32) -> Option<bool> {
    match *kept {
        Some((n, a)) if n == number => {
            *kept = None;
            Some(a)
        }
        _ => None,
    }
}

/// The cut contracts to give back to the queue: those whose change ended and
/// whose worker has finished (`running` says a flight still holds the
/// contract). A cut whose worker still runs stays recorded, so the contract
/// stays out of dispatch and is returned at the step after the worker ends.
fn released_cuts(
    cutting: &BTreeMap<String, u32>,
    open: &BTreeSet<u32>,
    running: impl Fn(&str) -> bool,
) -> Vec<String> {
    cutting
        .iter()
        .filter(|(id, n)| !open.contains(n) && !running(id))
        .map(|(id, _)| id.clone())
        .collect()
}

/// The longest the one further attempt of a person's call waits when the vendor
/// named no retry-after.
const RATE_LIMIT_RETRY_CEILING: Duration = Duration::from_secs(10);

/// Whether the one further attempt can honor the vendor's retry-after within
/// the ceiling. A retry-after past it would make the attempt early, against
/// the vendor's word, and be refused again: the change is left pending at
/// once instead, and said.
fn retry_within_ceiling(retry_after: Option<Duration>) -> bool {
    retry_after.is_none_or(|r| r <= RATE_LIMIT_RETRY_CEILING)
}

/// Why a rate-limited change is left pending, for the user: the vendor's
/// wait when it named one, and that nothing retries it. `retried`: the one
/// further attempt was made and limited too.
pub(super) fn limited_pending_reason(retry_after: Option<Duration>, retried: bool) -> String {
    let wait = match retry_after {
        Some(w) => format!("the vendor asked to wait {:.1} s", w.as_secs_f64()),
        None => "the vendor named no wait".to_owned(),
    };
    let why = if retried {
        format!("its planner call was rate limited again after the one further attempt ({wait})")
    } else {
        format!(
            "its planner call was rate limited and {wait}, longer than the {} s kGraf waits \
             for a call you are waiting on, so no further attempt was made",
            RATE_LIMIT_RETRY_CEILING.as_secs()
        )
    };
    format!("{why}; the change stays pending until you send it again")
}

/// The wait of a rate-limited planner call, if `error` is one: the vendor's
/// retry-after when it named one.
pub(super) fn rate_limit_wait(error: &PlanError) -> Option<Option<Duration>> {
    use kgraf_provider::ProviderError;
    match error {
        PlanError::Attributed { error, .. } => rate_limit_wait(error),
        PlanError::Provider(ProviderError::Http {
            status: 429,
            retry_after_ms,
            ..
        }) => Some(retry_after_ms.map(Duration::from_millis)),
        PlanError::Provider(ProviderError::RateLimited { .. }) => Some(None),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pending_reason_names_the_wait_and_what_the_user_does() {
        let past = limited_pending_reason(Some(Duration::from_millis(60_000)), false);
        assert!(past.contains("wait 60.0 s"), "{past}");
        assert!(past.contains("longer than the 10 s"), "{past}");
        assert!(
            past.ends_with("stays pending until you send it again"),
            "{past}"
        );
        let again = limited_pending_reason(Some(Duration::from_secs(2)), true);
        assert!(
            again.contains("again after the one further attempt"),
            "{again}"
        );
        assert!(again.contains("wait 2.0 s"), "{again}");
        assert!(limited_pending_reason(None, true).contains("named no wait"));
    }

    #[test]
    fn a_retry_after_past_the_ceiling_gets_no_early_attempt() {
        assert!(retry_within_ceiling(None));
        assert!(retry_within_ceiling(Some(Duration::from_secs(2))));
        assert!(retry_within_ceiling(Some(RATE_LIMIT_RETRY_CEILING)));
        assert!(!retry_within_ceiling(Some(
            RATE_LIMIT_RETRY_CEILING + Duration::from_millis(1)
        )));
    }

    #[test]
    fn an_answer_kept_for_another_change_is_not_taken() {
        let mut kept = Some((2u32, true));
        assert_eq!(take_kept_answer(&mut kept, 3), None);
        assert_eq!(kept, Some((2, true)), "change 2's answer is still kept");
        assert_eq!(take_kept_answer(&mut kept, 2), Some(true));
        assert_eq!(kept, None);
    }

    #[test]
    fn a_cut_whose_change_ended_is_kept_until_its_worker_has_finished() {
        let cutting = BTreeMap::from([("a".to_owned(), 3u32), ("b".to_owned(), 4u32)]);
        let open = BTreeSet::from([4u32]);
        // Change 3 ended while a's worker still runs: nothing is released.
        assert!(released_cuts(&cutting, &open, |id| id == "a").is_empty());
        // The worker has ended: a goes back to the queue; b's change is open.
        assert_eq!(released_cuts(&cutting, &open, |_| false), vec!["a"]);
    }
}
