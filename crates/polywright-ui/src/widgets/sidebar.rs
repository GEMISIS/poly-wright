//! The sidebar's own pieces: a section's header, the divider two stacked
//! sections are resized by, and a row of a tree drawn the way pipeui's
//! tree element draws its rows ([`pipeui_egui::tree_look`]), so a file
//! browser and a panel's tree look the same.
//!
//! ```ignore
//! if section_header(ui, ("Files", "Project files"), open, width).clicked() { open = !open; }
//! let divider = splitter(ui, rect, id, "Resize Files");
//! let row = file_row(ui, &theme, id, FileRow { row, open, selected, focused });
//! ```

use eframe::egui::{
    Color32, CornerRadius, CursorIcon, Id, Rect, Response, Role, Sense, Stroke, TextWrapMode, Ui,
    Vec2, WidgetInfo, WidgetText, pos2, vec2,
};
use pipeui_egui::Theme;
use pipeui_egui::tree_look::{self, Look, Row};

use super::pipe::PipeControls;
use super::{blend, ease, focus_ring, hand};
use crate::icons::{self, Icon};
use crate::theme::{Text, colors, radius};

/// A section header's height.
pub const SECTION_HEADER: f32 = 28.0;

/// A tree row's height in the sidebar: a little taller than a panel's
/// tree, for the sidebar's looser rhythm.
pub const FILE_ROW: f32 = 26.0;

/// How far either side of a [`splitter`]'s line it takes the pointer.
const GRIP: f32 = 4.0;

/// A section's header, `width` points wide: a chevron that turns as the
/// section opens, and its `label` in small spaced capitals; `name` is what
/// screen readers and tests call it. Clicking it opens or folds the
/// section.
pub fn section_header(
    ui: &mut Ui,
    (label, name): (&str, &str),
    open: bool,
    width: f32,
) -> Response {
    let p = colors(ui);
    let size = vec2(width, SECTION_HEADER);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, open, name));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(open));
    let ease = ease(ui, &response);
    let corner = CornerRadius::same(radius::CONTROL);
    let fill = blend(
        ease,
        Color32::TRANSPARENT,
        p.raised_hover.gamma_multiply(0.7),
        p.raised_hover,
    );
    ui.painter().rect_filled(rect, corner, fill);
    focus_ring(ui, &response, rect, corner);
    let color = p.text_tertiary.lerp_to_gamma(p.text_secondary, ease.hover);
    let chevron = match open {
        true => Icon::ChevronDown,
        false => Icon::ChevronRight,
    };
    let at = Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), Vec2::splat(12.0));
    icons::paint(ui.painter(), at, chevron, color);
    let galley = WidgetText::from(Text::Label.color(label, color)).into_galley(
        ui,
        Some(TextWrapMode::Extend),
        f32::INFINITY,
        Text::Label.font(),
    );
    let text = pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(text, galley, color);
    hand(ui, response)
}

/// A divider across `rect`'s middle between two stacked sections, named
/// `name`, dragged to share the room between them: a hairline, the accent
/// under the pointer and while dragged, and the up-and-down pointer.
pub fn splitter(ui: &mut Ui, rect: Rect, id: Id, name: &str) -> Response {
    let p = colors(ui);
    let y = rect.center().y;
    let grip = Rect::from_x_y_ranges(rect.x_range(), (y - GRIP)..=(y + GRIP));
    let response = ui.interact(grip, id, Sense::drag());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Splitter, enabled, name));
    let active = response.hovered() || response.dragged();
    let color = match active {
        true => p.accent.gamma_multiply(0.8),
        false => p.hairline,
    };
    let width = if active { 2.0 } else { 1.0 };
    ui.painter()
        .hline(rect.x_range(), y.round() + 0.5, Stroke::new(width, color));
    response.on_hover_cursor(CursorIcon::ResizeVertical)
}

/// What a [`file_row`] shows.
#[derive(Debug, Clone, Copy)]
pub struct FileRow<'a> {
    /// Its label, depth, folder, icon, detail and badge.
    pub row: Row<'a>,
    /// Whether it is an open folder.
    pub open: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether its tree has the keyboard.
    pub focused: bool,
}

/// One row of a tree, [`FILE_ROW`] tall, kept under `id` so its menus and
/// confirmations stay with it as rows come and go: indent guides, a
/// folder's chevron, its icon tinted by kind, and its label, over a tint
/// under the pointer or when selected. A label cut to fit shows whole in
/// its tooltip.
pub fn file_row(ui: &mut Ui, theme: &Theme, id: Id, spec: FileRow<'_>) -> Response {
    let size = vec2(ui.available_width(), FILE_ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    let row = spec.row;
    let enabled = ui.is_enabled();
    response
        .widget_info(|| WidgetInfo::selected(Role::TreeItem, enabled, spec.selected, row.label));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_level(row.depth + 1);
        if row.folder {
            node.set_expanded(spec.open);
        }
    });
    let look = Look {
        open: spec.open,
        selected: spec.selected,
        hovered: response.hovered(),
        focused: spec.focused,
        icons: true,
    };
    let cut = tree_look::paint(ui, &PipeControls, theme, rect, &row, look);
    let response = hand(ui, response);
    match cut {
        true => response.on_hover_text(row.label),
        false => response,
    }
}
