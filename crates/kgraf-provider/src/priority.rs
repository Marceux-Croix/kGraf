//! Priority classes for the shared rate limiter: a reserve of requests that
//! only a user-facing call may take, and the one bounded attempt such a call
//! makes after a 429.
//!
//! A worker round may use a route's quota down to a reserve of one request.
//! A user-facing call (triage, a delta, an answer to the user; never a
//! background re-grounding) may take that last request, so a typed change is
//! not queued behind a burst of worker calls. The reserve lives in the shared
//! store ([`crate::crosslimit::SharedLimiterStore`]), so it binds every kGraf
//! process on one key, not only the process that asked for it.
//!
//! The reserve exists only where it costs little: a route with a burst under
//! [`MIN_BURST_FOR_RESERVE`] has no spare request to hold back, and a
//! reserve there would slow every worker for the sake of the user's rare
//! call.
//!
//! After a 429 a user-facing call does not enter the workers' backoff. It makes
//! one further attempt, bounded by the vendor's retry-after and the route's
//! wait limit, and then fails loud ([`InteractiveRetry`]).

use std::time::Duration;

tokio::task_local! {
    static CURRENT: Priority;
}

/// Run `fut` with every rate-limit check it makes, however deep, in class
/// `priority`. A scope rather than a parameter, as
/// [`crate::accounting::within_stop_scope`] is: the call is made inside an
/// adapter that the caller does not thread an argument through.
pub async fn within_priority<F: std::future::Future>(priority: Priority, fut: F) -> F::Output {
    CURRENT.scope(priority, fut).await
}

/// The class of the calls the running task makes: [`Priority::Worker`] outside
/// any [`within_priority`] scope.
pub fn current() -> Priority {
    CURRENT.try_with(|p| *p).unwrap_or_default()
}

/// Who is calling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Priority {
    /// A worker round, or any call that may wait its turn.
    #[default]
    Worker,
    /// A call a person waits on.
    Interactive,
}

/// The fewest requests of burst a route needs before a request is held back
/// for the user.
pub const MIN_BURST_FOR_RESERVE: u32 = 5;

/// Requests held back for [`Priority::Interactive`] calls.
pub const RESERVED_REQUESTS: u32 = 1;

/// How many requests of the burst `priority` may not use. Zero when the reserve
/// is off, for an interactive call, and on a route with a burst under
/// [`MIN_BURST_FOR_RESERVE`].
pub fn reserved_for(priority: Priority, burst: u32, reserve_on: bool) -> u32 {
    if reserve_on && priority == Priority::Worker && burst >= MIN_BURST_FOR_RESERVE {
        RESERVED_REQUESTS
    } else {
        0
    }
}

/// The wait before one interactive attempt after a 429: the vendor's
/// retry-after when it names one, else the route's wait limit. `None` when the
/// vendor asks for longer than the limit: an attempt sooner than the vendor
/// allows would be refused again, so there is no attempt to make.
pub fn attempt_bound(retry_after: Option<Duration>, max_wait: Duration) -> Option<Duration> {
    match retry_after {
        Some(r) if r > max_wait => None,
        Some(r) => Some(r),
        None => Some(max_wait),
    }
}

/// The one further attempt of an interactive call after a 429.
#[derive(Clone, Debug, Default)]
pub struct InteractiveRetry {
    spent: bool,
}

impl InteractiveRetry {
    pub fn new() -> Self {
        Self::default()
    }

    /// The wait before the one further attempt, or `None` when it is already
    /// spent or the vendor asks for longer than `max_wait`: the call then
    /// fails loud and its change stays pending.
    pub fn next_attempt(
        &mut self,
        retry_after: Option<Duration>,
        max_wait: Duration,
    ) -> Option<Duration> {
        if self.spent {
            return None;
        }
        let wait = attempt_bound(retry_after, max_wait)?;
        self.spent = true;
        Some(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_holds_back_one_request_only_where_the_burst_is_five_or_more() {
        assert_eq!(reserved_for(Priority::Worker, 5, true), 1);
        assert_eq!(reserved_for(Priority::Worker, 60, true), 1);
        assert_eq!(reserved_for(Priority::Worker, 4, true), 0);
        assert_eq!(reserved_for(Priority::Worker, 1, true), 0);
    }

    #[test]
    fn an_interactive_call_and_a_route_with_the_reserve_off_hold_nothing_back() {
        assert_eq!(reserved_for(Priority::Interactive, 60, true), 0);
        assert_eq!(reserved_for(Priority::Worker, 60, false), 0);
    }

    #[test]
    fn the_attempt_after_a_429_is_bounded_by_retry_after_and_the_wait_limit() {
        let max = Duration::from_secs(10);
        assert_eq!(
            attempt_bound(Some(Duration::from_secs(2)), max),
            Some(Duration::from_secs(2))
        );
        assert_eq!(attempt_bound(Some(max), max), Some(max));
        assert_eq!(attempt_bound(None, max), Some(max));
    }

    /// A retry-after past the wait limit gives no attempt: one made at the
    /// limit would come before the vendor allows it.
    #[test]
    fn a_retry_after_past_the_wait_limit_gives_no_attempt() {
        let max = Duration::from_secs(10);
        assert_eq!(attempt_bound(Some(Duration::from_secs(90)), max), None);
        let mut retry = InteractiveRetry::new();
        assert_eq!(retry.next_attempt(Some(Duration::from_secs(90)), max), None);
    }

    #[test]
    fn an_interactive_call_gets_exactly_one_further_attempt() {
        let mut retry = InteractiveRetry::new();
        let max = Duration::from_secs(10);
        assert_eq!(
            retry.next_attempt(Some(Duration::from_secs(1)), max),
            Some(Duration::from_secs(1))
        );
        assert_eq!(retry.next_attempt(Some(Duration::from_secs(1)), max), None);
    }
}
