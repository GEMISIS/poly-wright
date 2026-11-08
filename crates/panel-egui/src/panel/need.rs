//! What a view alone in a pane needs of it: the room its pinned controls
//! leave it, and the least height the split sizes its pane by.

use egui::{Id, Ui};

use crate::theme::Theme;

/// The least height a view keeps in a pane over its pinned controls when
/// the pane is sized: a row over its picture, the least picture and the
/// row under it.
pub const LEAST_VIEW: f32 = 200.0;
/// What a pane's card takes around what it holds.
pub const CARD_CHROME: f32 = 40.0;

/// The least height a view keeps over its pinned controls: in less, the
/// view takes its natural height and the pane scrolls.
pub const MIN_PINNED_VIEW: f32 = 64.0;

/// The height a view alone in a pane gets over its packs' controls, when
/// it has `controls` and the room has an end: the room less what the
/// controls took last frame (kept at `under`), when that leaves at least
/// [`MIN_PINNED_VIEW`].
pub(super) fn pinned_room(ui: &Ui, theme: &Theme, controls: bool, under: Id) -> Option<f32> {
    let room = ui.available_height();
    if !controls || !room.is_finite() {
        return None;
    }
    let below: f32 = ui.data(|data| data.get_temp(under)).unwrap_or(0.0);
    let left = room - below - theme.gap;
    (left >= MIN_PINNED_VIEW).then_some(left)
}

/// What a view alone in a pane needs of it, under its card: its packs'
/// controls (`controls`, when it has any) and the view's own least: what
/// it says it needs (`said`, at least [`LEAST_VIEW`]: a canvas with a row
/// of pictures over it, a code editor's rows), else, under controls, what
/// it drew (`drawn`, up to [`LEAST_VIEW`]: a command's card is a few
/// lines, not a canvas). `None` when it says nothing and has no controls:
/// it takes what the split shares out.
pub fn pane_least(said: Option<f32>, drawn: f32, controls: Option<f32>) -> Option<f32> {
    let view = match (said, controls) {
        (Some(least), _) => least.max(LEAST_VIEW),
        (None, Some(_)) => drawn.min(LEAST_VIEW),
        (None, None) => return None,
    };
    Some(controls.unwrap_or(0.0) + view)
}
