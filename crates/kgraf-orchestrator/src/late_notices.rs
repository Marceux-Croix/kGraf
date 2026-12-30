//! Notices the host starts beside a run and that arrive while it runs.
//!
//! A diagnostic the run must not wait for (the TLS key exchange check of
//! decision 0103) takes a [`LateNoticeSlot`] for each result it expects, then
//! posts the sentence from its own thread when the result is in. The run
//! loop says each posted sentence on its next turn, as a trace notice and a
//! report notice. When the run ends first, every slot still open is said with
//! the sentence its owner gave for that case, and later posts are dropped.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Default)]
struct State {
    arrived: Vec<String>,
    /// Open slots: id to the sentence said if the run ends first.
    pending: BTreeMap<u64, String>,
    next: u64,
    closed: bool,
}

/// The shared queue between the host's checks and one run.
#[derive(Clone, Default)]
pub struct LateNotices {
    state: Arc<Mutex<State>>,
}

impl std::fmt::Debug for LateNotices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.lock();
        f.debug_struct("LateNotices")
            .field("arrived", &s.arrived.len())
            .field("pending", &s.pending.len())
            .field("closed", &s.closed)
            .finish()
    }
}

/// One expected notice. Posting consumes it.
pub struct LateNoticeSlot {
    state: Arc<Mutex<State>>,
    id: u64,
}

impl LateNotices {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Expect one notice; `if_unfinished` is said in its place when the run
    /// ends before it is posted.
    pub fn expect(&self, if_unfinished: String) -> LateNoticeSlot {
        let mut s = self.lock();
        let id = s.next;
        s.next += 1;
        if !s.closed {
            s.pending.insert(id, if_unfinished);
        }
        LateNoticeSlot {
            state: Arc::clone(&self.state),
            id,
        }
    }

    /// A notice known at once (no wait), said on the run's next turn.
    pub fn post_now(&self, sentence: String) {
        let mut s = self.lock();
        if !s.closed {
            s.arrived.push(sentence);
        }
    }

    /// The notices posted since the last call, oldest first.
    pub fn take_arrived(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().arrived)
    }

    /// End of run: the notices posted and not yet taken, then the sentence of
    /// every slot still open. Posts after this are dropped.
    pub fn close(&self) -> Vec<String> {
        let mut s = self.lock();
        s.closed = true;
        let mut out = std::mem::take(&mut s.arrived);
        out.extend(std::mem::take(&mut s.pending).into_values());
        out
    }

    /// Slots still open.
    pub fn pending(&self) -> usize {
        self.lock().pending.len()
    }
}

impl LateNoticeSlot {
    /// Post the notice. Dropped when the run already ended (its slot was said
    /// with the unfinished sentence).
    pub fn post(self, sentence: String) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.pending.remove(&self.id).is_some() {
            s.arrived.push(sentence);
        }
    }
}

#[cfg(test)]
#[path = "late_notices_tests.rs"]
mod tests;
