// Ported from hexagon/croner-rust src/time/jiff_impl.rs
// at b31075eff1844c3812dee50b8c2840b409c57f16, MIT (third_party/croner).
//! The bridge between `croner`'s calendar search and `jiff` zoned times.
//!
//! `croner` searches on civil (wall clock) values and reaches a date and time
//! library through its `CronDateTime` trait. Its own `jiff` feature targets jiff
//! 0.2, so this module implements the trait for jiff 1.x. The body is a port of
//! croner 4.0.3's `src/time/jiff_impl.rs` (MIT), which mirrors its chrono
//! implementation step for step: a wall clock time is resolved in the zone, a
//! repeated time (a fold) gives both instants, a skipped time (a gap) gives none,
//! and seconds are added on the absolute time line. Every result is a whole
//! second, as with chrono, because a resolved civil time carries no fraction.

use core::cmp::Ordering;

use croner::errors::CronError;
use croner::{CivilDate, CivilDateTime, CivilTime, CronDateTime, Resolution, Weekday};
use jiff::civil::DateTime;
use jiff::tz::AmbiguousOffset;
use jiff::{SignedDuration, ZonedDateTime};

/// A `jiff::ZonedDateTime` that `croner` can search on. A local newtype, because both the
/// trait and `ZonedDateTime` are foreign to this crate.
#[derive(Debug, Clone)]
pub(crate) struct CronZoned(pub(crate) ZonedDateTime);

fn to_civil(datetime: DateTime) -> CivilDateTime {
    // jiff keeps every part in range, so the unchecked constructors are sound.
    // A jiff time has no leap second (seconds are 0 to 59).
    CivilDateTime::new(
        CivilDate::from_parts_unchecked(
            i32::from(datetime.year()),
            datetime.month().unsigned_abs().into(),
            datetime.day().unsigned_abs().into(),
        ),
        CivilTime::from_parts_unchecked(
            datetime.hour().unsigned_abs().into(),
            datetime.minute().unsigned_abs().into(),
            datetime.second().unsigned_abs().into(),
        ),
    )
}

/// Fails outside jiff's year range, -9999 to 9999.
fn to_jiff(civil: CivilDateTime) -> Result<DateTime, CronError> {
    let part = |v: u32| i8::try_from(v).map_err(|_| CronError::InvalidDate);
    let year = i16::try_from(civil.year()).map_err(|_| CronError::InvalidDate)?;
    DateTime::new(
        year,
        part(civil.month())?,
        part(civil.day())?,
        part(civil.hour())?,
        part(civil.minute())?,
        part(civil.second())?,
        0,
    )
    .map_err(|_| CronError::InvalidDate)
}

impl CronDateTime for CronZoned {
    fn to_civil(&self) -> CivilDateTime {
        to_civil(self.0.datetime())
    }

    fn civil_weekday(&self) -> Weekday {
        let days = self.0.weekday().to_sunday_zero_offset().unsigned_abs();
        Weekday::from_days_from_sunday(days.into())
    }

    fn resolve_civil(&self, civil: CivilDateTime) -> Result<Resolution<Self>, CronError> {
        let datetime = to_jiff(civil)?;
        let ambiguous = self.0.time_zone().to_ambiguous_zoned_datetime(datetime);
        Ok(match ambiguous.offset() {
            AmbiguousOffset::Unambiguous { .. } => Resolution::Single(CronZoned(
                ambiguous
                    .unambiguous()
                    .map_err(|_| CronError::InvalidTime)?,
            )),
            AmbiguousOffset::Fold { .. } => {
                let earlier = ambiguous
                    .clone()
                    .earlier()
                    .map_err(|_| CronError::InvalidTime)?;
                let later = ambiguous.later().map_err(|_| CronError::InvalidTime)?;
                Resolution::Ambiguous(CronZoned(earlier), CronZoned(later))
            }
            AmbiguousOffset::Gap { .. } => Resolution::Gap,
        })
    }

    fn checked_add_seconds(&self, seconds: i64) -> Option<Self> {
        self.0
            .checked_add(SignedDuration::from_secs(seconds))
            .ok()
            .map(CronZoned)
    }

    fn cmp_instant(&self, other: &Self) -> Ordering {
        // The instant, not the wall clock: the two halves of a fold differ.
        self.0.timestamp().cmp(&other.0.timestamp())
    }
}
