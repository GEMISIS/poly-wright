//! One row of a tree: indent guides, the disclosure chevron of a folder,
//! the icon, the label with its detail after it and its badge at the end,
//! over a tint under the pointer or when selected.
//!
//! ```text
//! │ ▾ ▭ src                        │
//! │ │  ▸ ▭ ui              3 files │
//! │ │    ▯ main.rs            [M]  │
//! ```

use egui::{Color32, Id, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};

use super::icon::Glyph;
use crate::controls::Controls;
use crate::fit;
use crate::theme::Theme;

/// A row's height.
pub const ROW: f32 = 24.0;
/// How far each level is indented.
pub const INDENT: f32 = 14.0;
/// The space at the row's ends.
const PAD: f32 = 6.0;
/// An icon's square.
const ICON: f32 = 16.0;
/// The space between the parts of a row.
const GAP: f32 = 6.0;
/// The least room a detail is shown in.
const MIN_DETAIL: f32 = 24.0;

/// What a row shows: its label, how deep it is, whether it is a folder,
/// its icon, the quieter text after its label and the tag at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row<'a> {
    /// What it says.
    pub label: &'a str,
    /// How deep it is: 0 at the top.
    pub depth: usize,
    /// Whether it is a folder, with a disclosure chevron.
    pub folder: bool,
    /// Its icon, when the tree shows icons.
    pub glyph: Option<Glyph>,
    /// Quieter text after the label.
    pub detail: Option<&'a str>,
    /// A short tag at the row's end.
    pub badge: Option<&'a str>,
}

/// How a row looks this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look {
    /// Whether it is an open folder.
    pub open: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether the pointer is over it.
    pub hovered: bool,
    /// Whether the tree has the keyboard focus.
    pub focused: bool,
    /// Whether rows keep room for an icon.
    pub icons: bool,
}

/// Paint `item` in `rect`, drawing icons through `controls`. Whether its
/// label was cut to fit. Its parts sit on `rect`'s middle, so a host's
/// rows may be taller than [`ROW`].
pub fn paint(
    ui: &Ui,
    controls: &dyn Controls,
    theme: &Theme,
    rect: Rect,
    item: &Row<'_>,
    look: Look,
) -> bool {
    let painter = ui.painter();
    let band = rect.shrink2(vec2(2.0, 1.0));
    let tint = match (look.selected, look.hovered) {
        (true, _) => theme.accent.gamma_multiply(0.22),
        (false, true) => theme.raised_hover,
        (false, false) => Color32::TRANSPARENT,
    };
    painter.rect_filled(band, 4.0, tint);
    if look.selected && look.focused {
        let ring = Stroke::new(1.0, theme.accent.gamma_multiply(0.7));
        painter.rect_stroke(band, 4.0, ring, StrokeKind::Inside);
    }
    let left = rect.left() + PAD;
    let guide = Stroke::new(1.0, theme.hairline);
    for level in 0..item.depth {
        let x = (left + level as f32 * INDENT + ICON / 2.0).round() + 0.5;
        painter.vline(x, rect.y_range(), guide);
    }
    let mid = rect.center().y;
    let square = |x: f32| Rect::from_min_size(pos2(x, mid - ICON / 2.0), Vec2::splat(ICON));
    let mut x = left + item.depth as f32 * INDENT;
    if item.folder {
        let name = match look.open {
            true => "chevron-down",
            false => "chevron-right",
        };
        controls.icon(painter, square(x).shrink(2.0), name, theme.text_tertiary);
    }
    x += ICON + 2.0;
    if look.icons {
        if let Some(glyph) = item.glyph {
            let name = glyph.name(look.open);
            controls.icon(painter, square(x), name, glyph.tint(theme));
        }
        x += ICON + GAP;
    }
    let mut right = rect.right() - PAD;
    if let Some(badge) = item.badge {
        let (text, _) = fit::line(ui, badge, theme.font(theme.caption_size), 96.0);
        let size = text.size() + vec2(12.0, 4.0);
        let pill = Rect::from_min_size(pos2(right - size.x, mid - size.y / 2.0), size);
        painter.rect_filled(pill, size.y / 2.0, theme.hairline);
        painter.galley(pill.min + vec2(6.0, 2.0), text, theme.text_secondary);
        right = pill.left() - GAP;
    }
    let (label, cut) = fit::line(ui, item.label, theme.font(theme.body_size), right - x);
    let width = label.size().x;
    painter.galley(pos2(x, mid - label.size().y / 2.0), label, theme.text);
    let start = x + width + GAP;
    if let Some(detail) = item.detail.filter(|_| right - start >= MIN_DETAIL) {
        let font = theme.font(theme.caption_size);
        let (detail, _) = fit::line(ui, detail, font, right - start);
        let at = pos2(start, mid - detail.size().y / 2.0);
        painter.galley(at, detail, theme.text_tertiary);
    }
    cut
}

/// What an empty tree says, from the first row of `rect` and wrapped to
/// its width, labelled `id` for screen readers.
pub(crate) fn empty(ui: &Ui, theme: &Theme, rect: Rect, id: Id, text: &str) {
    let left = rect.left() + PAD + 4.0;
    let font = theme.font(theme.body_size);
    let wrap = (rect.right() - PAD - left).max(1.0);
    let galley = ui
        .painter()
        .layout(text.to_owned(), font, theme.text_tertiary, wrap);
    // The first line sits where a first row's label would.
    let first = galley.rows.first().map_or(0.0, |row| row.height());
    let at = pos2(left, rect.top() + (ROW - first) / 2.0);
    let shown = Rect::from_min_size(at, galley.size());
    ui.painter().galley(at, galley, theme.text_tertiary);
    let response = ui.interact(shown, id, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
}
