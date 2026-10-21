//! A row of a tree, as pipeui's tree element draws one: a hairline guide
//! per level it is indented, a disclosure chevron that turns as it opens,
//! and the row's own content beside it, over a tint under the pointer.
//!
//! ```text
//! v Builder           Running
//! | > build           Running   check . reading the project
//! | v docs            Done
//! | |   reviewer      Done
//! ```

use std::f32::consts::FRAC_PI_2;

use eframe::egui::{
    Align, Color32, CornerRadius, Layout, Rect, Response, Role, Sense, Stroke, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};

use super::layout::paint_chevron;
use super::{blend, ease, focus_ring, hand};
use crate::theme::{colors, motion};

/// How far each level of a tree is indented.
pub const INDENT: f32 = 14.0;

/// The space at a row's left end.
const PAD: f32 = 4.0;

/// The chevron's square.
const CHEVRON: f32 = 14.0;

/// The space between the chevron and the row's content.
const GAP: f32 = 6.0;

/// The height of a row's first line, which the chevron is centred on.
pub const LINE: f32 = 24.0;

/// What a [`tree_row`] is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeRow<'a> {
    /// What makes it unique among its tree's rows, such as its item's id.
    pub key: &'a str,
    /// What screen readers call it.
    pub name: &'a str,
    /// How deep it is: 0 for a root.
    pub depth: usize,
    /// Whether it is open.
    pub open: bool,
    /// Its height: [`LINE`] for one line, more for a row that says more.
    pub height: f32,
}

/// How far the content of a row `depth` levels deep starts from its left
/// edge: what is under an open row lines up with its children's chevrons.
pub fn indent(depth: usize) -> f32 {
    PAD + depth as f32 * INDENT
}

/// The guides of the levels above `depth`, down the whole of `rect`, for
/// what is drawn under an open row so they run on unbroken.
pub fn guides(ui: &Ui, rect: Rect, depth: usize) {
    let stroke = Stroke::new(1.0, colors(ui).hairline);
    for level in 0..depth {
        let x = (rect.left() + indent(level) + CHEVRON / 2.0).round() + 0.5;
        ui.painter().vline(x, rect.y_range(), stroke);
    }
}

/// One row of a tree: guides for its depth, a chevron that turns as it
/// opens, and `add`'s content beside it, laid out top down. A click or
/// Enter anywhere on the row outside a control `add` draws toggles it, as
/// the response says; screen readers hear a tree item at its level,
/// expanded or not.
pub fn tree_row(ui: &mut Ui, row: TreeRow<'_>, add: &mut dyn FnMut(&mut Ui)) -> Response {
    let p = colors(ui);
    let size = vec2(ui.available_width(), row.height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = ui.make_persistent_id(("tree-row", row.key));
    let response = ui.interact(rect, id, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::TreeItem, enabled, row.name));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_level(row.depth + 1);
        node.set_expanded(row.open);
    });
    let ease = ease(ui, &response);
    let tint = blend(ease, Color32::TRANSPARENT, p.raised_hover, p.hairline);
    let corner = CornerRadius::same(4);
    ui.painter().rect_filled(rect, corner, tint);
    focus_ring(ui, &response, rect, corner);
    guides(ui, rect, row.depth);
    let left = rect.left() + indent(row.depth);
    let at = pos2(left + CHEVRON / 2.0, rect.top() + LINE / 2.0);
    let chevron = Rect::from_center_size(at, Vec2::splat(CHEVRON));
    let turn = ui
        .ctx()
        .animate_bool_with_time(id.with("open"), row.open, motion::HOVER);
    let color = p.text_tertiary.lerp_to_gamma(p.text, ease.hover);
    paint_chevron(ui, chevron, turn * FRAC_PI_2, color);
    let content = Rect::from_min_max(pos2(chevron.right() + GAP, rect.top()), rect.max);
    let layout = Layout::top_down(Align::Min);
    ui.scope_builder(UiBuilder::new().max_rect(content).layout(layout), |ui| {
        add(ui);
    });
    hand(ui, response)
}
