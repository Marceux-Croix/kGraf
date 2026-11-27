//! First-plan streaming, seen from the run (decision 0100, section 6): the
//! first independent contract of a fresh plan starts while the plan streams.
//!
//! ```text
//!   decompose call (streams) ----- contract closes --> gate (five conditions)
//!        |                                               |unmet: reason traced
//!        |                                               v met
//!        |                              contract opened and dispatched at once,
//!        |                              one per plan; its leases are taken
//!        v whole answer
//!   plan rules --refused--> re-ask (the started contract keeps running)
//!        |accepted
//!        v
//!   started contract in the plan, every field unchanged? --yes--> kept
//!        |no (changed, merged, dropped)                           |
//!        v                                                        v
//!   cut: worker stopped, worktree and leases released,     plan() carries the live
//!   counted against the route                              contract into the open set
//! ```
//!
//! The run loop does not run during planning, so the started worker's events
//! wait: it can finish and even verify, but nothing merges before the whole
//! plan is accepted and the loop takes them up. A later contract that wants
//! the started contract's files waits on its lease like any other
//! contract. Chain collapse leaves the started contract out; its
//! successors collapse among themselves. A plan the loop never accepts (an
//! error, a plan that cannot be made) cuts it.
//!
//! The route's cut rate (a streamed contract the finished plan changed or
//! dropped) is kept in the graph's meta per planner model; past one in four
//! the route plans as before ([`crate::stream_start`]).

use super::*;
use crate::plan_tap::{PlanTap, TapEvent};
use crate::stream_start::{self, CallFacts, ContractFacts, CutRate};

/// Planner call time to assume before any measured `decompose` call, in
/// milliseconds: a hosted planner, and a local one. The decision's evidence
/// puts a first plan at tens of seconds.
const DEFAULT_HOSTED_CALL_MS: u64 = 25_000;
const DEFAULT_LOCAL_CALL_MS: u64 = 90_000;

/// Why the contract `id` may not finish now, when it is the one started while
/// the plan streamed and the plan is not accepted yet.
pub(super) fn early_finish_refusal(
    planned: bool,
    streamed: Option<&str>,
    id: &str,
) -> Option<String> {
    (!planned && streamed == Some(id)).then(|| {
        format!(
            "contract {id} was started while the plan streamed and cannot finish before the \
             plan is accepted"
        )
    })
}

/// Loop state of the first plan's streamed start.
#[derive(Default)]
pub(super) struct PlanStreamRuntime {
    /// The contract started while the plan streamed, as the planner wrote it
    /// (after the plan's own sanitizing). Cleared when the plan accepts it or
    /// it is cut.
    started: Option<ContractSpec>,
    /// A contract was started for this plan in this process. One start per
    /// plan: a re-ask after a cut starts none, since a plan that changed once
    /// is not one to bet a second worker on. The graph's meta keeps the same
    /// fact for the run, for a process that resumes it.
    started_once: bool,
    /// The workers of contracts cut during this process's planning. A cut
    /// worker's last message can still be queued for the loop; it is dropped
    /// when the loop reads it: it ends no attempt of the plan.
    cut_workers: std::collections::BTreeSet<String>,
    /// Files written by the contracts parsed in the current call.
    parsed_writes: Vec<String>,
}

/// One planner call's streaming state.
struct CallState {
    /// A contract was started, or the call gave up on starting one.
    done: bool,
    started_at: std::time::Instant,
}

impl RunLoop {
    /// The id of the contract started while the plan streamed, when it is
    /// still live.
    pub(super) fn streamed_id(&self) -> Option<&str> {
        self.plan_stream.started.as_ref().map(|s| s.id.as_str())
    }

    fn rate_key(&self) -> String {
        format!("plan_stream/{}", self.s.decomposer.cost_basis().model)
    }

    fn route_rate(&self) -> Result<CutRate, OrchestratorError> {
        self.meta_json(&self.rate_key())
    }

    /// Where the run keeps that its plan started a contract early, so the
    /// rule of one start per plan holds across a restart.
    fn started_key(&self) -> String {
        format!("plan_stream_started/{}", self.run_id())
    }

    fn started_for_run(&self) -> Result<bool, OrchestratorError> {
        self.meta_json(&self.started_key())
    }

    fn count_rate(&self, started: u32, cut: u32) -> Result<(), OrchestratorError> {
        let key = self.rate_key();
        let mut rate: CutRate = self.meta_json(&key)?;
        rate.started += started;
        rate.cut += cut;
        self.set_meta_json(&key, &rate)
    }

    /// Whether this planner call is the run's first plan: not a split, a
    /// re-plan or a plan a change asked for.
    fn is_first_plan(&self, request: &PlanRequest) -> bool {
        request.split_reason.is_none()
            && !self.record.planned
            && self.record.replans == 0
            && self.record.replan_note.is_none()
            && self.record.source_plan.is_none()
            && !self
                .record
                .notes
                .iter()
                .any(|n| n.id.starts_with("plan-change-"))
    }

    /// The planner route's `decompose` time, p50, from its measured calls, else
    /// the default for the route's class; and where it came from.
    fn decompose_speed(&self) -> (u64, String) {
        let model = self.s.decomposer.cost_basis().model;
        let local = self.s.routes.iter().any(|r| r.local && r.model() == model);
        let measured = self
            .s
            .ledger
            .recent_latencies_ms(&model, Some(&["decompose"]), crate::route_speed::WINDOW)
            .unwrap_or_default();
        if measured.len() >= crate::route_speed::MIN_CALLS {
            let n = measured.len();
            return (
                crate::sizing::percentile(measured, 50).unwrap_or(0),
                format!("measured from {n} calls"),
            );
        }
        if local {
            (
                DEFAULT_LOCAL_CALL_MS,
                "default for a local route".to_owned(),
            )
        } else {
            (
                DEFAULT_HOSTED_CALL_MS,
                "default for a hosted route".to_owned(),
            )
        }
    }

    async fn trace_stream(
        &mut self,
        contract: &str,
        detail: String,
    ) -> Result<(), OrchestratorError> {
        let at = self.now();
        self.trace(TraceEvent::Notice {
            at_ms: at,
            contract: contract.to_owned(),
            worker: String::new(),
            detail: kgraf_secrets::scrub_persist_owned(format!("plan streaming: {detail}")),
        })
        .await
    }

    /// The contracts call, streamed when the gate allows it: contracts that
    /// close while the call is out may start. `None`: the stop cut the call.
    /// An error comes only before the request is sent.
    pub(super) async fn ask_decompose(
        &mut self,
        request: &PlanRequest,
    ) -> Result<Option<Result<crate::PlanOutput, PlanError>>, OrchestratorError> {
        let stop = self.stop_token.clone();
        let mut facts = CallFacts {
            enabled: self.config.plan_streaming,
            plan_review: self.perms.control.plan_review(),
            first_plan: self.is_first_plan(request),
            model_tools: request.model_calls.is_some() && !request.model_routes.is_empty(),
            rate: CutRate::default(),
            route: self.config.plan_stream_route.clone(),
            route_recorded: self.config.plan_stream_route_recorded,
        };
        // The route's stored cut rate is read only when it is the last fact
        // left to decide: a call that does not stream reads nothing it did
        // not read before, so a damaged record cannot fail it.
        if stream_start::call_gate(&facts).is_ok() {
            facts.rate = self.route_rate()?;
        }
        if let Err(reasons) = stream_start::call_gate(&facts) {
            // Not applicable (off, or not the first plan) is not a refusal
            // worth a record on every call.
            if facts.enabled && facts.first_plan {
                self.trace_stream(
                    "",
                    format!("not used for this plan: {}", reasons.join("; ")),
                )
                .await?;
            }
            return Ok(super::planner_tasks::cut_by_stop(
                &stop,
                self.s.decomposer.decompose(request),
            )
            .await);
        }
        let decomposer = self.s.decomposer.clone();
        let (tap, mut rx) = PlanTap::channel();
        let probe = stop.clone();
        let call = kgraf_provider::within_stop_scope(
            move || probe.is_cancelled(),
            decomposer.decompose_streaming(request, &tap),
        );
        tokio::pin!(call);
        self.plan_stream.parsed_writes.clear();
        // One contract starts per plan, so a re-ask starts none after a
        // start, even when the plan then cut it; and a resumed run that plans
        // again starts none when the stopped process had started one.
        let started_once = self.plan_stream.started_once || self.started_for_run()?;
        let mut state = CallState {
            done: started_once,
            started_at: std::time::Instant::now(),
        };
        // The call's answer when it ended while an early start was being
        // handled; the events it queued are still handled first.
        let mut finished: Option<Result<crate::PlanOutput, PlanError>> = None;
        let out = loop {
            let event = if finished.is_some() {
                match rx.try_recv() {
                    Ok(event) => event,
                    Err(_) => break finished.take(),
                }
            } else {
                tokio::select! {
                    biased;
                    () = stop.cancelled() => break None,
                    Some(event) = rx.recv() => event,
                    result = &mut call => {
                        finished = Some(result);
                        continue;
                    }
                }
            };
            // The call keeps being read while the event is handled: a
            // dispatch that waits must not stall the stream, or its time
            // would land in the planner call's measured latency.
            let handled = {
                let handling = self.on_tap_event(event, &mut state);
                tokio::pin!(handling);
                loop {
                    tokio::select! {
                        biased;
                        r = &mut handling => break r,
                        result = &mut call, if finished.is_none() => finished = Some(result),
                    }
                }
            };
            // A failure here costs the early start, never the plan: the
            // planner call goes on and is settled like any other.
            if let Err(e) = handled {
                state.done = true;
                self.notices
                    .insert(kgraf_secrets::scrub_persist_owned(format!(
                        "plan streaming: no contract starts early: {e}"
                    )));
            }
        };
        Ok(out)
    }

    async fn on_tap_event(
        &mut self,
        event: TapEvent,
        state: &mut CallState,
    ) -> Result<(), OrchestratorError> {
        let spec = match event {
            TapEvent::Stopped(why) => {
                if !state.done {
                    state.done = true;
                    self.trace_stream("", format!("no contract starts early: {why}"))
                        .await?;
                }
                return Ok(());
            }
            TapEvent::Contract(spec) => spec,
        };
        // The contract as the plan will hold it: sanitized and normalized by
        // the plan's own rules, so "unchanged" means the same bytes.
        let one = match crate::plan::sanitize_plan(vec![spec]) {
            Ok(one) => one,
            Err(e) => {
                state.done = true;
                return self
                    .trace_stream("", format!("no contract starts early: {e}"))
                    .await;
            }
        };
        let (one, _) = crate::plan::normalize_plan(
            one,
            self.s.workspaces.repo_root().as_deref(),
            &self.roster(),
        );
        let Some(spec) = one.into_iter().next() else {
            return Ok(());
        };
        let earlier = self.plan_stream.parsed_writes.clone();
        self.plan_stream
            .parsed_writes
            .extend(spec.writes.iter().map(|w| w.path.clone()));
        if state.done {
            return Ok(());
        }
        let (items, agents) = self.s.admission.gate().in_flight();
        let limits = self.s.admission.gate().limits();
        let (predicted, source) = self.decompose_speed();
        let mut facts = ContractFacts {
            spec: &spec,
            earlier_writes: earlier,
            projects_split: false,
            slot_free: items < limits.max_work_items() && agents < limits.max_live_agents(),
            predicted_call_ms: predicted,
            elapsed_ms: u64::try_from(state.started_at.elapsed().as_millis()).unwrap_or(u64::MAX),
            prediction_source: source,
        };
        if let Err(reasons) = stream_start::contract_gate(&facts) {
            return self
                .trace_stream(
                    &spec.id,
                    format!(
                        "contract {} does not start early: {}",
                        spec.id,
                        reasons.join("; ")
                    ),
                )
                .await;
        }
        // The rules the plan meets at intake apply to this contract before a
        // worker starts on it: a contract the plan would refuse never runs.
        if let Err(e) = self.intake_rules(std::slice::from_ref(&spec)) {
            return self
                .trace_stream(
                    &spec.id,
                    format!(
                        "contract {} does not start early: the plan's rules refuse it ({e})",
                        spec.id
                    ),
                )
                .await;
        }
        let (nodes, split) = self.stream_sizing(&spec).await?;
        facts.projects_split = split;
        if let Err(reasons) = stream_start::contract_gate(&facts) {
            return self
                .trace_stream(
                    &spec.id,
                    format!(
                        "contract {} does not start early: {}",
                        spec.id,
                        reasons.join("; ")
                    ),
                )
                .await;
        }
        state.done = true;
        self.start_streamed(spec, nodes).await
    }

    /// The contract's slices and whether the sizer would split it, as the
    /// plan loop decides it.
    async fn stream_sizing(
        &mut self,
        spec: &ContractSpec,
    ) -> Result<(Vec<NodeId>, bool), OrchestratorError> {
        let from = spec.writes.first().map(|w| w.path.clone());
        let (nodes, mut slice_tokens) = self.resolve_slices(&spec.id, &spec.slices, from).await?;
        if nodes.is_empty() {
            slice_tokens = self.write_file_slices(&spec.writes)?.1;
        }
        let route = self.sizing_route(spec.route.as_deref());
        let base = self.base_tokens(route, &spec.instruction, slice_tokens);
        let projection =
            self.sizer
                .project(route.model(), base, self.config.step_budget, &route.context);
        let fixed = self.base_tokens(route, "", 0);
        let split = !projection.fits()
            && self.config.max_split_depth > 0
            && self.config.max_splits > 0
            && projection.split_can_fit(fixed);
        Ok((nodes, split))
    }

    /// Open `spec` as a contract and dispatch it now. A dispatch that does
    /// not happen (a lease held elsewhere, a route not ready) is undone: the
    /// plan then dispatches the contract as any other.
    async fn start_streamed(
        &mut self,
        spec: ContractSpec,
        nodes: Vec<NodeId>,
    ) -> Result<(), OrchestratorError> {
        let run = self.run_id();
        let id = spec.id.clone();
        let mut contract = crate::plan::contract_from_spec(
            &spec,
            id.clone(),
            &run,
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        contract.slices = nodes;
        contract.slice_names = spec.slices.clone();
        contract.slice_from = spec.writes.first().map(|w| w.path.clone());
        if self.config.own_checks {
            contract.contract_checks = spec.check.iter().cloned().collect();
        }
        if self.record.plan_root.is_none() {
            self.record.plan_root = Some(self.record.run.clone());
        }
        self.record.open_contracts.push(contract);
        // The contract is in the record for `try_dispatch` to read. When the
        // dispatch fails, it is cut like any other started contract: its
        // workers stopped, worktrees, slot and holds released, then its
        // leases, and its workers' ids kept apart from the plan's own copy.
        if let Err(e) = self.try_dispatch(&id).await {
            match self.cancel_contract_worker(&id, None).await {
                Ok(Some(contract)) => {
                    self.mark_cut_workers(&contract);
                    if !contract.workers.is_empty() {
                        self.close_cut(&contract);
                    }
                    if let Err(save) = self.save() {
                        eprintln!(
                            "kgraf-orchestrator: the undo of a failed early dispatch could not \
                             be saved: {save}"
                        );
                    }
                }
                Ok(None) => {}
                Err(undo) => eprintln!(
                    "kgraf-orchestrator: a contract whose early dispatch failed could not be \
                     taken back: {undo}"
                ),
            }
            return Err(e);
        }
        if !self.in_flight.contains_key(&id) {
            let holder = self.record.contract(&id).map(|c| self.holder(c));
            let status = self
                .record
                .contract(&id)
                .map(|c| format!("{:?}", c.status))
                .unwrap_or_default();
            self.record.open_contracts.retain(|c| c.contract != id);
            if let Some(holder) = holder {
                self.release_leases_if_unused(&holder)?;
            }
            self.save()?;
            return self
                .trace_stream(
                    &id,
                    format!(
                        "contract {id} did not dispatch early ({status}); the plan dispatches \
                         it as any other"
                    ),
                )
                .await;
        }
        self.plan_stream.started = Some(spec);
        self.plan_stream.started_once = true;
        self.set_meta_json(&self.started_key(), &true)?;
        self.count_rate(1, 0)?;
        self.save()?;
        self.trace_stream(
            &id,
            format!("contract {id} started while the plan streams; it merges only after the whole plan is accepted"),
        )
        .await
    }

    /// The finished plan against the started contract: kept when the plan
    /// holds it unchanged, else cut and counted. A started contract that
    /// survives stays live; plan() carries it into the open set.
    pub(super) async fn reconcile_streamed(
        &mut self,
        plan: &[ContractSpec],
    ) -> Result<(), OrchestratorError> {
        let Some(started) = self.plan_stream.started.clone() else {
            return Ok(());
        };
        if stream_start::survives(&started, plan) {
            return Ok(());
        }
        let why = match plan.iter().find(|s| s.id == started.id) {
            Some(_) => "the plan changed it",
            None => "the plan no longer has it",
        };
        self.cut_streamed(why).await
    }

    /// Whether `worker` was cut while the plan streamed: its finish message,
    /// still queued for the loop, ends no attempt.
    pub(super) fn is_cut_worker(&self, worker: &str) -> bool {
        self.plan_stream.cut_workers.contains(worker)
    }

    /// Give a contract the plan dispatches a new worker id for each earlier
    /// contract of the same id that was closed as superseded (a cut while the
    /// plan streamed, in this process or before a restart). The cut worker's
    /// id then stays its own: its session row, which reads ended, its ledger
    /// rows and its transcript are never taken for the new worker's, and a
    /// message it left queued cannot be read as the new worker's result. The
    /// count is read from the saved record, so a resume renews as the process
    /// that cut it would have.
    pub(super) fn renew_if_cut(&self, contract: &mut OpenContract) {
        let cuts = self
            .record
            .coordination
            .closed
            .iter()
            .filter(|c| {
                c.contract == contract.contract
                    && c.closure == crate::coordination::Closure::Superseded
            })
            .count();
        contract.renewals += u32::try_from(cuts).unwrap_or(u32::MAX);
    }

    /// Mark a cut contract's workers, whose finish message may still be
    /// queued for the loop. Their transcripts are kept: the contract the plan
    /// dispatches under the same id takes new worker ids
    /// ([`Self::renew_if_cut`]), so no worker continues a cut one's
    /// conversation, and the record of the paid work stays readable.
    fn mark_cut_workers(&mut self, contract: &OpenContract) {
        let mut ids: Vec<AgentId> = contract.workers.clone();
        for attempt in 0..contract.attempts.max(1) as usize {
            ids.push(self.worker_id(contract, attempt));
        }
        for id in ids {
            self.plan_stream.cut_workers.insert(id.as_str().to_owned());
        }
    }

    /// Record a cut contract as closed, superseded by the plan: the closure
    /// is what renews the worker id of the contract the plan dispatches
    /// under the same id.
    fn close_cut(&mut self, contract: &OpenContract) {
        let closed = crate::coordination::ClosedContract::of(
            contract,
            crate::coordination::Closure::Superseded,
        );
        self.record.coordination.closed.push(closed);
        self.record.coordination.waits.remove(&contract.contract);
    }

    /// Stop the started contract: its worker, worktree, slot and leases are
    /// released, what it used is recorded, and the cut is counted against
    /// the route.
    pub(super) async fn cut_streamed(&mut self, why: &str) -> Result<(), OrchestratorError> {
        self.cut_streamed_counting(why, true).await
    }

    /// [`Self::cut_streamed`]; `counted` is false for a cut the planner did
    /// not cause (the user turned plan review on), which says nothing of the
    /// route.
    async fn cut_streamed_counting(
        &mut self,
        why: &str,
        counted: bool,
    ) -> Result<(), OrchestratorError> {
        let Some(started) = self.plan_stream.started.take() else {
            return Ok(());
        };
        let id = started.id;
        let Some(contract) = self.cancel_contract_worker(&id, None).await? else {
            return Ok(());
        };
        self.mark_cut_workers(&contract);
        let rows = self
            .s
            .ledger
            .calls_under_task(contract.task.as_str(), None)
            .unwrap_or_default();
        let (calls, input, output) = (
            rows.len(),
            rows.iter().map(|r| r.usage.total_input()).sum::<u64>(),
            rows.iter().map(|r| r.usage.total_output()).sum::<u64>(),
        );
        self.close_cut(&contract);
        if counted {
            self.count_rate(0, 1)?;
        }
        self.save()?;
        let detail = format!(
            "contract {id} was cut ({why}): {calls} calls, {input} input and {output} output \
             tokens used; its worktree and leases are released"
        );
        self.notices
            .insert(kgraf_secrets::scrub_persist_owned(format!(
                "plan streaming: {detail}"
            )));
        self.trace_stream(&id, detail).await
    }

    /// The live contract to carry into the plan's open set, taken when the
    /// plan is accepted: the started contract, as it stands now. The run keeps
    /// it from here on, so the stream's own state is cleared.
    ///
    /// With plan review on by now (the user turned it on while the plan
    /// streamed), no worker may run before the yes: the contract is cut
    /// instead, not counted against the route, and the plan is reviewed whole.
    pub(super) async fn take_streamed_contract(
        &mut self,
    ) -> Result<Option<OpenContract>, OrchestratorError> {
        if self.plan_stream.started.is_some()
            && self.perms.control.plan_review()
            && !self.small_review_skipped()
        {
            self.cut_streamed_counting("plan review was turned on while the plan streamed", false)
                .await?;
            return Ok(None);
        }
        let Some(started) = self.plan_stream.started.take() else {
            return Ok(None);
        };
        Ok(self.record.contract(&started.id).cloned())
    }

    /// A stop before the plan was accepted leaves no started worker behind.
    /// Not counted: a stop says nothing of the route.
    pub(super) async fn cut_streamed_on_stop(&mut self) -> Result<(), OrchestratorError> {
        self.cut_streamed_counting("the run was stopped before the plan was accepted", false)
            .await
    }

    /// A planning run that ends in an error or without a plan leaves no
    /// started worker behind.
    pub(super) async fn cut_streamed_on_error(&mut self) {
        if let Err(e) = self.cut_streamed("planning ended without a plan").await {
            eprintln!(
                "kgraf-orchestrator: a contract started while the plan streamed could not be \
                 cut: {e}"
            );
        }
    }

    /// Contracts a stopped process left open before any plan was accepted:
    /// a resumed run plans again, so each is cut first and its worktree and
    /// leases released.
    pub(super) async fn cut_leftover_streamed(&mut self) -> Result<(), OrchestratorError> {
        if self.record.planned || self.record.open_contracts.is_empty() {
            return Ok(());
        }
        let ids: Vec<String> = self
            .record
            .open_contracts
            .iter()
            .map(|c| c.contract.clone())
            .collect();
        // The stream's own memory of the contract goes with it.
        self.plan_stream.started = None;
        for id in ids {
            if let Some(contract) = self.cancel_contract_worker(&id, None).await? {
                // No message of it can be queued after a restart; the
                // closure renews the worker id of the plan's own copy.
                self.close_cut(&contract);
                // A cut like any other: the route's rate counts it.
                self.count_rate(0, 1)?;
                self.trace_stream(
                    &id,
                    format!(
                        "contract {id} was started before the restart, while the plan streamed; \
                         it is cut and the plan is made again"
                    ),
                )
                .await?;
            }
        }
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::early_finish_refusal;

    /// The started contract may finish only once the plan is accepted; any
    /// other contract is not held by this rule.
    #[test]
    fn the_started_contract_cannot_finish_before_the_plan_is_accepted() {
        assert!(early_finish_refusal(false, Some("c1"), "c1").is_some());
        assert!(early_finish_refusal(true, Some("c1"), "c1").is_none());
        assert!(early_finish_refusal(false, Some("c1"), "c2").is_none());
        assert!(early_finish_refusal(false, None, "c1").is_none());
    }
}
