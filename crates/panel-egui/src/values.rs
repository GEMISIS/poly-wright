//! Dates, colors and web addresses: what a field or a table's cell holds
//! for each, read from the text it is stored as, and what is wrong with a
//! text that is none. Pure, and unit-tested without a window.
//!
//! Each is stored as a string, in the one way its kind's schema names by a
//! `format`: a day as `2026-11-24` (`date`), a day and a time as
//! `2026-11-24T14:30` (`date-time`, with seconds and a zone when it has
//! them), a color as `#3366cc` (`color`) and a web address as written
//! (`uri`). A stored text that is none of them is never thrown away: it is
//! shown as it is, with what is wrong ([`problem`]), until someone corrects
//! it.

use serde_json::Value;

use crate::fields::FieldKind;

/// What an empty date's box says.
pub const DATE_HINT: &str = "2026-11-24";
/// What an empty date and time's box says.
pub const MOMENT_HINT: &str = "2026-11-24T14:30";
/// What an empty color's box says.
pub const COLOR_HINT: &str = "#3366cc";
/// What an empty web address's box says.
pub const URL_HINT: &str = "https://";
/// How a web address starts, for it to open.
pub const SCHEMES: [&str; 3] = ["https://", "http://", "mailto:"];
/// The months, as a date is read.
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A day, and a time of day when it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moment {
    /// The year.
    pub year: u32,
    /// The month, from 1.
    pub month: u32,
    /// The day of the month, from 1.
    pub day: u32,
    /// The hour and minute, when it has a time.
    pub time: Option<(u32, u32)>,
    /// Its zone as written (`Z`, `+02:00`); empty when it says none.
    pub zone: String,
}

/// `text` as a whole number of exactly `digits` digits.
fn number(text: &str, digits: usize) -> Option<u32> {
    let plain = text.len() == digits && text.bytes().all(|byte| byte.is_ascii_digit());
    plain.then(|| text.parse().ok()).flatten()
}

/// How many days `month` of `year` has.
fn days_in(year: u32, month: u32) -> u32 {
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The year, month and day `text` says, as `2026-11-24`.
fn day_of(text: &str) -> Option<(u32, u32, u32)> {
    let (year, rest) = text.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    let (year, month, day) = (number(year, 4)?, number(month, 2)?, number(day, 2)?);
    let real = (1..=12).contains(&month) && (1..=days_in(year, month)).contains(&day);
    real.then_some((year, month, day))
}

/// Whether `zone` is one a time may end with: none, `Z`, or hours and
/// minutes either side of it (`+02:00`).
fn is_zone(zone: &str) -> bool {
    let offset = zone
        .strip_prefix(['+', '-'])
        .and_then(|offset| offset.split_once(':'))
        .is_some_and(|(hours, minutes)| {
            number(hours, 2).is_some_and(|hours| hours < 24)
                && number(minutes, 2).is_some_and(|minutes| minutes < 60)
        });
    zone.is_empty() || zone.eq_ignore_ascii_case("z") || offset
}

/// The hour, minute and zone `text` says, as `14:30`, `14:30:05.250` or
/// either with a zone after it.
fn time_of(text: &str) -> Option<(u32, u32, String)> {
    let at = text.find(['Z', 'z', '+', '-']).unwrap_or(text.len());
    let (clock, zone) = text.split_at(at);
    let (hour, rest) = clock.split_once(':')?;
    let (minute, seconds) = match rest.split_once(':') {
        Some((minute, seconds)) => (minute, Some(seconds)),
        None => (rest, None),
    };
    let (hour, minute) = (number(hour, 2)?, number(minute, 2)?);
    let seconds = match seconds {
        Some(seconds) => {
            let (whole, fraction) = seconds.split_once('.').unwrap_or((seconds, "0"));
            let fine = !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit());
            number(whole, 2).filter(|whole| *whole < 60 && fine)?
        }
        None => 0,
    };
    let real = hour < 24 && minute < 60 && seconds < 60;
    (real && is_zone(zone)).then(|| (hour, minute, zone.to_owned()))
}

/// The day `text` says, with its time when it is to have one (`time`): a
/// day alone is `2026-11-24`, one with a time `2026-11-24T14:30`. `None`
/// for anything else, a day that is no day of its month among them.
pub fn moment(text: &str, time: bool) -> Option<Moment> {
    let text = text.trim();
    let (day, clock) = match text.split_once(['T', 't', ' ']) {
        Some((day, clock)) => (day, Some(clock)),
        None => (text, None),
    };
    let (year, month, day) = day_of(day)?;
    let (clock, zone) = match (time, clock) {
        (true, Some(clock)) => {
            let (hour, minute, zone) = time_of(clock)?;
            (Some((hour, minute)), zone)
        }
        (false, None) => (None, String::new()),
        _ => return None,
    };
    Some(Moment {
        year,
        month,
        day,
        time: clock,
        zone,
    })
}

impl Moment {
    /// It as a person reads it: `24 Nov 2026`, `24 Nov 2026, 14:30`, and
    /// its zone after a time that says one (`UTC` for `Z`).
    pub fn said(&self) -> String {
        let month = MONTHS[(self.month as usize - 1).min(11)];
        let day = format!("{} {month} {}", self.day, self.year);
        let zone = match self.zone.as_str() {
            "" => String::new(),
            "Z" | "z" => " UTC".to_owned(),
            offset => format!(" {offset}"),
        };
        match self.time {
            Some((hour, minute)) => format!("{day}, {hour:02}:{minute:02}{zone}"),
            None => day,
        }
    }
}

/// The red, green and blue `text` says, as `#3366cc` or the short `#36c`.
pub fn color(text: &str) -> Option<[u8; 3]> {
    let digits: Vec<u8> = text
        .trim()
        .strip_prefix('#')?
        .chars()
        .map(|digit| digit.to_digit(16).map(|digit| digit as u8))
        .collect::<Option<_>>()?;
    match digits[..] {
        [r, g, b] => Some([r * 17, g * 17, b * 17]),
        [r1, r2, g1, g2, b1, b2] => Some([r1 * 16 + r2, g1 * 16 + g2, b1 * 16 + b2]),
        _ => None,
    }
}

/// A color as it is stored: `#3366cc`.
pub fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// Whether `text` is a web address that opens when pressed: it starts as
/// one does ([`SCHEMES`]), has something after that, and no space in it.
pub fn opens(text: &str) -> bool {
    let text = text.trim();
    let rest = SCHEMES.iter().find_map(|scheme| text.strip_prefix(scheme));
    rest.is_some_and(|rest| !rest.is_empty() && !text.contains(char::is_whitespace))
}

/// What a web address is called where it is read: itself without how it
/// starts (`example.org/paper`), so a column of them reads by where each
/// goes.
pub fn url_said(text: &str) -> &str {
    let text = text.trim();
    let rest = SCHEMES.iter().find_map(|scheme| text.strip_prefix(scheme));
    rest.unwrap_or(text).trim_end_matches('/')
}

/// What is wrong with `value` as what a field of `kind` holds, in words
/// for whoever reads or types it, with how it is written; `None` when it
/// fits, when the field holds nothing, and for any other kind of field.
pub fn problem(kind: &FieldKind, value: &Value) -> Option<String> {
    let text = match value {
        Value::Null => return None,
        Value::String(text) => text.trim().to_owned(),
        other => other.to_string(),
    };
    if text.is_empty() {
        return None;
    }
    let (fits, what, how) = match kind {
        FieldKind::Date { time: false } => (
            moment(&text, false).is_some(),
            "a date",
            "Write it as year-month-day, like 2026-11-24.",
        ),
        FieldKind::Date { time: true } => (
            moment(&text, true).is_some(),
            "a date and time",
            "Write it like 2026-11-24T14:30.",
        ),
        FieldKind::Color => (
            color(&text).is_some(),
            "a color",
            "Write it as #rrggbb, like #3366cc.",
        ),
        FieldKind::Url => (
            opens(&text),
            "a web address",
            "Start it with https://, http:// or mailto:.",
        ),
        _ => return None,
    };
    (!fits).then(|| format!("\"{text}\" is not {what}. {how}"))
}

/// What a field of `kind` holding `value` reads as where it is not edited:
/// a date in words, a color as it is stored, a web address without how it
/// starts. `None` for a value that is none of them (it is shown as it is,
/// with its [`problem`]), and for any other kind of field.
pub fn said(kind: &FieldKind, value: &Value) -> Option<String> {
    let text = value.as_str()?;
    match kind {
        FieldKind::Date { time } => moment(text, *time).map(|moment| moment.said()),
        FieldKind::Color => color(text).map(hex),
        FieldKind::Url => opens(text).then(|| url_said(text).to_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
