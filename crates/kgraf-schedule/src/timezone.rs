//! IANA time zone parsing.
//!
//! Decision 0052: "An unknown timezone is refused when the schedule is created."
//! Open WebUI's `recurrence.py:20-33` falls back to server time with a log line on a
//! bad zone string; that silent substitution is exactly the defect class the fail-loud rule
//! forbids, and the schedule would then fire at the wrong hour with no error to show for it. This
//! module makes that substitution structurally impossible: there is no code path here that returns
//! a zone without either parsing the caller's string or raising.
//!
//! **Data source.** Zones come only from the IANA database bundled into the binary
//! (`jiff::tz::TimeZoneDatabase::bundled`), never from the operating system's copy
//! and never from jiff's global database, whose source depends on the build's
//! feature set and the machine. The same build therefore gives the same instants
//! on macOS, Linux and Windows. The bundled release is [`TZDB_VERSION`].

use std::sync::OnceLock;

use jiff::tz::{TimeZone, TimeZoneDatabase};

use crate::error::ScheduleError;

/// The IANA tzdb release bundled into this build.
pub const TZDB_VERSION: &str = jiff_tzdb::VERSION;

/// Names jiff resolves that stand for "zone not known", not for a place: `Factory`
/// (in the tzdb, offset 0 with the abbreviation `-00`) and `Etc/Unknown` (jiff's own
/// unknown zone). Accepting either would run a schedule at UTC under another name.
const PLACEHOLDERS: [&str; 2] = ["Factory", "Etc/Unknown"];

fn database() -> &'static TimeZoneDatabase {
    static DB: OnceLock<TimeZoneDatabase> = OnceLock::new();
    DB.get_or_init(TimeZoneDatabase::bundled)
}

/// Parse an IANA zone name (e.g. `"America/New_York"`, `"Europe/Stockholm"`, `"UTC"`).
///
/// An empty string, a misspelled zone, or a bare UTC offset (`"+02:00"`, which is not
/// an IANA zone and does not carry DST rules) is an error. There is no fallback zone.
/// The name must match the database's spelling exactly, case included: jiff's lookup
/// ignores case, but a stored schedule keeps the name it was given, and a name that
/// only matches without regard to case is refused, as it always was.
pub fn parse_time_zone(zone: &str) -> Result<TimeZone, ScheduleError> {
    let refuse = || ScheduleError::InvalidTimeZone {
        zone: zone.to_string(),
    };
    if zone.trim().is_empty() || PLACEHOLDERS.contains(&zone) {
        return Err(refuse());
    }
    let tz = database().get(zone).map_err(|_| refuse())?;
    if tz.iana_name() != Some(zone) {
        return Err(refuse());
    }
    Ok(tz)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_known_iana_zones() {
        for name in ["UTC", "America/New_York", "Europe/Stockholm"] {
            let tz = parse_time_zone(name).unwrap();
            assert_eq!(tz.iana_name(), Some(name));
        }
    }

    #[test]
    fn refuses_unknown_zone_without_falling_back() {
        let err = parse_time_zone("Mars/Olympus_Mons").unwrap_err();
        assert!(matches!(err, ScheduleError::InvalidTimeZone { .. }));
    }

    #[test]
    fn refuses_empty_zone() {
        let err = parse_time_zone("").unwrap_err();
        assert!(matches!(err, ScheduleError::InvalidTimeZone { .. }));
    }

    #[test]
    fn refuses_a_bare_utc_offset_because_it_is_not_an_iana_zone() {
        // An offset has no DST rule and is exactly the kind of "close enough"
        // substitution the fail-loud rule forbids; it must not silently parse as a zone.
        let err = parse_time_zone("+02:00").unwrap_err();
        assert!(matches!(err, ScheduleError::InvalidTimeZone { .. }));
    }

    #[test]
    fn refuses_placeholder_zones_that_mean_unknown() {
        for name in ["Factory", "Etc/Unknown"] {
            let err = parse_time_zone(name).unwrap_err();
            assert!(
                matches!(err, ScheduleError::InvalidTimeZone { .. }),
                "{name}"
            );
        }
    }

    #[test]
    fn refuses_a_name_that_matches_only_without_regard_to_case() {
        for name in ["utc", "america/new_york", "AMERICA/NEW_YORK"] {
            let err = parse_time_zone(name).unwrap_err();
            assert!(
                matches!(err, ScheduleError::InvalidTimeZone { .. }),
                "{name}"
            );
        }
    }

    /// Pins the IANA tzdb release this crate's DST tests and golden fixtures were
    /// verified against. A jiff-tzdb upgrade that changes it is not itself a bug, but
    /// it is a prompt to re-check the DST tests in `recurrence` and the golden table
    /// in `tests/recurrence_golden.rs` against the new release: a tzdb release can
    /// change a specific jurisdiction's transition date.
    #[test]
    fn the_bundled_tzdb_version_is_recorded_here() {
        assert_eq!(
            TZDB_VERSION, "2026f",
            "the bundled IANA tzdb release changed; re-verify the DST tests and the \
             golden table against the new release, then update this constant and the \
             note in lib.rs"
        );
    }

    #[test]
    fn the_bundled_database_is_not_empty() {
        assert!(!database().is_definitively_empty());
        assert!(database().available().count() > 300);
    }
}
