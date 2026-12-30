//! Streamed delta dispatch, seen from the run (decision 0100, section 3, rule
//! 7): while a change's `replan_delta` call streams, an added contract whose
//! object has parsed starts at once, under the gates of a first plan's early
//! start (`plan_stream_hooks.rs`), on the same tap, dispatch and cut
//! (`stream_early.rs`).
//!
//! ```text
//!   delta call (streams) --- an `add` closes --> delta call gate, contract gate,
//!        |                                        the plan's intake rules
//!        |                                          |unmet: reason traced
//!        |                                          v met
//!        |                  the change saves it (streamed), then it is opened
//!        |                  and dispatched; one per change, across a restart
//!        v whole answer
//!   answered --the answer adds it unchanged--> kept: the change applies with
//!        |                                     the live contract as its add
//!        |no (changed, dropped)
//!        v
//!   cut, counted; its id in stream_cut: an add under it is a fresh contract
//!   whose worker takes a new id
//!
//!   no answer (stop, close, call failed), refused, pending, user's no,
//!   a restart before it applied --> cut (counted only when the planner's
//!   answer or its rules caused it)
//! ```
//!
//! A started contract may run and verify while its change waits (a card, a
//! cut worker ending), but its merge waits until the change is applied: its
//! finished flight is held, and released into `finalize` once the change
//! applies, or cut with the contract.

use super::stream_early::{EarlyDispatch, TapCall};
use super::*;
use crate::delta::{self, ChangeSource, RecordedChange};
use crate::plan_tap::{PlanTap, TapEvent};
use crate::stream_start::{self, ContractFacts, DeltaCallFacts};

/// Loop state of the contracts started while a change's delta streamed.
#[derive(Default)]
pub(super) struct DeltaStreamRuntime {
    /// Changes whose early start this process made. A streamed contract of
    /// any other change was left by a stopped process.
    started_here: BTreeSet<u32>,
    /// A started contract's finished flight, by contract, held until its
    /// change applies.
    held: BTreeMap<String, (OpenContract, InFlight)>,
}

/// One delta call's streaming state.
pub(super) struct DeltaCallState {
    /// A contract was started, or the call gave up on starting one.
    pub(super) done: bool,
    index: usize,
    number: u32,
    started_at: std::time::Instant,
    predicted_ms: u64,
    prediction_source: String,
    /// Files written by the open contracts and the adds parsed so far.
    taken_writes: Vec<String>,
}

impl RunLoop {
    /// Whether change `i`'s delta call streams, its unmet conditions traced
    /// when plan streaming is on.
    async fn delta_streams(&mut self, i: usize) -> Result<bool, OrchestratorError> {
        let Some(change) = self.record.changes.get(i) else {
            return Ok(false);
        };
        let users_yes =
            change.source.is_users_yes() && !crate::direct_change::is_reconciliation(&change.text);
        // The change's class is known only from its whole answer, after the
        // start: the gate holds when the mode asks for any class, so no
        // worker spends before a yes the answer may yet need.
        let mode = self.perms.control.mode();
        let add_asks = delta::DeltaClass::ALL
            .iter()
            .any(|class| delta::needs_yes(mode, *class, users_yes));
        let mut facts = DeltaCallFacts {
            enabled: self.config.plan_streaming,
            rate: stream_start::CutRate::default(),
            route: self.config.plan_stream_route.clone(),
            route_recorded: self.config.plan_stream_route_recorded,
            plan_accepted: self.record.planned && change.source != ChangeSource::PlanReview,
            add_asks,
            started_before: change.stream_started,
        };
        let number = change.number;
        // The route's stored cut rate is read only when it is the last fact
        // left to decide, as for a plan.
        if stream_start::delta_call_gate(&facts).is_ok() {
            facts.rate = self.route_rate()?;
        }
        match stream_start::delta_call_gate(&facts) {
            Ok(()) => Ok(true),
            Err(reasons) => {
                // Not fatal: with streaming on, every change whose gate fails
                // writes this notice, and its failed write must not fail a
                // change that then makes the plain call.
                if facts.enabled {
                    self.trace_stream_soft(
                        "",
                        format!("not used for change {number}: {}", reasons.join("; ")),
                    )
                    .await;
                }
                Ok(false)
            }
        }
    }

    /// Change `i`'s delta call, streamed when its gate allows it. `None`:
    /// the call does not stream, and the caller makes it as before.
    /// `Some(None)`: the stop or the session's close cut it.
    pub(super) async fn ask_delta_streamed(
        &mut self,
        i: usize,
        request: &crate::plan::DeltaRequest,
        close: Option<&kgraf_tools::CancellationToken>,
    ) -> Result<Option<Option<Result<crate::plan::DeltaOutput, PlanError>>>, OrchestratorError>
    {
        if !self.delta_streams(i).await? {
            return Ok(None);
        }
        let Some(number) = self.record.changes.get(i).map(|c| c.number) else {
            return Ok(None);
        };
        let stop = self.stop_token.clone();
        let decomposer = self.s.decomposer.clone();
        let live = self.config.live_changes;
        let (tap, rx) = PlanTap::channel_for("add");
        let probe = stop.clone();
        let call = kgraf_provider::within_stop_scope(move || probe.is_cancelled(), async {
            let call = super::live_changes::delta_call(&*decomposer, live, request, Some(&tap));
            match close {
                Some(close) => super::planner_tasks::cut_by_stop(close, call).await,
                None => Some(call.await),
            }
        });
        let cap = request.cap;
        let (predicted_ms, prediction_source) = self
            .planner_call_speed(delta::DELTA_KIND, |local| {
                stream_start::delta_default_ms(local, cap)
            });
        let taken_writes = self
            .record
            .open_contracts
            .iter()
            .flat_map(|c| c.writes.iter().map(|w| w.path.clone()))
            .collect();
        let mut state = TapCall::Delta(DeltaCallState {
            done: false,
            index: i,
            number,
            started_at: std::time::Instant::now(),
            predicted_ms,
            prediction_source,
            taken_writes,
        });
        let out = self.read_tapped(call, rx, &stop, &mut state).await;
        Ok(Some(out.flatten()))
    }

    pub(super) async fn on_delta_tap_event(
        &mut self,
        event: TapEvent,
        state: &mut DeltaCallState,
    ) -> Result<(), OrchestratorError> {
        let number = state.number;
        let raw = match event {
            TapEvent::Stopped(why) => {
                if !state.done {
                    state.done = true;
                    self.trace_stream(
                        "",
                        format!("no contract of change {number} starts early: {why}"),
                    )
                    .await?;
                }
                return Ok(());
            }
            TapEvent::Contract(raw) => raw,
        };
        // The contract as the change will add it, so "unchanged" means the
        // same fields.
        let spec = match crate::delta_stream::added_form(raw, number, self.config.own_checks) {
            Ok(spec) => spec,
            Err(e) => {
                state.done = true;
                return self
                    .trace_stream(
                        "",
                        format!("no contract of change {number} starts early: {e}"),
                    )
                    .await;
            }
        };
        let earlier = state.taken_writes.clone();
        state
            .taken_writes
            .extend(spec.writes.iter().map(|w| w.path.clone()));
        if state.done {
            return Ok(());
        }
        let (items, agents) = self.s.admission.gate().in_flight();
        let limits = self.s.admission.gate().limits();
        // A delta's adds are not pre-split (section 3, rule 6), so the
        // sizer's projection is not read.
        let facts = ContractFacts {
            spec: &spec,
            earlier_writes: earlier,
            projects_split: false,
            slot_free: items < limits.max_work_items() && agents < limits.max_live_agents(),
            predicted_call_ms: state.predicted_ms,
            elapsed_ms: u64::try_from(state.started_at.elapsed().as_millis()).unwrap_or(u64::MAX),
            prediction_source: state.prediction_source.clone(),
        };
        let mut unmet = stream_start::contract_gate(&facts)
            .err()
            .unwrap_or_default();
        if delta::snapshot(&self.record).contains_key(&spec.id)
            || self.record.plan_specs.contains_key(&spec.id)
        {
            unmet.push(format!("the id {} is already taken in this run", spec.id));
        }
        if unmet.is_empty() {
            // The rules a plan meets at intake apply to this contract before
            // a worker starts on it.
            if let Err(e) = self.intake_rules(std::slice::from_ref(&spec)) {
                unmet.push(format!("the plan's rules refuse it ({e})"));
            }
        }
        if !unmet.is_empty() {
            return self
                .trace_stream(
                    &spec.id,
                    format!(
                        "contract {} does not start early: {}",
                        spec.id,
                        unmet.join("; ")
                    ),
                )
                .await;
        }
        state.done = true;
        self.start_delta_streamed(state.index, spec).await
    }

    /// Open `spec` for change `i` and dispatch it now. The change saves it
    /// first, so a process killed during the dispatch leaves a contract its
    /// resume finds and cuts. A dispatch that does not happen is undone; the
    /// change then adds the contract as any other.
    async fn start_delta_streamed(
        &mut self,
        i: usize,
        spec: ContractSpec,
    ) -> Result<(), OrchestratorError> {
        let Some(number) = self.record.changes.get(i).map(|c| c.number) else {
            return Ok(());
        };
        let id = spec.id.clone();
        // The start is counted before the change saves it: a process killed
        // after that save cuts the leftover and counts the cut, which then
        // always has its start. A dispatch that does not happen takes the
        // count back.
        self.count_rate(1, 0)?;
        if let Some(c) = self.record.changes.get_mut(i) {
            c.streamed = Some(spec.clone());
            c.stream_started = true;
        }
        self.save()?;
        self.delta_rt.stream.started_here.insert(number);
        let contract = delta::open_of(&spec, &self.run_id(), self.config.own_checks);
        let dispatched = self.dispatch_early(contract).await;
        if !matches!(dispatched, Ok(EarlyDispatch::Started)) {
            // Undone: the change holds no live contract. A failed dispatch
            // was closed as superseded with its worker ids marked cut
            // (`dispatch_early`); that closure is the change's own cut, so
            // the change's copy takes a new worker id.
            let closed =
                self.record.coordination.closed.iter().any(|c| {
                    c.contract == id && c.closure == crate::coordination::Closure::Superseded
                });
            if let Some(c) = self.record.changes.get_mut(i) {
                c.streamed = None;
                if closed && !c.stream_cut.contains(&id) {
                    c.stream_cut.push(id.clone());
                }
            }
            self.uncount_start()?;
            self.save()?;
        }
        match dispatched? {
            EarlyDispatch::NotStarted(status) => {
                self.trace_stream(
                    &id,
                    format!(
                        "contract {id} did not dispatch early ({status}); change {number} adds \
                         it as any other"
                    ),
                )
                .await
            }
            EarlyDispatch::Started => {
                self.trace_stream(
                    &id,
                    format!(
                        "contract {id} started while change {number}'s delta streams; it merges \
                         only after the whole change is applied"
                    ),
                )
                .await
            }
        }
    }

    /// Cut change `i`'s live started contract, if it has one: stopped,
    /// released, closed as superseded, and its id kept as the change's own
    /// cut. `counted`: the planner's answer or its rules caused the cut.
    pub(super) async fn cut_delta_streamed(
        &mut self,
        i: usize,
        why: &str,
        counted: bool,
    ) -> Result<(), OrchestratorError> {
        let Some(spec) = self.record.changes.get_mut(i).and_then(|c| {
            let spec = c.streamed.take()?;
            if !c.stream_cut.contains(&spec.id) {
                c.stream_cut.push(spec.id.clone());
            }
            Some(spec)
        }) else {
            return Ok(());
        };
        let held = self.delta_rt.stream.held.remove(&spec.id).map(|(_, f)| f);
        if self
            .cut_started(&spec.id, why, counted, held)
            .await?
            .is_none()
        {
            // Not in the record: a process killed between the change's save
            // and the contract's left it out, though its worker may have
            // started. It is closed as superseded all the same, so a later
            // contract under its id never takes that worker's id.
            let contract = delta::open_of(&spec, &self.run_id(), self.config.own_checks);
            self.close_cut(&contract);
            self.save()?;
        }
        Ok(())
    }

    /// Move change `i` to `state`, a state in which it is not applied
    /// (pending or refused): its started contract is cut first, so no live
    /// contract outlives the change that would have kept it. Every move to
    /// such a state goes through here; [`Self::cut_streams_of_unapplied`] is
    /// the backstop for one that does not. `counted`: the planner's answer or
    /// its rules caused it. Not saved: the caller saves with the state.
    pub(super) async fn leave_unapplied(
        &mut self,
        i: usize,
        state: delta::ChangeState,
        counted: bool,
    ) -> Result<(), OrchestratorError> {
        let why = match &state {
            delta::ChangeState::Pending { .. } => "the change is pending",
            delta::ChangeState::Refused { .. } => "the change was refused",
            _ => "the change was not applied",
        };
        self.cut_delta_streamed(i, why, counted).await?;
        self.change_state(i, state);
        Ok(())
    }

    /// The backstop of [`Self::leave_unapplied`], read at the start of each
    /// pass over the changes (and so on a resume): a change that is neither
    /// open nor applied keeps no started contract. Such a contract would run
    /// on, and its merge would wait for an apply that never comes. Not
    /// counted: the cause is not known here.
    pub(super) async fn cut_streams_of_unapplied(&mut self) -> Result<(), OrchestratorError> {
        let left: Vec<usize> = self
            .record
            .changes
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.streamed.is_some() && !c.state.is_open() && c.state != delta::ChangeState::Applied
            })
            .map(|(i, _)| i)
            .collect();
        for i in left {
            self.cut_delta_streamed(i, "its change ended without being applied", false)
                .await?;
        }
        Ok(())
    }

    /// A contract change `i` started in a process that has stopped: the
    /// stream's memory of it is gone, so it is cut before the change goes
    /// on, as a first plan's leftover is. Counted, as a cut like any other.
    pub(super) async fn cut_leftover_delta_stream(
        &mut self,
        i: usize,
    ) -> Result<(), OrchestratorError> {
        let Some(c) = self.record.changes.get(i) else {
            return Ok(());
        };
        if c.streamed.is_none() || self.delta_rt.stream.started_here.contains(&c.number) {
            return Ok(());
        }
        let number = c.number;
        // A re-ask that the contract itself caused was saved with the words
        // that it runs; it is cut here, so those words go, and the cut is not
        // counted, as on the paths that cut it in the same process.
        let reasked = c.stream_reasked;
        self.cut_delta_streamed(
            i,
            &format!("it was started before the restart, while change {number}'s delta streamed"),
            !reasked,
        )
        .await?;
        if reasked && let Some(c) = self.record.changes.get_mut(i) {
            if let Some(r) = c.refusal.as_deref() {
                c.refusal = Some(crate::delta_stream::without_keep_note(r).to_owned());
            }
            self.save()?;
        }
        Ok(())
    }

    /// The whole answer against change `i`'s started contract: the position
    /// in `adds` of the add that holds it unchanged, else it is cut and
    /// counted.
    pub(super) async fn reconcile_delta_stream(
        &mut self,
        i: usize,
        adds: &[ContractSpec],
    ) -> Result<Option<usize>, OrchestratorError> {
        let Some(change) = self.record.changes.get(i) else {
            return Ok(None);
        };
        let Some(started) = change.streamed.clone() else {
            return Ok(None);
        };
        let number = change.number;
        let own_checks = self.config.own_checks;
        if let Some(k) = crate::delta_stream::streamed_index(&started, adds, number, own_checks) {
            return Ok(Some(k));
        }
        let why = if crate::delta_stream::adds_same_id(&started, adds, number) {
            "the change's answer changed it"
        } else {
            "the change's answer no longer has it"
        };
        // Counted, unless a re-ask that the contract itself caused led to it.
        let counted = !change.stream_reasked;
        self.cut_delta_streamed(i, why, counted).await?;
        Ok(None)
    }

    /// Chain collapse over a change's adds, the started one left out: it is
    /// never absorbed, and its successors collapse among themselves with it
    /// as external. Records name the adds as change `number` will (`d<n>.`,
    /// `delta::prepare` rule 1).
    pub(super) async fn collapse_adds(
        &mut self,
        mut adds: Vec<ContractSpec>,
        streamed: Option<usize>,
        known: &BTreeSet<String>,
        number: u32,
    ) -> Result<Vec<ContractSpec>, OrchestratorError> {
        let prefix = crate::delta::change_prefix(number);
        let Some(k) = streamed.filter(|k| *k < adds.len()) else {
            return self.collapse_chains_with(adds, known, &prefix).await;
        };
        let head = adds.remove(k);
        let mut external = known.clone();
        external.insert(head.id.clone());
        let mut out = self.collapse_chains_with(adds, &external, &prefix).await?;
        // Back at its place in the answer: the adds' order is the planned
        // dispatch order when the user has pinned none, as on the off path.
        out.insert(k.min(out.len()), head);
        Ok(out)
    }

    /// Hook before `finalize_ordinary`: a contract started while its change's
    /// delta streamed merges only once the change is applied. `None`: held.
    pub(super) async fn hold_merge_for_delta(
        &mut self,
        contract: OpenContract,
        mut flight: InFlight,
    ) -> Result<Option<(OpenContract, InFlight)>, OrchestratorError> {
        let Some(number) = waiting_change(&self.record.changes, &contract.contract) else {
            return Ok(Some((contract, flight)));
        };
        // The worker has ended, so the flight runs nothing while it waits:
        // its slot goes back now, and other contracts may start. The merge
        // path and a cut need no slot (`return_holds` and the flight's drop
        // both find none and do nothing).
        if let Some(a) = flight.admitted.take() {
            self.s.admission.gate().release(a);
        }
        let id = contract.contract.clone();
        self.delta_rt
            .stream
            .held
            .insert(id.clone(), (contract, flight));
        self.trace_stream(
            &id,
            format!("contract {id} finished; its merge waits until change {number} is applied"),
        )
        .await?;
        Ok(None)
    }

    /// After change `i` applied: its started contract is the plan's now. A
    /// finished flight held for it goes on to `finalize`.
    pub(super) async fn release_delta_hold(&mut self, id: &str) -> Result<(), OrchestratorError> {
        let Some((contract, flight)) = self.delta_rt.stream.held.remove(id) else {
            return Ok(());
        };
        self.trace_stream(id, format!("contract {id} merges"))
            .await?;
        self.finalize(contract, flight).await
    }

    /// A stopping run leaves no contract started for a change that did not
    /// apply: each is cut, not counted (a stop says nothing of the route),
    /// and a held flight goes with it.
    pub(super) async fn stop_delta_streams(&mut self) -> Result<(), OrchestratorError> {
        self.end_delta_streams("the run was stopped before the change applied")
            .await
    }

    /// [`Self::stop_delta_streams`] for a closed session: no change applies
    /// after a close, so none keeps a started contract.
    pub(super) async fn close_delta_streams(&mut self) -> Result<(), OrchestratorError> {
        self.end_delta_streams("the session was closed before the change applied")
            .await
    }

    async fn end_delta_streams(&mut self, why: &str) -> Result<(), OrchestratorError> {
        let open: Vec<usize> = self
            .record
            .changes
            .iter()
            .enumerate()
            .filter(|(_, c)| c.streamed.is_some())
            .map(|(i, _)| i)
            .collect();
        for i in open {
            self.cut_delta_streamed(i, why, false).await?;
        }
        Ok(())
    }
}

/// The change whose started contract `id` is, while that change is not
/// applied: its merge waits.
fn waiting_change(changes: &[RecordedChange], id: &str) -> Option<u32> {
    changes
        .iter()
        .find(|c| {
            c.state != delta::ChangeState::Applied
                && c.streamed.as_ref().is_some_and(|s| s.id == id)
        })
        .map(|c| c.number)
}

#[cfg(test)]
mod tests {
    use super::waiting_change;
    use crate::delta::{ChangeSource, ChangeState, RecordedChange};

    /// A started contract's merge waits while its change is not applied, and
    /// only for that contract.
    #[test]
    fn a_started_contract_waits_only_while_its_change_is_not_applied() {
        let spec: crate::plan::ContractSpec = serde_json::from_value(serde_json::json!({
            "id": "d1.b", "instruction": "b", "acceptance": "b", "writes": [{"path": "b"}]
        }))
        .expect("spec");
        let mut c = RecordedChange::received(1, ChangeSource::Change, "b", None, 1, 0);
        c.streamed = Some(spec);
        c.state = ChangeState::Answered;
        assert_eq!(waiting_change(std::slice::from_ref(&c), "d1.b"), Some(1));
        assert_eq!(waiting_change(std::slice::from_ref(&c), "d1.c"), None);
        c.state = ChangeState::Applied;
        assert_eq!(waiting_change(std::slice::from_ref(&c), "d1.b"), None);
    }
}
