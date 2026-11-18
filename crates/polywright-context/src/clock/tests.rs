use super::*;

/// 2026-08-18T19:32:07Z, a Tuesday.
const INSTANT: i64 = 1_787_081_527;

fn at(nanos: u32) -> Timestamp {
    Timestamp::from_unix(INSTANT, nanos).expect("a real instant")
}

fn json(at: Timestamp) -> String {
    serde_json::to_string(&at).expect("a timestamp serializes")
}

fn read(text: &str) -> Result<Timestamp, serde_json::Error> {
    serde_json::from_str(text)
}

/// Strings `chrono` wrote: an item's `created` from a real project
/// (crates/polywright-testkit/fixtures/hop-run15), a microsecond stamp whose
/// last digit is a zero, whole seconds, milliseconds and nanoseconds. Each
/// reads and writes back byte for byte.
#[test]
fn what_chrono_wrote_reads_and_writes_back_unchanged() {
    for stored in [
        "\"2026-10-29T21:22:43.468822Z\"",
        "\"2026-10-29T21:05:08.175830Z\"",
        "\"2026-10-29T10:00:00Z\"",
        "\"2026-08-18T19:32:07.250Z\"",
        "\"2026-08-18T19:32:07.250125375Z\"",
        "\"1970-01-01T00:00:00Z\"",
    ] {
        let at = read(stored).expect(stored);
        assert_eq!(json(at), stored);
        assert_eq!(format!("{at:?}"), stored.trim_matches('"'));
    }
}

/// Every timestamp in a project PolyWright wrote with `chrono` survives a
/// read and a write.
#[test]
fn a_real_projects_timestamps_round_trip() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../polywright-testkit/fixtures/hop-run15/.polywright/items");
    let mut seen = 0;
    for kind in std::fs::read_dir(root).expect("the fixture's items") {
        for file in std::fs::read_dir(kind.expect("a kind").path()).expect("a kind's items") {
            let text = std::fs::read_to_string(file.expect("an item").path()).expect("an item");
            for line in text.lines() {
                let Some(stored) = line
                    .strip_prefix("created: ")
                    .or_else(|| line.strip_prefix("updated: "))
                else {
                    continue;
                };
                let at: Timestamp = serde_norway::from_str(stored).expect(stored);
                assert_eq!(json(at), stored);
                seen += 1;
            }
        }
    }
    assert!(seen > 10, "{seen}");
}

#[test]
fn a_fraction_is_written_in_the_fewest_exact_digits() {
    assert_eq!(json(at(0)), "\"2026-08-18T19:32:07Z\"");
    assert_eq!(json(at(250_000_000)), "\"2026-08-18T19:32:07.250Z\"");
    assert_eq!(json(at(250_125_000)), "\"2026-08-18T19:32:07.250125Z\"");
    assert_eq!(json(at(250_125_375)), "\"2026-08-18T19:32:07.250125375Z\"");
    assert_eq!(json(at(5)), "\"2026-08-18T19:32:07.000000005Z\"");
}

/// `to_rfc3339` keeps `chrono`'s numeric offset, which a run's `started` and
/// `ended` fields carry.
#[test]
fn to_rfc3339_writes_a_numeric_offset() {
    assert_eq!(at(0).to_rfc3339(), "2026-08-18T19:32:07+00:00");
    assert_eq!(
        at(99_845_000).to_rfc3339(),
        "2026-08-18T19:32:07.099845+00:00"
    );
    assert_eq!(
        Timestamp::parse_rfc3339("2026-10-28T05:21:22.099845+00:00")
            .expect("a timestamp")
            .to_rfc3339(),
        "2026-10-28T05:21:22.099845+00:00"
    );
}

/// Any offset reads as the same instant in UTC, as `chrono` read it.
#[test]
fn another_offset_reads_as_utc() {
    let chicago = read("\"2026-08-18T14:32:07.250-05:00\"").expect("a timestamp");
    assert_eq!(chicago, at(250_000_000));
    assert_eq!(json(chicago), "\"2026-08-18T19:32:07.250Z\"");
}

#[test]
fn what_is_not_a_timestamp_is_refused() {
    let error = read("\"soon\"").expect_err("not a timestamp");
    assert!(
        error.to_string().contains("`soon` is not an RFC 3339"),
        "{error}"
    );
    assert!(read("12").is_err());
    assert_eq!(Timestamp::parse_rfc3339("2026-08-18"), None);
}

#[test]
fn an_instant_is_made_from_unix_seconds_and_nanoseconds() {
    assert_eq!(Timestamp::from_unix(0, 0), Some(Timestamp::UNIX_EPOCH));
    assert_eq!(Timestamp::from_unix(INSTANT, 1_000_000_000), None);
    assert_eq!(Timestamp::from_unix(i64::MAX, 0), None);
    assert_eq!(at(999_999_999).unix_seconds(), INSTANT);
    assert_eq!(at(250_999_999).unix_millis(), INSTANT * 1_000 + 250);
    let before = Timestamp::from_unix(-1, 500_000_000).expect("a real instant");
    assert_eq!(before.unix_seconds(), -1);
    assert_eq!(before.unix_millis(), -500);
    let now = Timestamp::now().unix_seconds();
    assert!((now - leviath_core::duration::now_secs()).abs() <= 5);
}

#[test]
fn an_instant_moves_by_a_duration_and_two_differ_by_one() {
    let start = at(0);
    let later = start + Duration::hours(2);
    assert_eq!(later.unix_seconds(), INSTANT + 7_200);
    assert_eq!(later - Duration::hours(2), start);
    let mut moved = start;
    moved += Duration::seconds(5);
    assert_eq!(moved.unix_seconds(), INSTANT + 5);
    assert_eq!((later - start).whole_minutes(), 120);
    assert!(start < later);
}

#[test]
fn an_instant_converts_to_and_from_system_time() {
    let system = SystemTime::UNIX_EPOCH + std::time::Duration::new(1_787_081_527, 250_000_000);
    let at = Timestamp::from(system);
    assert_eq!(at, self::at(250_000_000));
    assert_eq!(SystemTime::from(at), system);
}

/// As small as `chrono`'s, so no record that holds one grows.
#[test]
fn an_instant_is_twelve_bytes() {
    assert_eq!(std::mem::size_of::<Timestamp>(), 12);
    assert_eq!(std::mem::size_of::<Option<Timestamp>>(), 12);
    assert_eq!(Timestamp::UNIX_EPOCH.unix_seconds(), 0);
}

#[test]
fn the_local_calendar_is_the_same_instant() {
    let local = at(0).local();
    assert_eq!(local.unix_timestamp(), INSTANT);
    assert_eq!(local.offset(), leviath_core::clock::local_offset(local));
    assert_eq!(at(0).utc().offset(), time::UtcOffset::UTC);
}

#[test]
fn each_printed_shape() {
    let utc = at(250_000_000).utc();
    assert_eq!(month_abbrev(utc), "Aug");
    assert_eq!(month_day(utc), "Aug 18");
    assert_eq!(year_month(utc), "2026-08");
    assert_eq!(hour_minute(utc), "19:32");
    assert_eq!(compact(utc), "20260818-193207");
    assert_eq!(date(utc.date()), "2026-08-18");
    assert_eq!(date_time(utc), "2026-08-18 19:32:07");
    let early = Timestamp::from_unix(1_767_247_500, 0).expect("2026-01-01T06:05:00Z");
    assert_eq!(month_day(early.utc()), "Jan 1");
    assert_eq!(hour_minute(early.utc()), "06:05");
    assert_eq!(compact(early.utc()), "20260101-060500");
}

/// Every month abbreviates as `chrono`'s `%b` did, September to `Sep`.
#[test]
fn every_month_abbreviates_to_three_letters() {
    let names: Vec<String> = (1..=12)
        .map(|month| {
            let text = format!("2026-{month:02}-01T00:00:00Z");
            month_abbrev(Timestamp::parse_rfc3339(&text).expect("a date").utc())
        })
        .collect();
    assert_eq!(
        names,
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"
        ]
    );
}

#[test]
fn a_compact_millisecond_stamp_reads_back() {
    let stamp = compact_millis(at(123_000_000));
    assert_eq!(stamp, "20260818T193207.123Z");
    assert_eq!(
        Timestamp::parse_compact_millis(&stamp),
        Some(at(123_000_000))
    );
    assert_eq!(compact_millis(at(0)), "20260818T193207.000Z");
    assert_eq!(Timestamp::parse_compact_millis("20260818"), None);
    assert_eq!(
        Timestamp::parse_compact_millis("2026081xT193207.123Z"),
        None
    );
    assert_eq!(
        Timestamp::parse_compact_millis("20260818T193207.1234Z"),
        None
    );
}
