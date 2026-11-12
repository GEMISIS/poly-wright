//! How the permission dialog fits the window: it measures itself each
//! frame and sizes its scrolling body, and the command's block in it, from
//! what it measured.
//!
//! Issue #239: the body was sized by a fixed guess at the rest of the
//! dialog, the command's block kept its full height, and nothing said when
//! the body went on past its edge, so at 960x620 the note on how long an
//! approval lasts pushed "Details" out of sight. Now, as the window gets
//! shorter, the dialog gives up space in this order: the command's block
//! (down to about three lines, scrolling to the rest), then its gap to the
//! window's edges (down to [`EDGE_MIN`]), and only then does the body
//! scroll.

use eframe::egui::Vec2;

use crate::theme::space;

/// The tallest the command's code block grows before it scrolls.
pub(crate) const CODE_HEIGHT: f32 = 168.0;

/// The least the command's code block shrinks to when the window is short:
/// about three lines, still scrolling to the rest.
pub(super) const CODE_MIN: f32 = 56.0;

/// The gap the dialog keeps from the window's top and bottom edges while
/// the window has room for it.
pub(crate) const EDGE: f32 = space::S24;

/// The least gap the dialog keeps from the window's edges, once the
/// command's block has given all it can.
pub(crate) const EDGE_MIN: f32 = space::S8;

/// The least the body is given, however short the window.
pub(super) const MIN_BODY: f32 = 120.0;

/// The most frames in a row whose measure may change the layout before the
/// dialog holds it; see [`Fitting::measured`].
const MAX_STREAK: u8 = 3;

/// What a measure holds for: the request, which of the dialog's rows
/// outside the body show, and the window. When any of these changes, the
/// dialog starts unmeasured.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Key {
    /// The request shown, by its interaction id.
    pub(super) interaction: String,
    /// Whether a field (the note for Deny, or an answer in words) shows
    /// above the buttons.
    pub(super) writing: bool,
    /// Whether "Allow everything from now on" is being confirmed.
    pub(super) confirming: bool,
    /// Whether the answer is on its way.
    pub(super) answering: bool,
    /// Whether the last answer was refused, which says why above the
    /// buttons.
    pub(super) refused: bool,
    /// The window's size, in points.
    pub(super) window: Vec2,
    /// Points per pixel, as the window is drawn.
    pub(super) scale: f32,
}

/// What the dialog measured of itself, around the parts that give way in
/// a short window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Fit {
    /// How tall the dialog is but its scrolling body: its frame, header,
    /// buttons, and the note for Deny when it is open.
    pub(super) chrome: f32,
    /// How tall the body is but the command's block and what "Details"
    /// shows while open. Details is left out so that opening it never
    /// shrinks the command: the body scrolls to it instead.
    pub(super) rest: f32,
    /// How tall the command's text is, all of it (0 without one).
    pub(super) code: f32,
    /// How tall what "Details" shows while open is (0 while closed).
    pub(super) open: f32,
}

impl Fit {
    /// How tall the body may be in a window `screen` tall: what the rest
    /// of the dialog leaves inside the gap [`EDGE`]; once the command has
    /// shrunk as far as it goes, as much of that gap as the body still
    /// needs, down to [`EDGE_MIN`]; never less than [`MIN_BODY`].
    pub(super) fn room(self, screen: f32) -> f32 {
        let roomy = screen - self.chrome - 2.0 * EDGE;
        let tight = screen - self.chrome - 2.0 * EDGE_MIN;
        let needed = self.rest + self.code.min(CODE_MIN);
        roomy.max(needed.min(tight)).max(MIN_BODY)
    }

    /// How tall the command's block may be in a body `room` tall: what
    /// the rest of the body leaves, between [`CODE_MIN`] and
    /// [`CODE_HEIGHT`].
    pub(super) fn code_room(self, room: f32) -> f32 {
        (room - self.rest).clamp(CODE_MIN, CODE_HEIGHT)
    }

    /// Where the dialog's top goes in a window `screen` tall: centred, as
    /// tall as this measure lays it out. Placed from the measure, not from
    /// the size egui saw last, so the pass drawn after a new measure is
    /// already where it settles.
    pub(super) fn top(self, screen: f32) -> f32 {
        let room = self.room(screen);
        let body = self.rest + self.open + self.code.min(self.code_room(room));
        let height = self.chrome + body.min(room);
        ((screen - height) / 2.0).max(0.0)
    }

    /// Whether `other` measures as this does, to the half point.
    pub(super) fn settled(self, other: Self) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < 0.5;
        near(self.chrome, other.chrome)
            && near(self.rest, other.rest)
            && near(self.code, other.code)
            && near(self.open, other.open)
    }
}

/// The dialog's measure, kept between frames.
#[derive(Debug, Default)]
pub(super) struct Fitting {
    /// What the measure holds for.
    key: Option<Key>,
    /// The measure the layout follows, once there is one.
    fit: Option<Fit>,
    /// How many frames in a row have changed it.
    streak: u8,
}

impl Fitting {
    /// The measure to lay the dialog out by, for `key`: none until the
    /// dialog has measured itself for it, so a request it pages to, or a
    /// window resized, starts unmeasured rather than from another's.
    pub(super) fn fit(&mut self, key: &Key) -> Option<Fit> {
        if self.key.as_ref() != Some(key) {
            *self = Self {
                key: Some(key.clone()),
                ..Self::default()
            };
        }
        self.fit
    }

    /// Take what a frame laid out by [`Fitting::fit`] measured. Returns
    /// whether the layout changes, so the frame is drawn again.
    ///
    /// This ends. A measure that agrees with the one the layout followed
    /// changes nothing and ends a streak. A layout whose measure keeps
    /// changing, as rounding to a fractional scale's pixels can make it
    /// alternate between two, changes at most [`MAX_STREAK`] frames in a
    /// row and is then held as it is until the key changes, which only
    /// the user or the window does.
    pub(super) fn measured(&mut self, fit: Fit) -> bool {
        if self.fit.is_some_and(|last| last.settled(fit)) {
            self.streak = 0;
            return false;
        }
        if self.streak >= MAX_STREAK {
            return false;
        }
        self.streak += 1;
        self.fit = Some(fit);
        true
    }
}
