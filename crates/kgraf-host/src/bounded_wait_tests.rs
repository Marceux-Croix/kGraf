use super::{Pace, RealPace, poll_within, poll_within_real};
use std::time::Duration;

/// A clock that moves only when the wait sleeps.
#[derive(Default)]
struct Fake {
    now: Duration,
    sleeps: Vec<Duration>,
}

impl Pace for Fake {
    fn elapsed(&self) -> Duration {
        self.now
    }
    fn sleep(&mut self, d: Duration) {
        // A wait that lost its bound would grow this without end; stop it
        // here, small, instead of in the memory guard.
        assert!(self.sleeps.len() < 1_000, "the wait has no bound");
        self.sleeps.push(d);
        self.now += d;
    }
}

const MS10: Duration = Duration::from_millis(10);

#[test]
fn a_ready_answer_returns_at_once_without_sleeping() {
    let mut pace = Fake::default();
    let got: Result<bool, ()> = poll_within(Duration::from_secs(5), MS10, &mut pace, || Ok(true));
    assert_eq!(got, Ok(true));
    assert!(pace.sleeps.is_empty());
}

#[test]
fn it_sleeps_one_step_between_asks_until_ready() {
    let mut pace = Fake::default();
    let mut asks = 0;
    let got: Result<bool, ()> = poll_within(Duration::from_secs(5), MS10, &mut pace, || {
        asks += 1;
        Ok(asks == 4)
    });
    assert_eq!(got, Ok(true));
    assert_eq!(asks, 4);
    assert_eq!(pace.sleeps, vec![MS10; 3]);
}

/// Bound 50 ms, step 10 ms: asks at 0, 10, 20, 30, 40 and 50 ms, gives up at
/// 50 ms (the bound itself is past), after five sleeps.
#[test]
fn it_gives_up_exactly_at_the_bound() {
    let mut pace = Fake::default();
    let mut asks = 0;
    let got: Result<bool, ()> = poll_within(Duration::from_millis(50), MS10, &mut pace, || {
        asks += 1;
        Ok(false)
    });
    assert_eq!(got, Ok(false));
    assert_eq!(asks, 6);
    assert_eq!(pace.sleeps.len(), 5);
    assert_eq!(pace.now, Duration::from_millis(50));
}

/// An answer that arrives at the last ask, on the bound, still counts.
#[test]
fn an_answer_on_the_bound_counts() {
    let mut pace = Fake::default();
    let mut asks = 0;
    let got: Result<bool, ()> = poll_within(Duration::from_millis(50), MS10, &mut pace, || {
        asks += 1;
        Ok(asks == 6)
    });
    assert_eq!(got, Ok(true));
}

#[test]
fn a_zero_bound_asks_once_and_never_sleeps() {
    let mut pace = Fake::default();
    let mut asks = 0;
    let got: Result<bool, ()> = poll_within(Duration::ZERO, MS10, &mut pace, || {
        asks += 1;
        Ok(false)
    });
    assert_eq!(got, Ok(false));
    assert_eq!(asks, 1);
    assert!(pace.sleeps.is_empty());
}

#[test]
fn an_error_ends_the_wait_at_once() {
    let mut pace = Fake::default();
    let mut asks = 0;
    let got = poll_within(Duration::from_secs(5), MS10, &mut pace, || {
        asks += 1;
        if asks == 3 { Err("boom") } else { Ok(false) }
    });
    assert_eq!(got, Err("boom"));
    assert_eq!(pace.sleeps.len(), 2);
}

#[test]
fn the_real_pace_measures_and_sleeps_real_time() {
    let mut pace = RealPace::start();
    let before = pace.elapsed();
    pace.sleep(Duration::from_millis(20));
    assert!(pace.elapsed() >= before + Duration::from_millis(20));
    let got: Result<bool, ()> = poll_within_real(Duration::from_millis(30), MS10, || Ok(false));
    assert_eq!(got, Ok(false));
}
