//! What a streamed planner call shares, whether it is the run's first plan
//! (`plan_stream_hooks.rs`, decision 0100 section 6) or a change's delta
//! (`delta_stream_hooks.rs`, section 3 rule 7): the loop that reads the
//! call's tap while the call runs, the early dispatch of one contract, its
//! cut, and the planner route's cut rate.
//!
//! ```text
//!   call (streams) --tap--> TapEvent --on_tap--> plan or delta handler
//!     ^  read on while a handler waits, so a slow dispatch is not
//!     |  counted in the call's measured latency
//!   dispatch_early: open set + try_dispatch; a failure is undone whole and
//!                   closed as superseded, as a cut is
//!   cut_started: worker stopped, worktree, slot, holds and leases released,
//!                closed as superseded (a later copy takes a new worker id),
//!                what it used recorded, counted against the route
//! ```

use super::*;
use crate::plan_tap::TapEvent;
use crate::stream_start::CutRate;
use tokio::sync::mpsc::UnboundedReceiver;

/// The streamed call a tap reads, and its state.
pub(super) enum TapCall {
    Plan(super::plan_stream_hooks::CallState),
    Delta(super::delta_stream_hooks::DeltaCallState),
}

impl TapCall {
    /// No contract starts early in this call any more.
    fn give_up(&mut self) {
        match self {
            Self::Plan(s) => s.done = true,
            Self::Delta(s) => s.done = true,
        }
    }
}

/// How an early dispatch ended.
pub(super) enum EarlyDispatch {
    /// The worker is out.
    Started,
    /// The dispatch did not happen (a lease held elsewhere, a route not
    /// ready): the contract is out of the open set again, and the plan or
    /// the change dispatches it as any other. Its status then, said.
    NotStarted(String),
}

impl RunLoop {
    /// The graph meta key of the planner route's cut rate. A plan's cuts and
    /// a delta's count together: both are the route's streamed answers.
    pub(super) fn rate_key(&self) -> String {
        format!("plan_stream/{}", self.s.decomposer.cost_basis().model)
    }

    pub(super) fn route_rate(&self) -> Result<CutRate, OrchestratorError> {
        self.meta_json(&self.rate_key())
    }

    pub(super) fn count_rate(&self, started: u32, cut: u32) -> Result<(), OrchestratorError> {
        let key = self.rate_key();
        let mut rate: CutRate = self.meta_json(&key)?;
        rate.started += started;
        rate.cut += cut;
        self.set_meta_json(&key, &rate)
    }

    /// Take back a start counted before a dispatch that did not happen.
    pub(super) fn uncount_start(&self) -> Result<(), OrchestratorError> {
        let key = self.rate_key();
        let mut rate: CutRate = self.meta_json(&key)?;
        rate.started = rate.started.saturating_sub(1);
        self.set_meta_json(&key, &rate)
    }

    pub(super) async fn trace_stream(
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

    /// [`Self::trace_stream`] for a notice the run goes on without: a failed
    /// write goes to the diagnostics file, and the caller's work goes on.
    pub(super) async fn trace_stream_soft(&mut self, contract: &str, detail: String) {
        if let Err(e) = self.trace_stream(contract, detail).await {
            kgraf_diag::record(kgraf_diag::DiagEvent::error(
                "KG-0499",
                "kgraf-orchestrator",
                format!("a plan streaming notice could not be written to the trace: {e}"),
            ));
        }
    }

    /// Run `call` to its end while its tap's events are handled. `None`: the
    /// stop cut the call. A handler's failure costs the early start, never
    /// the call: the call goes on and is settled like any other.
    pub(super) async fn read_tapped<T>(
        &mut self,
        call: impl std::future::Future<Output = T>,
        mut rx: UnboundedReceiver<TapEvent>,
        stop: &kgraf_tools::CancellationToken,
        state: &mut TapCall,
    ) -> Option<T> {
        tokio::pin!(call);
        // The call's answer when it ended while an event was being handled;
        // the events it queued are still handled first.
        let mut finished: Option<T> = None;
        loop {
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
                let handling = self.on_tap(event, state);
                tokio::pin!(handling);
                loop {
                    tokio::select! {
                        biased;
                        r = &mut handling => break r,
                        result = &mut call, if finished.is_none() => finished = Some(result),
                    }
                }
            };
            if let Err(e) = handled {
                state.give_up();
                self.notices
                    .insert(kgraf_secrets::scrub_persist_owned(format!(
                        "plan streaming: no contract starts early: {e}"
                    )));
            }
        }
    }

    async fn on_tap(
        &mut self,
        event: TapEvent,
        state: &mut TapCall,
    ) -> Result<(), OrchestratorError> {
        match state {
            TapCall::Plan(s) => self.on_tap_event(event, s).await,
            TapCall::Delta(s) => self.on_delta_tap_event(event, s).await,
        }
    }

    /// Put `contract` in the open set and dispatch it now. A dispatch that
    /// fails is undone whole: its workers stopped, worktrees, slot and holds
    /// released, then its leases, and the contract closed as superseded so a
    /// later copy takes a new worker id. A dispatch that does not happen
    /// takes the contract out of the open set again.
    pub(super) async fn dispatch_early(
        &mut self,
        contract: OpenContract,
    ) -> Result<EarlyDispatch, OrchestratorError> {
        let id = contract.contract.clone();
        self.record.open_contracts.push(contract);
        // The contract is in the record for `try_dispatch` to read.
        if let Err(e) = self.try_dispatch(&id).await {
            match self.cancel_contract_worker(&id, None).await {
                Ok(Some(contract)) => {
                    // Every attempt id the dispatch could have used is marked
                    // cut, so the finish of a worker that did spawn is
                    // dropped. The closure is always written with the marks,
                    // also when the failure came before any worker: it gives
                    // the next copy under this id new worker ids. Without it
                    // that copy takes a marked id, its finish is dropped, and
                    // the run waits for it for good.
                    self.mark_cut_workers(&contract);
                    self.close_cut(&contract);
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
        if self.in_flight.contains_key(&id) {
            return Ok(EarlyDispatch::Started);
        }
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
        Ok(EarlyDispatch::NotStarted(status))
    }

    /// Mark a cut contract's workers, whose finish message may still be
    /// queued for the loop. Their transcripts are kept: the contract later
    /// dispatched under the same id takes new worker ids
    /// ([`Self::renew_if_cut`]), so no worker continues a cut one's
    /// conversation, and the record of the paid work stays readable.
    pub(super) fn mark_cut_workers(&mut self, contract: &OpenContract) {
        let mut ids: Vec<AgentId> = contract.workers.clone();
        for attempt in 0..contract.attempts.max(1) as usize {
            ids.push(self.worker_id(contract, attempt));
        }
        for id in ids {
            self.plan_stream.cut_workers.insert(id.as_str().to_owned());
        }
    }

    /// Record a cut contract as closed, superseded: the closure is what
    /// renews the worker id of a later contract under the same id.
    pub(super) fn close_cut(&mut self, contract: &OpenContract) {
        let closed = crate::coordination::ClosedContract::of(
            contract,
            crate::coordination::Closure::Superseded,
        );
        self.record.coordination.closed.push(closed);
        self.record.coordination.waits.remove(&contract.contract);
    }

    /// Cut the started contract `id`: its worker stopped, its worktree, slot,
    /// holds and leases released, what it used recorded, and, when
    /// `counted`, the cut counted against the route. `held` is its finished
    /// flight when a merge hold kept it. Saved. `None`: no such contract.
    pub(super) async fn cut_started(
        &mut self,
        id: &str,
        why: &str,
        counted: bool,
        held: Option<InFlight>,
    ) -> Result<Option<OpenContract>, OrchestratorError> {
        let Some(contract) = self.cancel_contract_worker(id, held).await? else {
            return Ok(None);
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
        self.trace_stream(id, detail).await?;
        Ok(Some(contract))
    }
}
