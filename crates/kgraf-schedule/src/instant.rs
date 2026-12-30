//! Instant arithmetic in the forms the scheduler stores: whole milliseconds and
//! RFC 3339 strings.
//!
//! Milliseconds round toward negative infinity (floor), the rounding the claim
//! table has always used, so an instant before 1970 with a sub-millisecond part
//! maps to the same integer as before. jiff's own `as_millisecond` rounds toward
//! zero, which would differ for such instants, so it is not used here.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp};

use crate::error::ScheduleError;

/// `t` as whole milliseconds since the Unix epoch, rounded down.
pub fn to_millis(t: Timestamp) -> i64 {
    // jiff's range (years -9999 to 9999) is about +/-2.5e17 ms, far inside i64.
    let millis = t.as_nanosecond().div_euclid(1_000_000);
    i64::try_from(millis).unwrap_or(if millis < 0 { i64::MIN } else { i64::MAX })
}

/// `t` as whole seconds since the Unix epoch, rounded down (jiff's `as_second`
/// rounds toward zero).
pub fn to_secs(t: Timestamp) -> i64 {
    to_millis(t).div_euclid(1_000)
}

/// The instant `millis` milliseconds after the Unix epoch, or `None` outside
/// jiff's range.
pub fn from_millis(millis: i64) -> Option<Timestamp> {
    Timestamp::from_millisecond(millis).ok()
}

/// Parses an RFC 3339 instant given by a person (`2026-09-27T03:00:00Z`, or with a
/// numeric offset). A leap second (`23:59:60`) is the first instant of the next
/// minute, as stored definitions read it. Out-of-range input is an error.
pub fn parse_rfc3339(text: &str) -> Result<Timestamp, String> {
    crate::stored_instant::parse_rfc3339(text)
}

/// `t` cut down to whole milliseconds, the claim table's resolution.
pub fn to_whole_millis(t: Timestamp) -> Timestamp {
    from_millis(to_millis(t)).unwrap_or(t)
}

/// `t` plus a non-negative `std` duration, refused when the result leaves the
/// representable range (never clamped: an absurd lease must not become an
/// instant that is already past).
pub fn add_std(
    t: Timestamp,
    d: Duration,
    context: &'static str,
) -> Result<Timestamp, ScheduleError> {
    let out_of_range = || ScheduleError::DurationOutOfRange {
        duration: d,
        context,
    };
    let signed = SignedDuration::try_from(d).map_err(|_| out_of_range())?;
    t.checked_add(signed).map_err(|_| out_of_range())
}

/// `later - earlier` as a `std` duration, or `None` when `later` is before
/// `earlier`.
pub fn std_between(earlier: Timestamp, later: Timestamp) -> Option<Duration> {
    Duration::try_from(later.duration_since(earlier)).ok()
}

/// `t` for people: `2026-01-01 09:00:00 UTC`, with a fraction of 3, 6 or 9 digits
/// when the instant has one (`09:00:00.120 UTC`). This is the form schedule labels
/// and listings have always shown; jiff's own `Display` is RFC 3339 instead.
pub fn display_utc(t: Timestamp) -> String {
    let civil = t.to_zoned_datetime(jiff::tz::TimeZone::UTC).datetime();
    let nanos = civil.subsec_nanosecond();
    let fraction = if nanos == 0 {
        String::new()
    } else if nanos % 1_000_000 == 0 {
        format!(".{:03}", nanos / 1_000_000)
    } else if nanos % 1_000 == 0 {
        format!(".{:06}", nanos / 1_000)
    } else {
        format!(".{nanos:09}")
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}{fraction} UTC",
        civil.year(),
        civil.month(),
        civil.day(),
        civil.hour(),
        civil.minute(),
        civil.second()
    )
}

/// A UTC calendar instant, for tests.
#[cfg(test)]
pub(crate) fn utc(y: i16, mo: i8, d: i8, h: i8, mi: i8, s: i8) -> Result<Timestamp, jiff::Error> {
    jiff::civil::datetime(y, mo, d, h, mi, s, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .map(|z| z.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(secs: i64, nanos: i32) -> Timestamp {
        Timestamp::new(secs, nanos).unwrap()
    }

    #[test]
    fn milliseconds_round_down_on_both_sides_of_the_epoch() {
        assert_eq!(to_millis(ts(1, 999_999_999)), 1_999);
        assert_eq!(to_millis(ts(0, 0)), 0);
        // 0.5 ms before the epoch is in millisecond -1, not 0.
        assert_eq!(to_millis(ts(0, -500_000)), -1);
        assert_eq!(to_millis(ts(-1, 0)), -1_000);
        assert_eq!(to_millis(ts(-1, -1)), -1_001);
        assert_eq!(to_secs(ts(5, 999_999_999)), 5);
        assert_eq!(to_secs(ts(-5, -1)), -6);
    }

    #[test]
    fn whole_millis_round_trip() {
        let t = ts(1_767_225_600, 123_456_789);
        assert_eq!(to_whole_millis(t), ts(1_767_225_600, 123_000_000));
        assert_eq!(from_millis(to_millis(t)), Some(to_whole_millis(t)));
        assert_eq!(to_millis(Timestamp::MIN), Timestamp::MIN.as_millisecond());
        assert!(from_millis(i64::MAX).is_none());
    }

    #[test]
    fn an_absurd_duration_is_refused_not_clamped() {
        let err = add_std(Timestamp::MAX, Duration::from_secs(1), "lease").unwrap_err();
        assert!(matches!(err, ScheduleError::DurationOutOfRange { .. }));
        let err = add_std(ts(0, 0), Duration::MAX, "lease").unwrap_err();
        assert!(matches!(err, ScheduleError::DurationOutOfRange { .. }));
        assert_eq!(
            add_std(ts(10, 0), Duration::from_millis(1_500), "lease").unwrap(),
            ts(11, 500_000_000)
        );
    }

    #[test]
    fn display_matches_the_long_standing_label_form() {
        assert_eq!(display_utc(ts(1_767_225_600, 0)), "2026-01-01 00:00:00 UTC");
        assert_eq!(
            display_utc(ts(1_767_225_600, 120_000_000)),
            "2026-01-01 00:00:00.120 UTC"
        );
        assert_eq!(
            display_utc(ts(1_767_225_600, 123_456_000)),
            "2026-01-01 00:00:00.123456 UTC"
        );
        assert_eq!(
            display_utc(ts(1_767_225_600, 1)),
            "2026-01-01 00:00:00.000000001 UTC"
        );
    }

    #[test]
    fn a_gap_backwards_is_none() {
        assert_eq!(std_between(ts(5, 0), ts(3, 0)), None);
        assert_eq!(
            std_between(ts(3, 0), ts(5, 0)),
            Some(Duration::from_secs(2))
        );
    }
}
