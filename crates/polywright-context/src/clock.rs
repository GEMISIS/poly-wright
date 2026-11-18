//! Instants in UTC, written and read in the shape PolyWright has always
//! stored them, and the few calendar shapes it prints.
//!
//! A [`Timestamp`] is one instant, held in UTC to the nanosecond. Project
//! files, logs and bug reports carry it as RFC 3339 with a `Z`
//! (`2026-08-18T19:32:07Z`), with a fraction only when the instant has one,
//! in the fewest of three, six or nine digits that hold it (`.250`,
//! `.250125`, `.250125375`). That is the shape `chrono` wrote, so files
//! written before PolyWright moved to the `time` crate read back unchanged
//! and files written after it read the same in an older build. Reading
//! accepts any RFC 3339 offset and moves it to UTC.
//!
//! The calendar itself is Leviath's (`leviath_core::clock`): its dates, its
//! RFC 3339 parser and the host's UTC offset, so the two programs read and
//! print a date the same way.

use std::fmt;
use std::ops::{Add, AddAssign, Sub};
use std::time::SystemTime;

use leviath_core::clock as calendar;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use leviath_core::clock::{date, date_time};
pub use time::{Duration, OffsetDateTime};
use time::{PrimitiveDateTime, UtcOffset};

/// One instant, in UTC.
///
/// Held as UTC's date and time of day without the offset, which is always
/// zero: twelve bytes, as `chrono`'s was, so the records that carry one stay
/// the size they were.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(PrimitiveDateTime);

impl Timestamp {
    /// 1970-01-01T00:00:00Z.
    pub const UNIX_EPOCH: Self = Self(PrimitiveDateTime::new(
        OffsetDateTime::UNIX_EPOCH.date(),
        time::Time::MIDNIGHT,
    ));

    /// Now.
    pub fn now() -> Self {
        Self::in_utc(OffsetDateTime::now_utc())
    }

    /// `secs` Unix seconds and `nanos` nanoseconds past them, or `None` when
    /// `nanos` is a whole second or more or no calendar holds the instant.
    pub fn from_unix(secs: i64, nanos: u32) -> Option<Self> {
        if nanos >= 1_000_000_000 {
            return None;
        }
        let total = i128::from(secs) * 1_000_000_000 + i128::from(nanos);
        OffsetDateTime::from_unix_timestamp_nanos(total)
            .ok()
            .map(Self::in_utc)
    }

    /// Whole Unix seconds, rounded down.
    pub fn unix_seconds(self) -> i64 {
        self.utc().unix_timestamp()
    }

    /// Whole Unix milliseconds, rounded down.
    pub fn unix_millis(self) -> i64 {
        // Every year `time` holds is well inside an i64 of milliseconds.
        self.utc().unix_timestamp_nanos().div_euclid(1_000_000) as i64
    }

    /// An RFC 3339 timestamp in any offset, as the same instant in UTC, or
    /// `None` when `text` is not one.
    pub fn parse_rfc3339(text: &str) -> Option<Self> {
        calendar::parse_rfc3339(text).map(Self::in_utc)
    }

    /// A [`compact_millis`] stamp (`20260818T193207.250Z`) back as the
    /// instant it names, or `None` when `text` is not one.
    pub fn parse_compact_millis(text: &str) -> Option<Self> {
        if text.len() != "20260818T193207.250Z".len() {
            return None;
        }
        // Put back the separators the compact form leaves out, so the one
        // RFC 3339 parser checks every field.
        let mut rfc3339 = String::with_capacity(text.len() + 4);
        for (at, character) in text.chars().enumerate() {
            match at {
                4 | 6 => rfc3339.push('-'),
                11 | 13 => rfc3339.push(':'),
                _ => {}
            }
            rfc3339.push(character);
        }
        Self::parse_rfc3339(&rfc3339)
    }

    /// RFC 3339 with a `+00:00` offset, as `chrono`'s `to_rfc3339` wrote it:
    /// `2026-08-18T19:32:07.250+00:00`.
    pub fn to_rfc3339(self) -> String {
        self.rfc3339_in("+00:00")
    }

    /// The instant on UTC's calendar.
    pub fn utc(self) -> OffsetDateTime {
        self.0.assume_utc()
    }

    /// The instant on the host's calendar, at the offset in force then.
    pub fn local(self) -> OffsetDateTime {
        let at = self.utc();
        at.to_offset(calendar::local_offset(at))
    }

    /// `at` moved to UTC.
    fn in_utc(at: OffsetDateTime) -> Self {
        let at = at.to_offset(UtcOffset::UTC);
        Self(PrimitiveDateTime::new(at.date(), at.time()))
    }

    /// RFC 3339 with the shortest exact fraction, ending in `zone`.
    fn rfc3339_in(self, zone: &str) -> String {
        let at = self.utc();
        format!(
            "{}T{}{}{zone}",
            date(at.date()),
            calendar::time_of_day(at),
            fraction(at.nanosecond())
        )
    }
}

/// A second's fraction the way `chrono` writes it: nothing for none, else
/// milliseconds, microseconds or nanoseconds, whichever is the shortest
/// that is exact.
fn fraction(nanos: u32) -> String {
    if nanos == 0 {
        String::new()
    } else if nanos.is_multiple_of(1_000_000) {
        format!(".{:03}", nanos / 1_000_000)
    } else if nanos.is_multiple_of(1_000) {
        format!(".{:06}", nanos / 1_000)
    } else {
        format!(".{nanos:09}")
    }
}

/// The stored shape, `2026-08-18T19:32:07.250Z`, as `chrono` printed it.
impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.rfc3339_in("Z"))
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.rfc3339_in("Z"))
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse_rfc3339(&text).ok_or_else(|| {
            serde::de::Error::custom(format!("`{text}` is not an RFC 3339 date and time"))
        })
    }
}

impl From<SystemTime> for Timestamp {
    fn from(at: SystemTime) -> Self {
        Self::in_utc(OffsetDateTime::from(at))
    }
}

impl From<Timestamp> for SystemTime {
    fn from(at: Timestamp) -> Self {
        Self::from(at.utc())
    }
}

impl Add<Duration> for Timestamp {
    type Output = Self;

    fn add(self, span: Duration) -> Self {
        Self(self.0 + span)
    }
}

impl AddAssign<Duration> for Timestamp {
    fn add_assign(&mut self, span: Duration) {
        self.0 += span;
    }
}

impl Sub<Duration> for Timestamp {
    type Output = Self;

    fn sub(self, span: Duration) -> Self {
        Self(self.0 - span)
    }
}

impl Sub for Timestamp {
    type Output = Duration;

    fn sub(self, earlier: Self) -> Duration {
        self.0 - earlier.0
    }
}

/// The month's English abbreviation: `Jan`, `Feb` … `Dec`.
pub fn month_abbrev(at: OffsetDateTime) -> String {
    at.month().to_string().chars().take(3).collect()
}

/// `Aug 8`: the abbreviated month and the day, unpadded.
pub fn month_day(at: OffsetDateTime) -> String {
    format!("{} {}", month_abbrev(at), at.day())
}

/// `2026-08`.
pub fn year_month(at: OffsetDateTime) -> String {
    format!("{:04}-{:02}", at.year(), u8::from(at.month()))
}

/// `14:05`, on a 24-hour clock.
pub fn hour_minute(at: OffsetDateTime) -> String {
    format!("{:02}:{:02}", at.hour(), at.minute())
}

/// `20260818-143207`, for a file or folder name.
pub fn compact(at: OffsetDateTime) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        at.second()
    )
}

/// `20260818T143207.250Z`, to the millisecond, for a file name that sorts
/// in time order. [`Timestamp::parse_compact_millis`] reads it back.
pub fn compact_millis(at: Timestamp) -> String {
    let at = at.utc();
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}.{:03}Z",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        at.second(),
        at.millisecond()
    )
}

#[cfg(test)]
mod tests;
