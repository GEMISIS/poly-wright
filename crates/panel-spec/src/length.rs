//! Whether a sound or video runs the length its item asks for.
//!
//! A clip model makes the length it makes, whatever the brief says (live
//! run 9's track asked for 20 seconds and got 30.7). Landing a file says
//! so in the task's notes, and a panel says so on the field; both decide a
//! match the same way, here.

/// How far, in milliseconds, a file may run from its item's length and
/// still match it.
pub const SLACK_MS: f64 = 1000.0;

/// How far, as a share of its item's length, a file may run from it and
/// still match it.
pub const SLACK_SHARE: f64 = 0.05;

/// How many milliseconds one of `unit` is, for a field that holds a length
/// (its `format` is `unit:<unit>`): seconds (`seconds`, `s`) or
/// milliseconds (`ms`); `None` for any other unit.
pub fn unit_ms(unit: &str) -> Option<f64> {
    match unit {
        "seconds" | "s" => Some(1000.0),
        "ms" => Some(1.0),
        _ => None,
    }
}

/// Whether a file that runs `runs_ms` matches the `asked_ms` its item
/// asks for: within [`SLACK_MS`] or [`SLACK_SHARE`] of it, whichever is
/// more.
pub fn matches(asked_ms: f64, runs_ms: f64) -> bool {
    (runs_ms - asked_ms).abs() <= SLACK_MS.max(asked_ms * SLACK_SHARE)
}

/// `ms` in a length field's unit worth `unit_ms` milliseconds, as the
/// field would hold it: seconds to the tenth under it (as a player's clock
/// reads it, so the two agree), milliseconds whole.
pub fn in_unit(ms: f64, unit_ms: f64) -> String {
    match unit_ms == 1.0 {
        true => format!("{ms:.0}"),
        false => format!("{:.1}", (ms / unit_ms * 10.0).floor() / 10.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_matches_within_a_second_or_a_twentieth() {
        assert_eq!(unit_ms("seconds"), Some(1000.0));
        assert_eq!(unit_ms("s"), Some(1000.0));
        assert_eq!(unit_ms("ms"), Some(1.0));
        assert_eq!(unit_ms("bpm"), None);
        assert!(matches(16_000.0, 16_900.0));
        assert!(!matches(16_000.0, 30_700.0));
        // A long one has a twentieth of slack.
        assert!(matches(100_000.0, 104_000.0));
        assert!(!matches(100_000.0, 106_000.0));
        assert_eq!(in_unit(30_700.0, 1000.0), "30.7");
        // As the player's clock reads 30.75 seconds: 0:30.7.
        assert_eq!(in_unit(30_750.0, 1000.0), "30.7");
        assert_eq!(in_unit(30_700.0, 1.0), "30700");
    }
}
