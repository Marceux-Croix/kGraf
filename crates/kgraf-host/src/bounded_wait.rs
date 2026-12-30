//! A bounded poll: ask a question every step until it says yes or the bound
//! passes. The clock and the sleep are a seam ([`Pace`]), so a test drives
//! the bound with a fake clock instead of real sleeps.

use std::time::{Duration, Instant};

/// The clock and the sleeper of one bounded wait.
pub(crate) trait Pace {
    /// Time since the wait began.
    fn elapsed(&self) -> Duration;
    /// Let `d` pass.
    fn sleep(&mut self, d: Duration);
}

/// Real time: the wait began when [`RealPace::start`] ran.
pub(crate) struct RealPace(Instant);

impl RealPace {
    pub(crate) fn start() -> Self {
        Self(Instant::now())
    }
}

impl Pace for RealPace {
    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }

    fn sleep(&mut self, d: Duration) {
        std::thread::sleep(d);
    }
}

/// Call `ready` until it returns `Ok(true)` (then `Ok(true)`) or `bound` has
/// passed (then `Ok(false)`), sleeping `step` between calls. `ready` is
/// called once before the bound is read, so a bound of zero still asks once.
/// An error from `ready` ends the wait at once.
pub(crate) fn poll_within<E>(
    bound: Duration,
    step: Duration,
    pace: &mut impl Pace,
    mut ready: impl FnMut() -> Result<bool, E>,
) -> Result<bool, E> {
    loop {
        if ready()? {
            return Ok(true);
        }
        if pace.elapsed() >= bound {
            return Ok(false);
        }
        pace.sleep(step);
    }
}

/// [`poll_within`] on the real clock.
pub(crate) fn poll_within_real<E>(
    bound: Duration,
    step: Duration,
    ready: impl FnMut() -> Result<bool, E>,
) -> Result<bool, E> {
    poll_within(bound, step, &mut RealPace::start(), ready)
}

#[cfg(test)]
#[path = "bounded_wait_tests.rs"]
mod tests;
