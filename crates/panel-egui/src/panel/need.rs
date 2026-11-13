//! What a node of the layout needs of the height it is given: the room a
//! view's pinned controls leave it, and the [`Need`] a split, a grid or a
//! tab row sizes its panes by.
//!
//! Content with a natural height (a form, text, a status, a command's
//! card) needs that height and never takes more; a view that grows (a
//! collection that scrolls its own rows, a picture fitted to its room, a
//! code editor) says the least it shows whole in and takes what is left.

use egui::{Id, Ui};

/// The least height a view that grows keeps in a pane: a row over its
/// picture, the least picture and the row under it, or a few of a list's
/// rows.
pub const LEAST_VIEW: f32 = 200.0;
/// What a pane's card takes around what it holds.
pub const CARD_CHROME: f32 = 40.0;

/// The least height a view keeps over its pinned controls: in less, the
/// view takes its natural height and the pane scrolls.
pub const MIN_PINNED_VIEW: f32 = 64.0;

/// What a node of the layout needs of its height, as it was drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Need {
    /// The least height it shows whole in: all of it, for content with a
    /// natural height.
    pub least: f32,
    /// Whether it takes more when there is more (a list that scrolls its
    /// rows, a picture that fits its room); content with a natural height
    /// doesn't.
    pub grows: bool,
}

impl Need {
    /// Content of a natural `height`, which takes no more.
    pub const fn fixed(height: f32) -> Self {
        Self {
            least: height,
            grows: false,
        }
    }

    /// `self` over `under`, `gap` between them.
    pub fn over(self, under: Self, gap: f32) -> Self {
        Self {
            least: self.least + gap + under.least,
            grows: self.grows || under.grows,
        }
    }

    /// `self` beside `other`: as high as the higher.
    pub fn beside(self, other: Self) -> Self {
        Self {
            least: self.least.max(other.least),
            grows: self.grows || other.grows,
        }
    }

    /// `self` with `more` above or around it.
    pub fn plus(self, more: f32) -> Self {
        Self {
            least: self.least + more,
            ..self
        }
    }
}

/// The height a view alone in a pane gets over its packs' controls, when
/// it has `controls` and the room has an end: the room less what the
/// controls took last frame (kept at `under`) and the space between them
/// and the view, when that leaves at least
/// [`MIN_PINNED_VIEW`].
pub(super) fn pinned_room(ui: &Ui, controls: bool, under: Id) -> Option<f32> {
    let room = ui.available_height();
    if !controls || !room.is_finite() {
        return None;
    }
    let below: f32 = ui.data(|data| data.get_temp(under)).unwrap_or(0.0);
    let left = room - below - ui.spacing().item_spacing.y;
    (left >= MIN_PINNED_VIEW).then_some(left)
}

/// What a component alone in a pane needs of it, inside its card. It took
/// `whole` (its problems, its view, its packs' controls), of which its
/// view took `taken`. A view that grows says the least it needs (`said`,
/// at least [`LEAST_VIEW`]); any other needs its `natural` height, all of
/// it (more than it took, when it scrolled over its pinned controls).
pub fn pane_least(said: Option<f32>, taken: f32, natural: f32, whole: f32) -> Need {
    pane_least_above(LEAST_VIEW, said, [taken, natural, whole])
}

/// [`pane_least`] with a view that grows kept at least `floor` (a page
/// that is all one view, in a short window, keeps less than a pane
/// beside others), `sizes` being what it took, its natural height and
/// the whole.
pub fn pane_least_above(floor: f32, said: Option<f32>, sizes: [f32; 3]) -> Need {
    let [taken, natural, whole] = sizes;
    let around = (whole - taken).max(0.0);
    match said {
        Some(least) => Need {
            least: around + least.max(floor),
            grows: true,
        },
        None => Need::fixed(around + natural),
    }
}
