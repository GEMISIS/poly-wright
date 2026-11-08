use fixture_b::parse_duration;

#[test]
fn hours_minutes_and_seconds_add_up() {
    assert_eq!(parse_duration("45s"), Some(45));
    assert_eq!(parse_duration("2h"), Some(7200));
    assert_eq!(parse_duration("1h30m"), Some(5400));
    assert_eq!(parse_duration("1m1s"), Some(61));
    assert_eq!(parse_duration("90"), None);
    assert_eq!(parse_duration("1x"), None);
    assert_eq!(parse_duration(""), None);
}
