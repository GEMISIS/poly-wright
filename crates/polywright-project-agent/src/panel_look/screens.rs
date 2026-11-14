//! A panel's page cut into screens for the vision model.
//!
//! The camera draws a panel whole from its top ([`page_height`]), and cuts
//! that page at the window's height into screens ([`screens_of`]): one
//! picture of the window's size for a panel that fits it, and for a longer
//! one consecutive screens from the top, each the window's width and at
//! most its height, the last as tall as what is left, three at most. A
//! vision provider scales a long picture down before its model sees it,
//! so a page sent whole would arrive with its text too small to read; a
//! screen never is larger than the window. The whole page is still kept as
//! the panel's preview.
//!
//! Each screen is named with its order and the points it covers
//! ([`super::Shots::page_words`]), and the rubric says once that screens
//! are one page cut at the window's height.

use super::{SHOT_MOST_HEIGHT, SHOT_SIZE, Shot, Shots};

/// How far, in points, a panel may run past its window and still count as
/// fitting it: a hairline, a card's edge or a rounding, never a part.
pub const HAIRLINE: u32 = 2;

/// How tall the picture of a panel `height` points tall laid out in a
/// window `window` tall is: the window, for a panel that fits it (or runs
/// past it by no more than a hairline, 2 points); else the whole panel, at most
/// [`SHOT_MOST_HEIGHT`] (or the window, when that is taller).
pub fn page_height(height: u32, window: u32) -> u32 {
    match height <= window.saturating_add(HAIRLINE) {
        true => window,
        false => height.min(SHOT_MOST_HEIGHT.max(window)),
    }
}

/// The screens the picture of a panel `height` points tall in a window
/// `window` tall is cut into, from the top: each its first and last point
/// down the page, the window's height apart, the last as tall as what is
/// left. One for a panel that fits.
pub fn screens_of(height: u32, window: u32) -> Vec<(u32, u32)> {
    let page = page_height(height, window);
    let window = window.max(1);
    (0..page.div_ceil(window))
        .map(|at| (at * window, ((at + 1) * window).min(page)))
        .collect()
}

/// One screen the vision model is sent: its file name, what it shows, and
/// its PNG bytes.
pub(super) struct Screen<'a> {
    /// Its file name.
    pub(super) name: String,
    /// What it shows, in words: whose shot, and which part of the page.
    pub(super) said: String,
    /// The picture.
    pub(super) png: &'a [u8],
}

/// The screens of `shot`, named `name` and showing `what` (`with items`),
/// in a window `window` tall: one named as the shot when the panel fits,
/// else each named for its place, `<stem>-screen-<n>.png`.
fn screens<'a>(name: &str, what: &str, shot: &'a Shot, window: u32) -> Vec<Screen<'a>> {
    let cuts = screens_of(shot.height, window);
    // A page in one screen, or one the camera cut otherwise: the whole page.
    if cuts.len() < 2 || shot.screens.len() != cuts.len() {
        let said = match cuts.len() < 2 {
            true => format!("{what}, the whole panel, within the first screen"),
            false => format!(
                "{what}, the whole page down to point {}",
                cuts[cuts.len() - 1].1
            ),
        };
        return vec![Screen {
            name: name.to_owned(),
            said,
            png: shot.png.as_slice(),
        }];
    }
    let stem = name.trim_end_matches(".png");
    let count = cuts.len();
    cuts.iter()
        .zip(shot.screens.iter().map(Vec::as_slice))
        .enumerate()
        .map(|(at, ((top, bottom), png))| Screen {
            name: format!("{stem}-screen-{}.png", at + 1),
            said: format!(
                "{what}, screen {} of {count} (points {top} to {bottom} down the page)",
                at + 1
            ),
            png,
        })
        .collect()
}

impl Shots {
    /// What each shot is, in words, by its order: `with items` (on its
    /// tab, when there are several), or `with no items`.
    fn whats(&self) -> Vec<String> {
        let many = self.populated.len() > 1;
        (0..self.populated.len())
            .map(|at| match many {
                true => format!("with items, on tab view {}", at + 1),
                false => "with items".to_owned(),
            })
            .chain(["with no items".to_owned()])
            .collect()
    }

    /// Every screen the vision model is sent, in order: with items, then
    /// empty.
    pub(super) fn screens(&self) -> Vec<Screen<'_>> {
        let [_, window] = SHOT_SIZE;
        self.shots()
            .into_iter()
            .zip(self.whats())
            .flat_map(|((name, shot), what)| screens(&name, &what, shot, window))
            .collect()
    }

    /// Each screen with its file name, in order: with items, then empty.
    pub(super) fn named(&self) -> Vec<(String, &[u8])> {
        self.screens()
            .into_iter()
            .map(|screen| (screen.name, screen.png))
            .collect()
    }

    /// What each screen shows, for the vision model, by name: how much of
    /// the page, and for a shot taller than [`SHOT_MOST_HEIGHT`], how tall
    /// the whole panel is and that the rest was not pictured. A shot cut
    /// into screens is named too, as the page they are cut from (what was
    /// measured is told by the shot's name).
    pub(super) fn page_words(&self) -> String {
        let [_, window] = SHOT_SIZE;
        let mut lines: Vec<String> = Vec::new();
        for ((name, shot), what) in self.shots().into_iter().zip(self.whats()) {
            let cut = screens(&name, &what, shot, window);
            if cut.len() > 1 {
                lines.push(format!(
                    "- {name} ({what}) is one page, sent as {} screens:",
                    cut.len()
                ));
            }
            lines.extend(
                cut.iter()
                    .map(|screen| format!("- {}: {}.", screen.name, screen.said)),
            );
            if shot.height > SHOT_MOST_HEIGHT.max(window) {
                lines.push(format!(
                    "- {name} ({what}): the whole panel is {} points tall; past point \
                     {SHOT_MOST_HEIGHT} it was not pictured: never report what may lie there as \
                     missing.",
                    shot.height
                ));
            }
        }
        format!(
            "\n\nThe screenshots are the panel's page from its top, laid out in the window; the \
             first screen is its top {window} points:\n{}",
            lines.join("\n")
        )
    }
}

#[cfg(test)]
mod tests;
