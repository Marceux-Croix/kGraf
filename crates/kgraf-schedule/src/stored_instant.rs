//! The serde form of an instant in a stored [`crate::ScheduleDefinition`].
//!
//! Definitions written before jiff carry chrono's strings. This module reads every
//! one of them as the same instant chrono read, and writes strings chrono also
//! reads, so stored schedules keep their meaning in both directions:
//!
//! - RFC 3339 with `Z` or a numeric offset, with or without a fraction of 1 to 9
//!   digits: read by jiff as is.
//! - A leap second (`23:59:60`): chrono kept it as the 60th second, which in
//!   whole milliseconds is the first instant of the next minute. jiff clamps the
//!   60 to 59, so one second is added back.
//! - Instants outside jiff's range (which ends inside the years -9999 and 9999): chrono wrote its earliest instant,
//!   year -262143, as the "created before this field existed" default. Such a
//!   string reads as `Timestamp::MIN` (or `MAX` for a year above the range), which
//!   compares the same against every real instant.
//!
//! Writing: jiff's RFC 3339 form (`2026-01-01T00:00:00.12Z`), which chrono reads.
//! `Timestamp::MIN` is written as chrono's earliest-instant string, so a
//! definition with the default still reads as "earliest" in an older build.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Deserializer, Serializer};

/// The string chrono wrote for its earliest instant.
pub(crate) const CHRONO_MIN_STRING: &str = "-262143-01-01T00:00:00Z";

pub(crate) fn serialize<S: Serializer>(t: &Timestamp, s: S) -> Result<S::Ok, S::Error> {
    if *t == Timestamp::MIN {
        s.serialize_str(CHRONO_MIN_STRING)
    } else {
        s.collect_str(t)
    }
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Timestamp, D::Error> {
    let text = String::deserialize(d)?;
    parse(&text).map_err(serde::de::Error::custom)
}

/// Parses a stored instant string. See the module doc for the accepted forms.
pub(crate) fn parse(text: &str) -> Result<Timestamp, String> {
    match parse_rfc3339(text) {
        Ok(t) => Ok(t),
        Err(e) => out_of_range_year(text).ok_or_else(|| format!("stored instant: {e}")),
    }
}

/// Parses an RFC 3339 instant the way chrono did, a leap second included, with no
/// clamping: a string outside the representable range is an error.
pub(crate) fn parse_rfc3339(text: &str) -> Result<Timestamp, String> {
    let t: Timestamp = text
        .parse()
        .map_err(|e| format!("{text:?} is not an RFC 3339 instant: {e}"))?;
    if is_leap_second(text) {
        return t
            .checked_add(SignedDuration::from_secs(1))
            .map_err(|e| format!("{text:?} is out of range: {e}"));
    }
    Ok(t)
}

/// The bound an unparsable string stands for when its leading signed year is at
/// or past jiff's edge: jiff's range ends inside the years -9999 and 9999 (it
/// leaves room for any UTC offset), and chrono's reaches years far beyond.
fn out_of_range_year(text: &str) -> Option<Timestamp> {
    let (negative, rest) = match text.as_bytes().first()? {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let digits = rest.split('-').next()?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let edge = digits.parse::<u64>().map_or(true, |year| year >= 9999);
    match (edge, negative) {
        (true, true) => Some(Timestamp::MIN),
        (true, false) => Some(Timestamp::MAX),
        _ => None,
    }
}

/// Whether the seconds field of `YYYY-MM-DD?HH:MM:SS...` is 60.
fn is_leap_second(text: &str) -> bool {
    let Some(sep) = text.find(['T', 't', ' ']) else {
        return false;
    };
    text.get(sep + 7..sep + 9) == Some("60")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_earliest_instant_round_trips_through_the_chrono_string() {
        assert_eq!(parse(CHRONO_MIN_STRING).unwrap(), Timestamp::MIN);
        let json = serde_json::to_string(&Wrapper(Timestamp::MIN)).unwrap();
        assert_eq!(json, format!("\"{CHRONO_MIN_STRING}\""));
        let back: Wrapper = serde_json::from_str(&json).unwrap();
        assert_eq!(back.0, Timestamp::MIN);
    }

    #[test]
    fn only_years_at_the_edge_read_as_a_bound() {
        assert!(out_of_range_year("009998-12-31T00:00:00Z").is_none());
        assert_eq!(parse("9999-12-31T23:59:59Z").unwrap(), Timestamp::MAX);
        assert_eq!(parse("-9999-01-01T00:00:00Z").unwrap(), Timestamp::MIN);
        assert!(parse("2026-13-01T00:00:00Z").is_err());
        assert!(out_of_range_year("2026-01-01T00:00:00Z").is_none());
        assert_eq!(
            out_of_range_year("+262142-12-31T23:59:59Z"),
            Some(Timestamp::MAX)
        );
    }

    #[test]
    fn a_leap_second_reads_as_the_next_minute() {
        let leap = parse("2026-06-30T23:59:60Z").unwrap();
        let next = parse("2026-07-01T00:00:00Z").unwrap();
        assert_eq!(leap, next);
        assert!(!is_leap_second("2026-06-30T23:59:59Z"));
    }

    #[test]
    fn a_malformed_string_is_refused() {
        assert!(parse("not a time").is_err());
        assert!(parse("").is_err());
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    struct Wrapper(#[serde(with = "super")] Timestamp);
}
