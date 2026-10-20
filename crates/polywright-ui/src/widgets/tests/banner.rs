//! The banner: a plain sentence that wraps under its icon, flush left,
//! with its details behind Details and a way to dismiss it.

use egui_kittest::kittest::Queryable;

use super::super::*;
use crate::tests::themed;
use crate::theme::Tone;

/// A long sentence that wraps over several lines at the bench's width.
const LONG: &str = "PolyWright couldn't bring the changes of “Fix app preview panel path” \
    into your project, because the file it changed was changed again while it worked, and \
    the conflict resolver is looking at it now.";

/// How many times each banner was dismissed.
#[derive(Default)]
struct Shelf {
    dismissed: usize,
}

fn shelf_ui(ui: &mut Ui, shelf: &mut Shelf) {
    ui.set_width(360.0);
    for tone in [
        Tone::Neutral,
        Tone::Accent,
        Tone::Secondary,
        Tone::Success,
        Tone::Info,
        Tone::Warning,
    ] {
        banner(ui, Banner::new(tone, "A short notice."));
    }
    let failed = Banner::new(Tone::Danger, LONG)
        .details(Some("git merge failed: CONFLICT (add/add)"))
        .dismiss("Dismiss the failure");
    if banner(ui, failed) {
        shelf.dismissed += 1;
    }
    banner(
        ui,
        Banner::new(Tone::Warning, "No details to show.").details(Some("  \n")),
    );
}

#[test]
fn a_banner_leads_with_its_sentence_and_keeps_details_behind_a_toggle() {
    let mut harness = themed(shelf_ui, Shelf::default());
    harness.run();
    assert_eq!(harness.query_all_by_label("A short notice.").count(), 6);
    assert!(harness.query_by_label(LONG).is_some());
    assert!(
        harness
            .query_by_label("git merge failed: CONFLICT (add/add)")
            .is_none(),
        "behind Details"
    );
    assert_eq!(
        harness.query_all_by_label("Details").count(),
        1,
        "blank details have no toggle"
    );
    harness.get_by_label("Details").click();
    harness.run();
    assert!(
        harness
            .query_by_label("git merge failed: CONFLICT (add/add)")
            .is_some()
    );
}

#[test]
fn its_text_is_flush_left_and_wraps_under_the_icon() {
    let mut harness = themed(shelf_ui, Shelf::default());
    harness.run();
    let long = harness.get_by_label(LONG).rect();
    let short = harness
        .query_all_by_label("A short notice.")
        .next()
        .map(|node| node.rect());
    let short = short.expect("a short banner");
    assert_eq!(long.min.x, short.min.x, "every sentence starts at the icon");
    assert!(
        long.height() > 3.0 * crate::theme::Text::Callout.line_height() - 1.0,
        "the long one wraps onto several lines: {long:?}"
    );
    assert!(long.width() <= 360.0, "it stays inside the banner");
}

#[test]
fn a_banner_can_be_dismissed() {
    let mut harness = themed(shelf_ui, Shelf::default());
    harness.run();
    harness.get_by_label("Dismiss the failure").click();
    harness.run();
    assert_eq!(harness.state().dismissed, 1);
}

#[test]
fn each_tone_has_its_icon() {
    use crate::icons::Icon;
    use banner::banner_icon;
    assert_eq!(banner_icon(Tone::Info), Icon::Info);
    assert_eq!(banner_icon(Tone::Success), Icon::Check);
    assert_eq!(banner_icon(Tone::Danger), Icon::Warning);
    assert_eq!(banner_icon(Tone::Warning), Icon::Warning);
}
