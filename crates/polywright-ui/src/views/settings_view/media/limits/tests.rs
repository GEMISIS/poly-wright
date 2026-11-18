use polywright_core::clock::{Duration, Timestamp};

use polywright_core::capability::limits::Landed;

use super::*;

fn row(source: LimitSource) -> MediaLimit {
    MediaLimit {
        model: "lyria-3-clip-preview".to_string(),
        seconds: Some(30.0),
        source,
        least: None,
        landed: Vec::new(),
        learned: false,
    }
}

#[test]
fn each_row_says_where_its_limit_comes_from() {
    let now = Timestamp::now();
    let url = "https://ai.google.dev/lyria".to_string();
    let documented = row(LimitSource::Documented {
        source_url: url.clone(),
    });
    assert_eq!(said(&documented, true, now), FROM_DOCS);
    assert_eq!(source(&documented), Some(url.as_str()));
    let corrected = row(LimitSource::Corrected {
        source_url: Some(url.clone()),
    });
    assert_eq!(said(&corrected, false, now), CORRECTED);
    assert_eq!(source(&corrected), Some(url.as_str()));
    let bare = row(LimitSource::Corrected { source_url: None });
    assert_eq!(source(&bare), None);
    let blank = row(LimitSource::Documented {
        source_url: String::new(),
    });
    assert_eq!(source(&blank), None);
    assert_eq!(said(&row(LimitSource::Seen), true, now), SEEN);
    assert_eq!(source(&row(LimitSource::Seen)), None);
    assert_eq!(said(&row(LimitSource::Looking), true, now), LOOKING);
    let unknown = row(LimitSource::Unknown);
    assert_eq!(said(&unknown, false, now), NO_RESEARCH);
    assert_eq!(said(&unknown, true, now), NOT_YET);
}

#[test]
fn when_a_model_is_looked_up_again_is_said_from_now() {
    let now = Timestamp::now();
    let not_said = |again| row(LimitSource::NotSaid { again });
    assert_eq!(
        said(&not_said(now + Duration::days(29)), true, now),
        format!("{NOT_SAID} PolyWright looks again in 29 days.")
    );
    assert_eq!(
        said(&not_said(now + Duration::hours(3)), true, now),
        format!("{NOT_SAID} PolyWright looks again in a day.")
    );
    // Once the time has come, it is looked up when next needed.
    assert_eq!(
        said(&not_said(now - Duration::days(2)), true, now),
        format!("{NOT_SAID} {WHEN_NEEDED}")
    );
    let failed = row(LimitSource::Failed {
        again: now + Duration::hours(20),
    });
    assert_eq!(
        said(&failed, true, now),
        format!("{FAILED} PolyWright looks again in a day.")
    );
}

#[test]
fn a_length_reads_in_seconds_and_a_correction_must_be_one() {
    assert_eq!(length(30.0), "Up to 30 s");
    assert_eq!(length(30.84), "Up to 30.8 s");
    assert_eq!(typed(" 45 "), Some(45.0));
    assert_eq!(typed("12.5s"), Some(12.5));
    for bad in ["", "0", "-3", "abc", "inf", "NaN"] {
        assert_eq!(typed(bad), None, "{bad}");
    }
    assert_eq!(field_name("veo"), "Seconds veo makes at most");
    assert_eq!(save_name("veo"), "Correct the limit of veo");
}

#[test]
fn the_least_a_model_makes_reads_in_seconds_and_its_forget_button_is_named() {
    assert_eq!(least(55.0), "At least 55 s");
    assert_eq!(least(62.74), "At least 62.7 s");
    assert_eq!(forget_name("veo"), "Forget what veo was seen to make");
}

#[test]
fn beside_the_least_a_model_makes_the_unknown_is_the_most() {
    let now = Timestamp::now();
    let seen_long = |source| MediaLimit {
        seconds: None,
        least: Some(55.0),
        learned: true,
        ..row(source)
    };
    assert_eq!(
        said(&seen_long(LimitSource::Unknown), true, now),
        "The most it makes is unknown: not looked up yet. PolyWright looks it up when a project \
         needs this model."
    );
    assert_eq!(
        said(&seen_long(LimitSource::Unknown), false, now),
        format!(
            "{MOST_UNKNOWN}{}",
            NO_RESEARCH.strip_prefix("Unknown").unwrap()
        )
    );
    // A row with no least says it as before; one being looked up too.
    let mut plain = seen_long(LimitSource::Unknown);
    plain.least = None;
    assert_eq!(said(&plain, true, now), NOT_YET);
    assert_eq!(said(&seen_long(LimitSource::Looking), true, now), LOOKING);
}

/// A take landed at `asked` seconds, made at `made`.
fn landed(asked: f64, made: f64) -> Landed {
    Landed {
        asked,
        made,
        at: Timestamp::now(),
    }
}

#[test]
fn a_row_says_what_a_model_made_what_it_missed_or_both() {
    // Only made: what it made as asked, and no miss.
    let only_made = MediaLimit {
        seconds: None,
        source: LimitSource::Unknown,
        landed: vec![landed(45.0, 48.17)],
        learned: true,
        ..row(LimitSource::Unknown)
    };
    assert_eq!(
        made(&only_made.landed).as_deref(),
        Some("Made 48.2 s when asked for 45 s")
    );
    assert_eq!(only_made.least, None);
    // Only missed: the least it made, and nothing made as asked.
    let only_missed = MediaLimit {
        seconds: None,
        least: Some(62.667),
        ..row(LimitSource::Unknown)
    };
    assert_eq!(made(&only_missed.landed), None);
    assert_eq!(least(only_missed.least.unwrap()), "At least 62.7 s");
    // Both: each says its own line; more than one landed take lists the
    // lengths asked.
    let both = MediaLimit {
        least: Some(62.667),
        landed: vec![landed(30.0, 31.0), landed(45.0, 48.17)],
        ..only_made
    };
    assert_eq!(least(both.least.unwrap()), "At least 62.7 s");
    assert_eq!(
        made(&both.landed).as_deref(),
        Some("Made 30 s and 45 s as asked")
    );
    let three = [landed(12.5, 12.0), landed(30.0, 31.0), landed(45.0, 46.0)];
    assert_eq!(
        made(&three).as_deref(),
        Some("Made 12.5 s, 30 s and 45 s as asked")
    );
    assert_eq!(SEEN_MADE, "seen when it made what was asked");
}
