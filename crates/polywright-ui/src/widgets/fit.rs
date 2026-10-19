//! Text that has to stay on one line: line breaks and runs of spaces folded
//! into single spaces, and the end cut with "…" where the room runs out, so
//! a long or multi-line value never spills over its neighbours. Whoever
//! draws a cut line shows it in full in a tooltip.

use std::sync::Arc;

use eframe::egui::{FontId, Galley, TextWrapMode, Ui, WidgetText};

/// `text` on one line: every run of whitespace, line breaks included, as a
/// single space, with none at either end.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` laid out on one line in `font`, at most `width` wide, its end cut
/// with "…" when it is wider. Returns the line and whether it was cut.
pub(crate) fn line(ui: &Ui, text: &str, font: FontId, width: f32) -> (Arc<Galley>, bool) {
    let width = width.max(0.0);
    let galley =
        WidgetText::from(one_line(text)).into_galley(ui, Some(TextWrapMode::Truncate), width, font);
    // Cut, or (with no room at all) laid out whole and too wide.
    let cut = galley.elided || galley.size().x > width + 0.5;
    (galley, cut)
}

/// How wide `text` is on one line in `font`, uncut.
pub(crate) fn natural(ui: &Ui, text: &str, font: FontId) -> f32 {
    line(ui, text, font, f32::INFINITY).0.size().x
}

/// How `room` is shared between a leading text `lead` wide and a trailing
/// one `trail` wide, with `gap` between them. Both keep their full width
/// when they fit. Otherwise the trailing text keeps at least
/// [`TRAIL_SHARE`] of the room, or what the leading text leaves it if that
/// is more, and the leading text takes the rest; each is cut to its share.
pub(crate) fn share(room: f32, lead: f32, trail: f32, gap: f32) -> (f32, f32) {
    let room = room.max(0.0);
    if lead + gap + trail <= room {
        return (lead, trail);
    }
    let trail = (room - gap - lead)
        .max(room * TRAIL_SHARE)
        .min(trail)
        .max(0.0);
    ((room - gap - trail).max(0.0), trail)
}

/// The least part of a crowded line a trailing text keeps.
pub(crate) const TRAIL_SHARE: f32 = 0.45;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_and_line_breaks_fold_into_single_spaces() {
        assert_eq!(
            one_line("  npm install\n\t&& npm test  \r\n"),
            "npm install && npm test"
        );
        assert_eq!(one_line("done"), "done");
        assert_eq!(one_line(" \n "), "");
    }

    #[test]
    fn room_is_shared_only_when_both_do_not_fit() {
        assert_eq!(share(300.0, 100.0, 80.0, 16.0), (100.0, 80.0));
        // The leading text is short: the trailing one takes what is left.
        assert_eq!(share(200.0, 60.0, 500.0, 16.0), (60.0, 124.0));
        // The leading text is long: the trailing one keeps its share.
        let (lead, trail) = share(200.0, 400.0, 500.0, 16.0);
        assert_eq!(trail, 90.0);
        assert_eq!(lead, 94.0);
        // A short trailing text is never stretched.
        assert_eq!(share(100.0, 400.0, 20.0, 16.0), (64.0, 20.0));
        // No room at all.
        assert_eq!(share(-5.0, 10.0, 10.0, 16.0), (0.0, 0.0));
    }
}
