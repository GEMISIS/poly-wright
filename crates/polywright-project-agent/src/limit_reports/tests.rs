//! Limit reports go out newest last, and a forget with nothing to forget
//! says nothing.

use polywright_core::capability::limits::{Limits, documented, note_take};
use polywright_core::clock::Timestamp;
use polywright_core::settings::UserSettings;

use super::*;
use crate::tests::support::*;

/// A clip model seen short of 60 s, and one documented with nothing seen.
fn settings() -> UserSettings {
    let mut limits = Limits::new();
    note_take(&mut limits, "tune-clip", (60.0, 30.8), Timestamp::now());
    documented::note_documented(
        &mut limits,
        "tune-pro",
        (40.0, "https://a"),
        Timestamp::now(),
    );
    UserSettings {
        limits,
        ..UserSettings::default()
    }
}

/// The rows of each limits report `events` holds, in order.
fn reports(events: Vec<Event>) -> Vec<Vec<MediaLimit>> {
    let rows = events.into_iter().filter_map(|event| match event {
        Event::MediaLimits { limits, .. } => Some(limits),
        _ => None,
    });
    rows.collect()
}

#[test]
fn a_report_read_before_a_forget_never_goes_out_after_the_forget_s_own() {
    let unit = Rig::new(Vec::new()).settings(settings()).unit();
    // A report is read, and held before it is sent: the scout's, say.
    let older = unit.service.read_media_limits();
    assert!(older.rows.iter().any(|row| row.model == "tune-clip"));
    // Meanwhile the user forgets the clip model: its report goes out.
    unit.service.forget_seen_limit("tune-clip");
    // The held one comes after it, and is dropped: the newest stays shown.
    unit.service.send_media_limits(older);
    let sent = reports(unit.events());
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(
        sent[0].iter().all(|row| row.model != "tune-clip"),
        "{sent:?}"
    );
}

#[test]
fn reports_sent_in_the_order_they_were_read_all_go_out() {
    let unit = Rig::new(Vec::new()).settings(settings()).unit();
    let first = unit.service.read_media_limits();
    let second = unit.service.read_media_limits();
    unit.service.send_media_limits(first);
    unit.service.send_media_limits(second.clone());
    // One read later than the last sent goes out too; the same one again
    // does as well, being no older.
    unit.service.send_media_limits(second);
    assert_eq!(reports(unit.events()).len(), 3);
}

#[test]
fn a_forget_with_nothing_seen_writes_nothing_and_reports_nothing() {
    let kept = settings();
    let rig = Rig::new(Vec::new()).settings(kept.clone());
    // A write would fail and say so: none is tried.
    rig.settings.fail.set("save");
    let unit = rig.unit();
    unit.service.forget_seen_limit("tune-pro");
    unit.service.forget_seen_limit("no-such-model");
    let events = unit.events();
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, Event::MediaLimits { .. } | Event::Notice { .. })),
        "{events:?}"
    );
    assert_eq!(unit.service.user_settings().limits, kept.limits);
}
