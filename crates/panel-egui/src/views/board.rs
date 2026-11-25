//! `view.board`: items as cards in columns, one column for each value of
//! a choice field.
//!
//! The `by` prop names the field. Its columns are the values the kind's
//! schema lists for it ([`crate::ViewHost::kind_schema`]), in that order,
//! every one shown even with no card in it; then a column for each value
//! some item holds that the schema doesn't list, so no item is ever left
//! off the board; then [`NONE`], for the items with no value yet, when
//! there are any. A card is the item's name (`caption`, else its title)
//! over the `fields` it is told to show, each as `Label: value`. With an
//! `order` field, the cards of a column are in its order.
//!
//! A click on a card is reported (the item's key). With a pack that edits
//! the `by` field attached (`ctl.field_edit`), a card drags: over another
//! column that column is outlined, and dropped there the card's field is
//! reported edited to the column's value. A drop anywhere else, or on the
//! column the card is in, changes nothing; nothing is dropped into
//! [`NONE`]. A card whose item may not be edited doesn't drag.
//!
//! With a pack that arranges attached (`ctl.arrange`, when the kind keeps
//! an order), a card dropped on another card of its own column is
//! reported as a reorder to that card's place among the items, as a
//! table's row is: the line over the card under the pointer says where it
//! would land.

use egui::{Align, CornerRadius, Layout, Margin, Rect, Response, Sense, Stroke, Ui, vec2};
use panel_spec::schema::humanize;
use panel_spec::slice::{ModelSlice, MutationKind, SliceItem};
use serde_json::Value;

use crate::fields::json_text;
use crate::states;
use crate::theme::Theme;
use crate::view::{ComponentState, FieldEdit, Props, Reorder, ViewComponent, ViewCx, ViewResponse};
use crate::views::{RUNNING_BADGE, busy_items, cell_text, item_title, running_badge};

/// The least a column is wide.
pub const MIN_COLUMN: f32 = 140.0;
/// The most a column is wide.
pub const MAX_COLUMN: f32 = 320.0;
/// The tallest a column's cards get before they scroll, in a board that
/// doesn't fill its pane.
pub const MAX_HEIGHT: f32 = 520.0;
/// The least height a board needs: a column's name over a card or two.
pub const MIN_HEIGHT: f32 = 160.0;
/// The room a column's name takes over its cards.
const HEADER: f32 = 34.0;
/// The space around a column's cards.
const PADDING: i8 = 8;

/// What the column of the items with no value yet is called.
pub const NONE: &str = "None";
/// What a column with no card in it says.
pub const EMPTY_COLUMN: &str = "Nothing here";

/// `view.board`.
pub struct Board;

/// One column of a board.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// The value its cards hold in the board's field; `None` for the
    /// column of the items that hold none.
    pub value: Option<Value>,
    /// What it is called.
    pub label: String,
    /// Its cards, each as its item's place among the items shown.
    pub cards: Vec<usize>,
}

/// The values the schema of `kind` lists for the field `by`, in order.
pub fn listed(schema: Option<&Value>, by: &str) -> Vec<Value> {
    schema
        .and_then(|schema| schema.pointer(&format!("/properties/{by}/enum")))
        .and_then(Value::as_array)
        .map(|values| {
            let values = values.iter().filter(|value| !value.is_null());
            values.cloned().collect()
        })
        .unwrap_or_default()
}

/// The columns of a board of `items` by the field `by`: one for each of
/// the `listed` values, then one for each other value an item holds, then
/// [`NONE`] when an item holds none. With `order`, a column's cards are
/// in that number field's order, the items without it last.
pub fn columns(
    items: &[SliceItem],
    by: &str,
    listed: &[Value],
    order: Option<&str>,
) -> Vec<Column> {
    let column = |value: &Value| Column {
        value: Some(value.clone()),
        label: json_text(value),
        cards: Vec::new(),
    };
    let mut columns: Vec<Column> = listed.iter().map(column).collect();
    let mut unset = Vec::new();
    for (at, item) in items.iter().enumerate() {
        let Some(held) = item.fields.get(by).filter(|value| !value.is_null()) else {
            unset.push(at);
            continue;
        };
        let known = columns
            .iter()
            .position(|column| column.value.as_ref() == Some(held));
        let place = known.unwrap_or_else(|| {
            columns.push(column(held));
            columns.len() - 1
        });
        columns[place].cards.push(at);
    }
    if !unset.is_empty() {
        columns.push(Column {
            value: None,
            label: NONE.to_owned(),
            cards: unset,
        });
    }
    if let Some(order) = order {
        let place = |at: &usize| {
            let place = items[*at].fields.get(order).and_then(Value::as_f64);
            (place.is_none(), place.unwrap_or_default())
        };
        for column in &mut columns {
            column.cards.sort_by(|a, b| {
                let (a, b) = (place(a), place(b));
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
            });
        }
    }
    columns
}

/// How wide each of `count` columns is in `room` with `gap` between them:
/// an equal share, kept between [`MIN_COLUMN`] and [`MAX_COLUMN`].
pub fn column_width(room: f32, gap: f32, count: usize) -> f32 {
    let count = count.max(1) as f32;
    ((room - gap * (count - 1.0)) / count).clamp(MIN_COLUMN, MAX_COLUMN)
}

/// The lines under a card's name: each of `fields` the item holds a value
/// for, as `Label: value`.
pub fn card_lines(item: &SliceItem, fields: &[String]) -> Vec<String> {
    fields
        .iter()
        .filter_map(|field| {
            let value = cell_text(item, field);
            (!value.trim().is_empty()).then(|| format!("{}: {value}", humanize(field)))
        })
        .collect()
}

/// Whether the card of `item` may be dragged to another column of the
/// field `by`: a pack that edits that field is attached, and the item
/// takes the edit.
fn movable(cx: &ViewCx<'_>, item: &SliceItem, by: &str) -> bool {
    let edited = cx
        .needs
        .edit_fields
        .as_ref()
        .is_none_or(|fields| fields.iter().any(|field| field == by));
    cx.needs.edits
        && edited
        && item.policy.permits(MutationKind::SetField)
        && !item.locked.contains_key(by)
}

/// What a card looks like this frame.
struct Look<'a> {
    /// What it is called.
    title: &'a str,
    /// The lines under that.
    lines: &'a [String],
    /// Whether its item is selected.
    chosen: bool,
    /// Whether it is the card being dragged.
    lifted: bool,
    /// Whether some button's work is going on its item.
    running: bool,
}

/// One card, as wide as its column; the rectangle it took.
fn card(ui: &mut Ui, theme: &Theme, look: &Look<'_>) -> Rect {
    let fill = match look.lifted {
        true => theme.raised.gamma_multiply(0.5),
        false => theme.raised,
    };
    let frame = egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0, theme.hairline))
        .corner_radius(theme.radius / 2)
        .inner_margin(Margin::same(PADDING));
    let drawn = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let title = egui::RichText::new(look.title).color(theme.text);
        ui.add(egui::Label::new(title).wrap().selectable(false));
        for line in look.lines {
            let line = egui::RichText::new(line)
                .size(theme.caption_size)
                .color(theme.text_secondary);
            ui.add(egui::Label::new(line).truncate().selectable(false));
        }
    });
    let rect = drawn.response.rect;
    // Ringed inside its edge, so a pick moves nothing.
    if look.chosen {
        ui.painter().rect_stroke(
            rect,
            theme.radius / 2,
            Stroke::new(2.0, theme.accent),
            egui::StrokeKind::Inside,
        );
    }
    if look.running {
        running_badge(ui, theme, rect.right_top() + vec2(-6.0, 6.0));
    }
    rect
}

/// A column's name and, at its end, how many cards it has.
fn header(ui: &mut Ui, theme: &Theme, column: &Column) {
    let size = vec2(ui.available_width(), HEADER - f32::from(PADDING));
    let ended = Layout::right_to_left(Align::Center);
    ui.allocate_ui_with_layout(size, ended, |ui| {
        let count = egui::RichText::new(column.cards.len().to_string())
            .size(theme.caption_size)
            .color(theme.text_tertiary);
        ui.add(egui::Label::new(count).selectable(false));
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let name = egui::RichText::new(&column.label)
                .color(theme.text)
                .strong();
            ui.add(egui::Label::new(name).truncate().selectable(false));
        });
    });
}

/// The name of the card being dragged, beside the pointer.
fn ghost(ui: &Ui, cx: &ViewCx<'_>, title: &str, at: egui::Pos2) {
    let theme = cx.theme;
    let layer = egui::LayerId::new(egui::Order::Tooltip, cx.id.with("lifted"));
    let painter = ui.ctx().layer_painter(layer);
    let font = theme.font(theme.body_size);
    let galley = painter.layout_no_wrap(title.to_owned(), font, theme.text);
    let rect = Rect::from_min_size(at + vec2(12.0, 12.0), galley.size() + vec2(16.0, 10.0));
    let rounding = CornerRadius::same(theme.radius / 2);
    painter.rect_filled(rect, rounding, theme.raised_hover);
    painter.rect_stroke(
        rect,
        rounding,
        Stroke::new(1.0, theme.accent),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + vec2(8.0, 5.0), galley, theme.text);
}

impl ViewComponent for Board {
    fn id(&self) -> &'static str {
        "view.board"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let ModelSlice::Collection { items } = slice else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let theme = cx.theme;
        if items.is_empty() {
            states::empty(ui, theme, cx.empty_hint);
            return ViewResponse::default();
        }
        let by = props.str("by").unwrap_or_default();
        let kind = cx.kind.unwrap_or(&items[0].kind);
        let schema = cx.host.kind_schema(kind);
        let columns = columns(items, by, &listed(schema.as_ref(), by), props.str("order"));
        let (caption, fields) = (props.str("caption"), props.strings("fields"));
        let titles: Vec<String> = items
            .iter()
            .map(|item| {
                let named = caption.map(|field| cell_text(item, field));
                named
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| item_title(item))
            })
            .collect();
        let gap = theme.gap;
        let width = column_width(ui.available_width(), gap, columns.len());
        crate::view::keep_least_height(ui, cx, MIN_HEIGHT);
        let room = ui.available_height();
        let most = match cx.fill && room.is_finite() {
            true => room.max(MIN_HEIGHT),
            false => MAX_HEIGHT,
        };
        let busy = busy_items(cx);
        // The card being dragged, as its item's place, and its column.
        let lifted = state
            .get("drag")
            .and_then(Value::as_str)
            .and_then(|key| items.iter().position(|item| item.key == key));
        let from = lifted.and_then(|place| {
            columns
                .iter()
                .position(|column| column.cards.contains(&place))
        });
        let pointer = ui.ctx().pointer_latest_pos();
        let mut out = ViewResponse::default();
        let mut started = None;
        let mut dropped = None;
        let mut target = None;
        // The card of the lifted one's own column under the pointer, as
        // its item's place: where a drop would put the lifted one.
        let mut beside = None;
        egui::ScrollArea::horizontal()
            .id_salt(cx.id.with("board"))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                // Each column's background, painted once every column's
                // height is known, and where the column stands.
                let mut backs = Vec::new();
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (at, column) in columns.iter().enumerate() {
                        let back = ui.painter().add(egui::Shape::Noop);
                        let layout = Layout::top_down(Align::Min);
                        let drawn = ui.allocate_ui_with_layout(vec2(width, most), layout, |ui| {
                            ui.set_width(width);
                            let padded = egui::Frame::NONE.inner_margin(Margin::same(PADDING));
                            padded.show(ui, |ui| {
                                header(ui, theme, column);
                                egui::ScrollArea::vertical()
                                    .id_salt(cx.id.with(("column", at)))
                                    .max_height(most - HEADER)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = gap;
                                        if column.cards.is_empty() {
                                            let none = egui::RichText::new(EMPTY_COLUMN)
                                                .size(theme.caption_size)
                                                .color(theme.text_tertiary);
                                            ui.add(egui::Label::new(none).selectable(false));
                                        }
                                        for place in &column.cards {
                                            let item = &items[*place];
                                            let title = &titles[*place];
                                            let chosen = cx.selected.contains(&item.key);
                                            let running = busy.contains(&item.key);
                                            let look = Look {
                                                title,
                                                lines: &card_lines(item, &fields),
                                                chosen,
                                                lifted: lifted == Some(*place),
                                                running,
                                            };
                                            let rect = card(ui, theme, &look);
                                            let ordered = cx.needs.reorder
                                                && item.policy.permits(MutationKind::SetField);
                                            let over = pointer.is_some_and(|at| rect.contains(at));
                                            if over && from == Some(at) && lifted != Some(*place) {
                                                beside = Some((*place, rect));
                                            }
                                            let sense = match movable(cx, item, by) || ordered {
                                                true => Sense::click_and_drag(),
                                                false => Sense::click(),
                                            };
                                            let id = cx.id.with(("card", &item.key));
                                            let response = ui.interact(rect, id, sense);
                                            let name = match running {
                                                true => format!("{title} ({RUNNING_BADGE})"),
                                                false => title.clone(),
                                            };
                                            response.widget_info(move || {
                                                egui::WidgetInfo::selected(
                                                    egui::Role::Button,
                                                    true,
                                                    chosen,
                                                    &name,
                                                )
                                            });
                                            report(&response, item, &mut out);
                                            if response.drag_started() {
                                                started = Some(item.key.clone());
                                            }
                                            if response.drag_stopped() {
                                                dropped = Some(item.key.clone());
                                            }
                                        }
                                    });
                            });
                        });
                        backs.push((back, drawn.response.rect));
                    }
                });
                // Every column is a place to drop for its whole height,
                // the tallest's.
                let bottom = backs
                    .iter()
                    .map(|(_, rect)| rect.bottom())
                    .fold(f32::MIN, f32::max);
                let zones: Vec<Rect> = backs
                    .iter()
                    .map(|(_, rect)| Rect::from_min_max(rect.min, egui::pos2(rect.right(), bottom)))
                    .collect();
                // Where the lifted card would land: the column under the
                // pointer, when it has a value and the card isn't in it.
                target = pointer
                    .and_then(|at| zones.iter().position(|zone| zone.contains(at)))
                    .filter(|at| from.is_some_and(|from| from != *at))
                    .filter(|at| columns[*at].value.is_some())
                    .filter(|_| lifted.is_some_and(|place| movable(cx, &items[place], by)));
                let rounding = CornerRadius::same(theme.radius);
                for (at, ((back, _), zone)) in backs.iter().zip(&zones).enumerate() {
                    let edge = match target == Some(at) {
                        true => Stroke::new(2.0, theme.accent),
                        false => Stroke::NONE,
                    };
                    let shape = egui::epaint::RectShape::new(
                        *zone,
                        rounding,
                        theme.inset,
                        edge,
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().set(*back, shape);
                }
            });
        if let (Some(place), Some(at)) = (lifted, pointer) {
            ghost(ui, cx, &titles[place], at);
        }
        if let Some(key) = started {
            *state = serde_json::json!({ "drag": key });
        }
        // Dropped on a card of its own column, it takes that card's place.
        let landing = beside.filter(|_| cx.needs.reorder && target.is_none());
        if let Some((_, rect)) = landing {
            let line = Stroke::new(2.0, theme.accent);
            ui.painter().hline(rect.x_range(), rect.top() - 3.0, line);
        }
        if let Some(key) = dropped {
            out.reorder = landing.map(|(to, _)| Reorder {
                key: key.clone(),
                to,
            });
            let to = target.and_then(|to| columns[to].value.clone());
            out.edits.extend(to.map(|value| FieldEdit {
                item: key,
                path: format!("/{by}"),
                value,
            }));
            *state = Value::Null;
        }
        out
    }
}

/// Report a click on, and the pointer over, the card of `item`.
fn report(response: &Response, item: &SliceItem, out: &mut ViewResponse) {
    if response.clicked() {
        out.clicked = Some(item.key.clone());
    }
    if response.hovered() {
        out.hovered = Some(item.key.clone());
    }
}

#[cfg(test)]
mod tests;
