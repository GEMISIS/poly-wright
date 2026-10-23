//! The layout elements: column, row, grid, card, split, scroll, tabs and
//! divider.

use egui::{Align, CursorIcon, Layout, Margin, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use pipeui_core::payload::Payload;
use serde_json::{Value, json};

use pipeui_core::doc::Element;

use crate::decode;
use crate::elements::{Cx, El, child_pointer, element};
use crate::theme::Theme;

/// The divider a split is dragged by, in points.
pub const HANDLE: f32 = 6.0;
/// A split's height when its space has no end (on a page that scrolls):
/// a vertical split's, and the most a side-by-side pane offers a child that
/// fills.
pub const SPLIT_HEIGHT: f32 = 400.0;

/// The space between children: the `gap` prop, or the theme's.
fn gap(el: &El<'_>, cx: &Cx<'_>) -> f32 {
    el.f64("gap").map_or(cx.host.theme().gap, |gap| gap as f32)
}

/// How much room a kind of element wants around it in a stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Weight {
    /// A line of controls or text: the plain gap.
    Line,
    /// A canvas: a toolbar's group gap above it.
    Canvas,
    /// A block (card, split, table...): the section gap around it.
    Block,
    /// A section heading: a section gap above, and close to what it
    /// titles below.
    Heading,
}

/// The style of the text `element` is, or starts with when a row.
fn lead_style(element: &Element) -> Option<&str> {
    let text = match element.kind.as_str() {
        "row" => element
            .children
            .first()
            .filter(|first| first.kind == "text"),
        "text" => Some(element),
        _ => None,
    };
    text.and_then(|text| decode::prop_str(text, "style"))
}

/// What `element` wants around it in a stack. A page title (alone, or
/// leading a row of actions) stands apart from what follows; a section
/// heading sits close to what it titles and apart from what came before.
fn weight(element: &Element) -> Weight {
    match lead_style(element) {
        Some("title") if element.kind == "row" => return Weight::Block,
        Some("title" | "heading") => return Weight::Heading,
        _ => {}
    }
    match element.kind.as_str() {
        "raster" | "animation" | "tile_grid" | "lanes" | "live_view" => Weight::Canvas,
        "card" | "split" | "grid" | "table" | "chart" | "graph" | "tree" | "log" | "form"
        | "tabs" | "code" | "scroll" | "image" | "video" | "model3d" | "webview" => Weight::Block,
        _ => Weight::Line,
    }
}

/// The space between two stacked kinds: `base`, or more when either is a
/// canvas or a block, so sections and groups read as separate things.
pub fn stack_gap(above: &Element, below: &Element, base: f32, theme: &Theme) -> f32 {
    let after = |element: &Element| match weight(element) {
        Weight::Line => base,
        Weight::Canvas => theme.group_gap,
        Weight::Block => theme.section_gap,
        Weight::Heading => theme.field_gap,
    };
    let before = |element: &Element| match weight(element) {
        Weight::Heading => theme.section_gap,
        _ => after(element),
    };
    base.max(after(above)).max(before(below))
}

/// The space between two neighbours in a row: `base` between kin (the
/// buttons of one group), a group gap between kinds (tools, palette,
/// actions, status).
pub fn row_gap(left: &str, right: &str, base: f32, theme: &Theme) -> f32 {
    match left == right {
        true => base,
        false => base.max(theme.group_gap),
    }
}

/// The kinds a row of only these is one line of controls, centred on it.
const LINE_KINDS: [&str; 7] = [
    "text",
    "button",
    "badge",
    "segmented",
    "toggle",
    "select",
    "progress",
];

/// Children top to bottom, each pair a [`stack_gap`] apart.
fn stack(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, base: f32) {
    let theme = cx.host.theme().clone();
    ui.spacing_mut().item_spacing.y = base;
    let kids = &el.element.children;
    for (index, child) in kids.iter().enumerate() {
        if let Some(above) = index.checked_sub(1).map(|at| &kids[at]) {
            let want = stack_gap(above, child, base, &theme);
            ui.add_space((want - base).max(0.0));
        }
        element(ui, child, &child_pointer(el.pointer, index), cx);
    }
}

/// The cross-axis alignment an `align` prop names, and whether to stretch.
pub fn align(name: Option<&str>) -> (Align, bool) {
    match name {
        Some("center") => (Align::Center, false),
        Some("end") => (Align::Max, false),
        Some("stretch") => (Align::Min, true),
        _ => (Align::Min, false),
    }
}

/// Children top to bottom.
pub(crate) fn column(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let gap = gap(el, cx);
    let (cross, stretch) = align(el.str("align"));
    let layout = Layout::top_down(cross).with_cross_justify(stretch);
    ui.with_layout(layout, |ui| stack(ui, el, cx, gap));
}

/// Children left to right, wrapping onto more lines when narrow; with
/// `wrap: false`, on one line that scrolls sideways inside the row.
///
/// The row takes only the height its children need, as egui's
/// `horizontal_wrapped` does: it starts one control tall and grows, so a
/// centred or stretched row on a page that scrolls is never as tall as the
/// page. A stretched row starts as tall as it was last frame at this width,
/// so every child stretches to its tallest sibling.
pub(crate) fn row(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let gap = gap(el, cx);
    let theme = cx.host.theme().clone();
    // One line of controls and text sits on a common centre line.
    let line = el.element.children.len() > 1
        && el
            .element
            .children
            .iter()
            .all(|child| LINE_KINDS.contains(&child.kind.as_str()));
    let (cross, stretch) = match el.str("align") {
        None if line => (Align::Center, false),
        name => align(name),
    };
    let wrap = el.bool("wrap", true);
    let layout = Layout::left_to_right(cross)
        .with_cross_justify(stretch)
        .with_main_wrap(wrap);
    let tall = el.id().with("row-height");
    let widths = el.id().with("child-widths");
    let mut draw = |ui: &mut Ui| {
        let width = ui.available_size_before_wrap().x;
        let line = ui.spacing().interact_size.y;
        let height = match stretch {
            true => remembered(ui, tall, width).unwrap_or(line),
            false => line,
        };
        let drawn = ui
            .allocate_ui_with_layout(vec2(width, height), layout, |ui| {
                ui.spacing_mut().item_spacing = vec2(gap, gap);
                let kids = &el.element.children;
                // Controls squeeze into what is left of a line rather than
                // wrapping, so a child that took more than is left last
                // frame starts the next line instead.
                let known: Vec<f32> = ui.data(|data| data.get_temp(widths)).unwrap_or_default();
                let mut now = vec![0.0; kids.len()];
                for (index, child) in kids.iter().enumerate() {
                    // The space after this child, by what comes next.
                    if let Some(next) = kids.get(index + 1) {
                        let apart = row_gap(&child.kind, &next.kind, gap, &theme);
                        ui.spacing_mut().item_spacing.x = apart;
                    }
                    let (start, right) = (ui.max_rect().left(), ui.max_rect().right());
                    let wide = known.get(index).copied().unwrap_or(0.0);
                    let at = ui.cursor().left();
                    if wrap && at > start + 0.5 && at + wide > right + 0.5 {
                        ui.end_row();
                    }
                    let (before, top) = (ui.cursor().left(), ui.cursor().top());
                    element(ui, child, &child_pointer(el.pointer, index), cx);
                    // A child the layout wrapped itself starts a line: its
                    // width is from the line's start. Remembering it keeps
                    // the next frame from drawing it on the old line.
                    let from = match (ui.cursor().top() - top).abs() < 1.0 {
                        true => before,
                        false => start,
                    };
                    now[index] = (ui.cursor().left() - from - ui.spacing().item_spacing.x).max(0.0);
                }
                if now.iter().zip(&known).any(|(a, b)| (a - b).abs() > 0.5)
                    || known.len() != now.len()
                {
                    ui.data_mut(|data| data.insert_temp(widths, now));
                    ui.ctx().request_repaint();
                }
            })
            .response
            .rect
            .height();
        if stretch && (drawn - height).abs() > 0.5 {
            ui.data_mut(|data| data.insert_temp(tall, (width, drawn)));
            ui.ctx().request_repaint();
        }
    };
    match wrap {
        true => draw(ui),
        false => {
            egui::ScrollArea::horizontal()
                .id_salt(el.id().with("across"))
                .auto_shrink([true, true])
                .show(ui, draw);
        }
    }
}

/// The height a stretched row at `id` took last frame, when it was `width`
/// wide then too.
fn remembered(ui: &Ui, id: egui::Id, width: f32) -> Option<f32> {
    let (was, height) = ui.data(|data| data.get_temp::<(f32, f32)>(id))?;
    ((was - width).abs() <= 0.5).then_some(height)
}

/// Children in equal columns, row by row, each laid out as wide as its
/// cell and cut off at its edge.
pub(crate) fn grid(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let gap = gap(el, cx);
    let asked = el.f64("columns").unwrap_or(1.0).clamp(1.0, 12.0) as usize;
    let kids = &el.element.children;
    let width = ui.available_width();
    let least = el
        .f64("min_cell")
        .map_or(cx.host.theme().grid_min_cell, |least| least as f32);
    let columns = columns_that_fit(asked, width, gap, least);
    let cell = ((width - gap * (columns - 1) as f32) / columns as f32).max(0.0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for (row, chunk) in kids.chunks(columns).enumerate() {
            let space = ui.available_rect_before_wrap();
            let mut height = 0.0_f32;
            for (at, child) in chunk.iter().enumerate() {
                let index = row * columns + at;
                let left = space.left() + at as f32 * (cell + gap);
                let rect = Rect::from_min_size(pos2(left, space.top()), vec2(cell, space.height()));
                let builder = UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min))
                    .id_salt((el.key, index));
                let mut pane = ui.new_child(builder);
                let clip = Rect::from_x_y_ranges(rect.x_range(), pane.clip_rect().y_range());
                pane.shrink_clip_rect(clip);
                element(&mut pane, child, &child_pointer(el.pointer, index), cx);
                height = height.max(pane.min_rect().height());
            }
            ui.advance_cursor_after_rect(Rect::from_min_size(space.min, vec2(width, height)));
        }
    });
}

/// How many of the `asked` columns fit in `width` with cells at least
/// `least` wide: fewer columns rather than narrower cells, but always one.
pub fn columns_that_fit(asked: usize, width: f32, gap: f32, least: f32) -> usize {
    let fit = ((width + gap) / (least + gap).max(1.0)).floor();
    (fit.max(1.0) as usize).min(asked.max(1))
}

/// A framed box with an optional title the user may fold it by.
pub(crate) fn card(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let collapsible = el.bool("collapsible", false);
    let folded = collapsible
        && cx
            .state(el.key)
            .collapsed
            .unwrap_or_else(|| el.bool("collapsed", false));
    egui::Frame::NONE
        .fill(theme.raised)
        .stroke(Stroke::new(1.0, theme.hairline))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(theme.card_padding.round() as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Last resort: what still runs wider than the card is cut off at
            // its edge, never widening the card.
            let edge = ui.max_rect();
            ui.shrink_clip_rect(Rect::from_x_y_ranges(
                edge.x_range(),
                ui.clip_rect().y_range(),
            ));
            stacked(ui, |ui| {
                ui.spacing_mut().item_spacing.y = theme.gap;
                let title = el.str("title").unwrap_or_default();
                let titled = collapsible || !title.is_empty();
                if collapsible {
                    if disclosure(ui, cx, title, folded) {
                        cx.state(el.key).collapsed = Some(!folded);
                    }
                } else if !title.is_empty() {
                    let text = egui::RichText::new(title)
                        .size(theme.heading_size)
                        .color(theme.text);
                    ui.label(text);
                }
                if !folded {
                    if titled {
                        // The body sits a field gap under its title.
                        ui.add_space((theme.field_gap - theme.gap).max(0.0));
                    }
                    stack(ui, el, cx, theme.gap);
                }
            });
        });
}

/// A collapsible card's heading: a chevron (right while folded, down while
/// open) before `title`, all of it the control that folds the card. Whether
/// it was pressed.
fn disclosure(ui: &mut Ui, cx: &Cx<'_>, title: &str, folded: bool) -> bool {
    let theme = cx.host.theme();
    let text = egui::RichText::new(title)
        .size(theme.heading_size)
        .color(theme.text);
    let label = egui::Label::new(text).sense(Sense::click());
    let side = theme.heading_size;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme.label_gap;
        let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
        let name = if folded {
            "chevron-right"
        } else {
            "chevron-down"
        };
        cx.host
            .controls()
            .icon(ui.painter(), rect, name, theme.text_secondary);
        ui.add(label).clicked()
    })
    .inner
}

/// Draw `add` top to bottom from the left, whatever layout `ui` has: what
/// a framed element (card, code, badge) shows inside its frame, which would
/// otherwise take a centred or stretched row's layout and its height.
pub(crate) fn stacked<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let builder = UiBuilder::new().layout(Layout::top_down(Align::Min));
    ui.scope_builder(builder, add).inner
}

/// Two panes with a draggable divider between them.
pub(crate) fn split(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let vertical = el.str("direction") == Some("vertical");
    let ratio = cx
        .state(el.key)
        .ratio
        .or_else(|| el.f64("ratio").map(|ratio| ratio as f32))
        .unwrap_or(0.5)
        .clamp(0.1, 0.9);
    let space = ui.available_rect_before_wrap();
    let width = space.width();
    // The panes keep a group gap of their own on each side of the divider.
    let pad = cx.host.theme().group_gap;
    let gutter = HANDLE + 2.0 * pad;
    // Side by side, panes too narrow to hold their content stack instead,
    // the second under the first, rather than being cut off.
    let narrowest = (width - gutter) * ratio.min(1.0 - ratio);
    if !vertical && narrowest < SPLIT_MIN_PANE {
        stacked_panes(ui, el, cx, pad);
        return;
    }
    // Finite either way, so a pane's `fill` child takes the pane's height
    // rather than an endless one.
    let height = finite_or(space.height(), SPLIT_HEIGHT);
    let total = if vertical { height } else { width } - gutter;
    let first = total * ratio;
    let bottom = space.top() + height;
    let (first_rect, handle, second_rect) = if vertical {
        let top = Rect::from_min_size(space.min, vec2(width, first));
        let handle =
            Rect::from_min_size(pos2(space.left(), top.bottom() + pad), vec2(width, HANDLE));
        let rest = Rect::from_min_max(
            pos2(space.left(), handle.bottom() + pad),
            pos2(space.right(), bottom),
        );
        (top, handle, rest)
    } else {
        let left = Rect::from_min_size(space.min, vec2(first, height));
        let handle = Rect::from_min_size(pos2(left.right() + pad, space.top()), vec2(HANDLE, 0.0));
        let right = Rect::from_min_max(
            pos2(handle.right() + pad, space.top()),
            pos2(space.right(), bottom),
        );
        (left, handle, right)
    };
    let mut used = 0.0_f32;
    for (index, rect) in [first_rect, second_rect].into_iter().enumerate() {
        let Some(child) = el.element.children.get(index) else {
            continue;
        };
        let mut pane = ui.new_child(UiBuilder::new().max_rect(rect).id_salt((el.key, index)));
        // Side by side, a pane taller than its share grows the split
        // rather than being cut off.
        let clip = match vertical {
            true => rect,
            false => Rect::from_x_y_ranges(rect.x_range(), pane.clip_rect().y_range()),
        };
        pane.shrink_clip_rect(clip);
        element(&mut pane, child, &child_pointer(el.pointer, index), cx);
        used = used.max(pane.min_rect().height());
    }
    let height = if vertical { height } else { used };
    let handle = if vertical {
        handle
    } else {
        Rect::from_min_size(handle.min, vec2(HANDLE, height))
    };
    let response = ui
        .interact(handle, el.id().with("handle"), Sense::drag())
        .on_hover_cursor(if vertical {
            CursorIcon::ResizeVertical
        } else {
            CursorIcon::ResizeHorizontal
        });
    let theme = cx.host.theme();
    let line = if response.hovered() || response.dragged() {
        theme.accent
    } else {
        theme.hairline
    };
    ui.painter().rect_filled(handle.shrink(2.0), 1.0, line);
    if response.dragged() {
        let delta = response.drag_delta();
        let moved = if vertical { delta.y } else { delta.x };
        cx.state(el.key).ratio = Some(((first + moved) / total).clamp(0.1, 0.9));
    }
    ui.advance_cursor_after_rect(Rect::from_min_size(space.min, vec2(width, height)));
}

/// The narrowest a side-by-side pane gets before its split stacks them.
pub const SPLIT_MIN_PANE: f32 = 180.0;

/// A split's panes one under the other, a group gap apart.
fn stacked_panes(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, gap: f32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = gap;
        for (index, child) in el.element.children.iter().enumerate() {
            element(ui, child, &child_pointer(el.pointer, index), cx);
        }
    });
}

/// `value` when it is finite, else `fallback`.
pub fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// Children that scroll past `max_height`.
pub(crate) fn scroll(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let max = el.f64("max_height").map_or(f32::INFINITY, |max| max as f32);
    egui::ScrollArea::vertical()
        .id_salt(el.id())
        .max_height(max)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let gap = gap(el, cx);
            stack(ui, el, cx, gap);
        });
}

/// One child at a time, picked by a row of tabs.
pub(crate) fn tabs(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let labels = decode::prop_strings(el.element, "labels");
    let last = el.element.children.len().max(1) - 1;
    let from_port = cx
        .value(el.node, "selected")
        .and_then(|payload| tab_index(payload, &labels));
    let mut selected = cx.state(el.key).tab.or(from_port).unwrap_or(0).min(last);
    let response = cx.host.controls().tabs(ui, el.id(), &labels, &mut selected);
    if response.changed() {
        cx.state(el.key).tab = Some(selected);
        let label = labels.get(selected).cloned().unwrap_or_default();
        let hit = json!({"index": selected, "label": label});
        cx.emit(el.node, "selected", Payload::json(&hit));
        cx.pointer(ui, el.node, "click", Some(hit));
    }
    if let Some(child) = el.element.children.get(selected) {
        element(ui, child, &child_pointer(el.pointer, selected), cx);
    }
}

/// The tab a `selected` payload names: an index, or a label.
pub fn tab_index(payload: &Payload, labels: &[String]) -> Option<usize> {
    match payload.as_json() {
        Ok(Value::Number(number)) => number.as_u64().map(|at| at as usize),
        Ok(Value::Object(map)) => map
            .get("index")
            .and_then(Value::as_u64)
            .map(|at| at as usize),
        _ => {
            let label = decode::text_of(payload);
            labels.iter().position(|have| *have == label)
        }
    }
}

/// A thin line.
pub(crate) fn divider(ui: &mut Ui, _el: &El<'_>, _cx: &mut Cx<'_>) {
    ui.separator();
}
