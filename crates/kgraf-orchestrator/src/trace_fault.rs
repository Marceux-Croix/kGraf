//! A trace write that fails on demand, for tests of a failure path.
//!
//! The trace file is held open by the run, so a test cannot make one write
//! fail from outside. A [`TraceFault`] set on the run is asked about each
//! event before it is written; when it says yes, the write returns an error
//! and nothing is appended. A run with no fault set behaves as before.

use crate::trace::TraceEvent;
use std::sync::Arc;

/// Decides, for each event about to be written, whether its write fails.
#[derive(Clone)]
pub struct TraceFault(Arc<dyn Fn(&TraceEvent) -> bool + Send + Sync>);

impl TraceFault {
    /// A fault that fails the write of every event `fails` accepts.
    pub fn when(fails: impl Fn(&TraceEvent) -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(fails))
    }

    /// Whether the write of `event` fails.
    pub(crate) fn fails(&self, event: &TraceEvent) -> bool {
        (self.0)(event)
    }
}

impl std::fmt::Debug for TraceFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TraceFault")
    }
}
