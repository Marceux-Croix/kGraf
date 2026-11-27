//! The channel between a streaming planner call and the run: the call's text
//! deltas go through a [`PlanStream`], and each contract it closes is sent to
//! the run while the call is still open. A plan's tap reads `contracts`; a
//! delta's reads `add` ([`PlanTap::channel_for`]).
//!
//! The tap only reports. It never changes the answer the call returns: the
//! whole answer is read and judged as before. A tapped call does go over the
//! adapter's streamed path, which is not the buffered one, so the run taps
//! only a route whose streamed exchange with the real service is recorded
//! (`kgraf_provider::streamed_exchange_recorded`). A tap that stops (the route does
//! not stream, the text is not JSON, an element is not a contract) sends one
//! [`TapEvent::Stopped`] with the reason, so the run logs it instead of
//! losing the early start without a word.

use kgraf_provider::StreamEvent;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::plan::ContractSpec;
use crate::plan_stream::PlanStream;

/// What a streaming planner call tells the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TapEvent {
    /// A contract of the plan is complete.
    Contract(ContractSpec),
    /// No more contracts will come before the call ends, and why.
    Stopped(String),
}

/// The sending half, held by the call.
#[derive(Clone, Debug)]
pub struct PlanTap {
    tx: UnboundedSender<TapEvent>,
    /// The answer's root key whose array holds the contracts.
    key: &'static str,
}

impl PlanTap {
    /// A tap of a plan's `contracts` and the receiver the run reads.
    pub fn channel() -> (Self, UnboundedReceiver<TapEvent>) {
        Self::channel_for("contracts")
    }

    /// A tap of the contracts in the answer's root array `key` (`add` for a
    /// delta answer) and the receiver the run reads.
    pub fn channel_for(key: &'static str) -> (Self, UnboundedReceiver<TapEvent>) {
        let (tx, rx) = unbounded_channel();
        (Self { tx, key }, rx)
    }

    /// The route this call went to does not stream, so nothing comes early.
    pub fn not_streamed(&self, reason: impl Into<String>) {
        // A closed receiver means the run stopped listening: nothing to say.
        let _ = self.tx.send(TapEvent::Stopped(reason.into()));
    }

    /// A reader for one streamed call.
    pub fn sink(&self) -> TapSink {
        TapSink {
            stream: PlanStream::for_key(self.key),
            tx: self.tx.clone(),
            dead: false,
        }
    }
}

/// Reads one call's deltas.
pub struct TapSink {
    stream: PlanStream,
    tx: UnboundedSender<TapEvent>,
    dead: bool,
}

impl TapSink {
    /// One event of the call. Only answer text is read: reasoning is not part
    /// of the plan.
    pub fn on_event(&mut self, event: &StreamEvent) {
        let StreamEvent::Delta { content } = event else {
            return;
        };
        let kgraf_provider::Content::Text { text, .. } = content else {
            return;
        };
        if self.dead {
            return;
        }
        let result = self.stream.push(text.as_bytes());
        self.forward(result);
    }

    /// The call ended cleanly: the reader judges the end.
    pub fn finish(&mut self) {
        if self.dead {
            return;
        }
        let result = self.stream.finish();
        self.forward(result);
    }

    fn forward(&mut self, result: Result<Vec<ContractSpec>, crate::plan_stream::PlanStreamError>) {
        match result {
            Ok(specs) => {
                for spec in specs {
                    let _ = self.tx.send(TapEvent::Contract(spec));
                }
            }
            Err(e) => {
                self.dead = true;
                let _ = self.tx.send(TapEvent::Stopped(e.to_string()));
            }
        }
    }
}
