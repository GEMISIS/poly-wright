use serde_json::json;

use super::*;

#[test]
fn a_day_is_read_as_year_month_day_and_no_other_way() {
    let day = moment("2026-11-24", false).unwrap();
    assert_eq!((day.year, day.month, day.day), (2026, 11, 24));
    assert_eq!((day.time, day.zone.as_str()), (None, ""));
    assert_eq!(day.said(), "24 Nov 2026");
    assert_eq!(moment(" 2024-02-29 ", false).unwrap().said(), "29 Feb 2024");
    assert_eq!(moment("2000-02-29", false).unwrap().said(), "29 Feb 2000");
    for wrong in [
        "",
        "tomorrow",
        "2026",
        "2026-11",
        "2026-11-24-01",
        "26-11-24",
        "2026-1-24",
        "2026-11-4",
        "2026-13-01",
        "2026-00-10",
        "2026-11-31",
        "2026-11-00",
        "2025-02-29",
        "1900-02-29",
        "2026-04-31",
        "+026-11-24",
        "2026-11-24T14:30",
    ] {
        assert_eq!(moment(wrong, false), None, "{wrong}");
    }
}

#[test]
fn a_day_and_time_is_read_with_its_seconds_and_zone_when_it_has_them() {
    let said = |text: &str| moment(text, true).map(|moment| moment.said());
    assert_eq!(
        said("2026-11-24T14:30").as_deref(),
        Some("24 Nov 2026, 14:30")
    );
    assert_eq!(
        said("2026-11-24 09:05").as_deref(),
        Some("24 Nov 2026, 09:05")
    );
    assert_eq!(
        said("2026-11-24t14:30:05.250Z").as_deref(),
        Some("24 Nov 2026, 14:30 UTC")
    );
    assert_eq!(
        said("2026-11-24T14:30:05z").as_deref(),
        Some("24 Nov 2026, 14:30 UTC")
    );
    assert_eq!(
        said("2026-11-24T14:30+02:00").as_deref(),
        Some("24 Nov 2026, 14:30 +02:00")
    );
    assert_eq!(
        said("2026-01-02T00:00:59-08:00").as_deref(),
        Some("2 Jan 2026, 00:00 -08:00")
    );
    for wrong in [
        "2026-11-24",
        "2026-11-24T",
        "2026-11-24T14",
        "2026-11-24T24:00",
        "2026-11-24T14:60",
        "2026-11-24T14:30:60",
        "2026-11-24T14:30:5",
        "2026-11-24T14:30:05.",
        "2026-11-24T14:30:05.x",
        "2026-11-24T14:30:05:01",
        "2026-11-24T1:30",
        "2026-11-24T14:3",
        "2026-11-24T14:30+2",
        "2026-11-24T14:30+25:00",
        "2026-11-24T14:30+02:60",
        "2026-11-24T14:30+0200",
        "2026-11-24T14:30Zulu",
        "2026-11-32T14:30",
    ] {
        assert_eq!(said(wrong), None, "{wrong}");
    }
}

#[test]
fn a_color_is_six_or_three_hex_digits_after_a_hash() {
    assert_eq!(color("#3366cc"), Some([0x33, 0x66, 0xcc]));
    assert_eq!(color(" #36C "), Some([0x33, 0x66, 0xcc]));
    assert_eq!(color("#FFFFFF"), Some([255, 255, 255]));
    assert_eq!(hex([0x33, 0x66, 0xcc]), "#3366cc");
    assert_eq!(hex([0, 5, 255]), "#0005ff");
    for wrong in [
        "",
        "3366cc",
        "#",
        "#36",
        "#3366c",
        "#3366ccff",
        "#33g6cc",
        "red",
    ] {
        assert_eq!(color(wrong), None, "{wrong}");
    }
}

#[test]
fn a_web_address_opens_when_it_starts_as_one_and_reads_by_where_it_goes() {
    for good in [
        "https://example.org/paper",
        "http://localhost:8080",
        "mailto:someone@example.org",
        " https://example.org ",
    ] {
        assert!(opens(good), "{good}");
    }
    for wrong in [
        "",
        "example.org",
        "https://",
        "ftp://example.org",
        "file:///etc/hosts",
        "https://example.org/a b",
        "javascript:alert(1)",
    ] {
        assert!(!opens(wrong), "{wrong}");
    }
    assert_eq!(url_said("https://example.org/paper/"), "example.org/paper");
    assert_eq!(
        url_said("mailto:someone@example.org"),
        "someone@example.org"
    );
    assert_eq!(url_said("example.org"), "example.org");
}

#[test]
fn what_is_wrong_with_a_value_says_how_it_is_written() {
    let date = FieldKind::Date { time: false };
    let at = FieldKind::Date { time: true };
    // What fits, and nothing at all, has no problem.
    for (kind, value) in [
        (&date, json!("2026-11-24")),
        (&at, json!("2026-11-24T14:30")),
        (&FieldKind::Color, json!("#3366cc")),
        (&FieldKind::Url, json!("https://example.org")),
        (&date, json!(null)),
        (&date, json!("")),
        (&FieldKind::Color, json!("  ")),
        (&FieldKind::Text, json!("anything")),
    ] {
        assert_eq!(problem(kind, &value), None, "{kind:?} {value}");
    }
    assert_eq!(
        problem(&date, &json!("next week")).as_deref(),
        Some("\"next week\" is not a date. Write it as year-month-day, like 2026-11-24.")
    );
    assert_eq!(
        problem(&at, &json!("2026-11-24")).as_deref(),
        Some("\"2026-11-24\" is not a date and time. Write it like 2026-11-24T14:30.")
    );
    assert_eq!(
        problem(&FieldKind::Color, &json!("red")).as_deref(),
        Some("\"red\" is not a color. Write it as #rrggbb, like #3366cc.")
    );
    assert_eq!(
        problem(&FieldKind::Url, &json!("example.org")).as_deref(),
        Some("\"example.org\" is not a web address. Start it with https://, http:// or mailto:.")
    );
    // A value that is no text at all is said as it is stored.
    assert_eq!(
        problem(&date, &json!(20261124)).as_deref(),
        Some("\"20261124\" is not a date. Write it as year-month-day, like 2026-11-24.")
    );
}

#[test]
fn a_value_that_fits_reads_in_words_and_one_that_does_not_reads_as_it_is() {
    let date = FieldKind::Date { time: false };
    let at = FieldKind::Date { time: true };
    assert_eq!(
        said(&date, &json!("2026-11-24")).as_deref(),
        Some("24 Nov 2026")
    );
    assert_eq!(
        said(&at, &json!("2026-11-24T08:00")).as_deref(),
        Some("24 Nov 2026, 08:00")
    );
    assert_eq!(
        said(&FieldKind::Color, &json!("#36C")).as_deref(),
        Some("#3366cc")
    );
    assert_eq!(
        said(&FieldKind::Url, &json!("https://example.org/")).as_deref(),
        Some("example.org")
    );
    for (kind, value) in [
        (&date, json!("soon")),
        (&date, json!(7)),
        (&FieldKind::Color, json!("red")),
        (&FieldKind::Url, json!("example.org")),
        (&FieldKind::Text, json!("2026-11-24")),
    ] {
        assert_eq!(said(kind, &value), None, "{kind:?} {value}");
    }
}
