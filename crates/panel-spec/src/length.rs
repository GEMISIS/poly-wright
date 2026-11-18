//! Whether a sound or video runs the length its item asks for.
//!
//! A clip model makes the length it makes, whatever the brief says (live
//! run 9's track asked for 20 seconds and got 30.7). Landing a file says
//! so in the task's notes, and a panel says so on the field. A panel
//! judges a length the way the part's contract does
//! ([`crate::contract::media`]), so there is one band, not two.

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

/// Whether a file that runs `runs_ms` holds to the `asked` length of a
/// field worth `unit_ms` milliseconds per unit: the part contract's own
/// judgment ([`crate::contract::media::within`]), converted from the
/// field's unit to seconds once, here.
pub fn matches(asked: f64, unit_ms: f64, runs_ms: f64) -> bool {
    crate::contract::media::within(asked * unit_ms / 1000.0, runs_ms / 1000.0)
}

/// The shortest and longest lengths the contract admits of `asked`
/// (in a field of `unit_ms`), in that unit, as the note says them: seconds
/// to the hundredth with no trailing zeros, milliseconds whole.
pub fn band_in_unit(asked: f64, unit_ms: f64) -> (String, String) {
    let (least, most) = crate::contract::media::band(asked * unit_ms / 1000.0);
    let say = |seconds: f64| match unit_ms == 1.0 {
        true => format!("{:.0}", seconds * 1000.0),
        false => format!("{}", (seconds * 100.0).round() / 100.0),
    };
    (say(least), say(most))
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
    fn units_and_readings_are_worked_out_in_the_fields_unit() {
        assert_eq!(unit_ms("seconds"), Some(1000.0));
        assert_eq!(unit_ms("s"), Some(1000.0));
        assert_eq!(unit_ms("ms"), Some(1.0));
        assert_eq!(unit_ms("bpm"), None);
        assert_eq!(in_unit(30_700.0, 1000.0), "30.7");
        // As the player's clock reads 30.75 seconds: 0:30.7.
        assert_eq!(in_unit(30_750.0, 1000.0), "30.7");
        assert_eq!(in_unit(30_700.0, 1.0), "30700");
    }

    #[test]
    fn a_length_matches_exactly_where_the_contract_admits_it() {
        // 45 s admits 40.5 to 49.5 s: the ends hold, a hair outside does not.
        assert!(matches(45.0, 1000.0, 40_500.0));
        assert!(matches(45.0, 1000.0, 49_500.0));
        assert!(matches(45.0, 1000.0, 48_170.0));
        assert!(!matches(45.0, 1000.0, 40_499.0));
        assert!(!matches(45.0, 1000.0, 49_501.0));
        // The same, asked in milliseconds.
        assert!(matches(45_000.0, 1.0, 49_500.0));
        assert!(!matches(45_000.0, 1.0, 49_501.0));
    }

    #[test]
    fn the_band_is_said_in_the_fields_unit() {
        assert_eq!(band_in_unit(45.0, 1000.0), ("40.5".into(), "49.5".into()));
        assert_eq!(band_in_unit(0.2, 1000.0), ("0.15".into(), "0.25".into()));
        assert_eq!(
            band_in_unit(45_000.0, 1.0),
            ("40500".into(), "49500".into())
        );
    }
}
