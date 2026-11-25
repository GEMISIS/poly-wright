//! The view components of the catalog this crate draws: one
//! [`ViewComponent`] per catalog id, plus the small things they share.
//!
//! The media views (image canvas, sprite sheet, animation, tile grid,
//! lanes, audio, video, 3D model, preview frame, web) are in
//! [`crate::media`] and listed here too.

mod board;
mod chart;
mod chart_plot;
mod diagram;
mod document;
pub mod file;
pub mod flow;
mod form;
mod gallery;
mod graph;
pub(crate) mod log;
pub(crate) mod status;
mod table;
mod table_file;
mod text_doc;
mod tree;

use egui::{Margin, Response, Sense, Stroke, Ui, vec2};
use panel_spec::slice::{PartStatus, SliceItem, SlicePart};
use serde_json::Value;

use crate::media::{aspect, contained, picture_size};
use crate::theme::Theme;
use crate::view::{
    ComponentState, FrameRequest, Props, Reorder, SurfaceKind, ViewComponent, ViewCx, ViewResponse,
};

pub use board::Board;
pub use chart::Chart;
pub use diagram::Diagram;
pub use document::Document;
pub use file::FileView;
pub use form::{FieldGrid, ItemCard};
pub use gallery::Gallery;
pub use graph::GraphView;
pub use log::Log;
pub use status::{AgentStatus, Command};
pub use table::{Table, cell as cell_text};
pub use table_file::TableFile;
pub use text_doc::{TextDoc, TextFormat, formats as text_formats};
pub use tree::Tree;

/// Every view this crate draws.
pub fn builtin() -> Vec<Box<dyn ViewComponent>> {
    let mut all: Vec<Box<dyn ViewComponent>> = vec![
        Box::new(FieldGrid),
        Box::new(ItemCard),
        Box::new(Table),
        Box::new(Gallery),
        Box::new(TextDoc),
        Box::new(Tree),
        Box::new(Chart),
        Box::new(Log),
        Box::new(GraphView),
        Box::new(Diagram),
        Box::new(AgentStatus),
        Box::new(Command),
        Box::new(FileView),
        Box::new(Board),
        Box::new(TableFile),
        Box::new(Document),
    ];
    all.extend(crate::media::views());
    all
}

/// Field names that title an item, in the order they are tried.
pub const TITLE_FIELDS: [&str; 4] = ["title", "name", "label", "summary"];

/// What to call an item: its title-like field, else the id half of its key.
pub fn item_title(item: &SliceItem) -> String {
    TITLE_FIELDS
        .iter()
        .filter_map(|name| item.fields.get(*name).and_then(Value::as_str))
        .find(|text| !text.trim().is_empty())
        .map_or_else(
            || {
                item.key
                    .split_once('/')
                    .map_or(item.key.as_str(), |(_, id)| id)
                    .to_owned()
            },
            str::to_owned,
        )
}

/// The keys of `items` as the list `component` (with `props`) shows them,
/// in its order: what a selection it feeds can take, and its `first`. A
/// list with `extensions` shows only those files; a tree shows its folders
/// first, each by name (live run 7's Build & Playtest, a tree of the
/// project's code, opened on the README it didn't list).
pub fn shown_keys(component: Option<&str>, items: &[SliceItem], props: &Props<'_>) -> Vec<String> {
    let kept = with_extensions(items, props);
    match component {
        Some("view.tree") => tree::rows(&tree::build(&kept, props.str("path")), &[])
            .into_iter()
            .filter_map(|row| row.key)
            .collect(),
        _ => kept.into_iter().map(|item| item.key).collect(),
    }
}

/// The items of `items` whose file has one of the `extensions` prop's
/// extensions (`[gd, tscn]`, with or without the dot, in any case), by its
/// `path` field, else its `name`, else its key; all of them when the prop
/// names none. A list of a project's files for its code shows its code,
/// not its pictures and sounds.
pub fn with_extensions(items: &[SliceItem], props: &Props<'_>) -> Vec<SliceItem> {
    let wanted: Vec<String> = props
        .strings("extensions")
        .iter()
        .map(|ext| ext.trim_start_matches('.').to_ascii_lowercase())
        .collect();
    if wanted.is_empty() {
        return items.to_vec();
    }
    let named = |item: &SliceItem| {
        let field = ["path", "name"]
            .iter()
            .find_map(|field| item.fields.get(*field).and_then(Value::as_str));
        field.unwrap_or(&item.key).to_ascii_lowercase()
    };
    items
        .iter()
        .filter(|item| {
            let name = named(item);
            let ext = name.rsplit_once('.').map(|(_, ext)| ext.to_owned());
            ext.is_some_and(|ext| wanted.contains(&ext))
        })
        .cloned()
        .collect()
}

/// What the badge on an item a button's work is going on says.
pub const RUNNING_BADGE: &str = "Running";

/// The keys of the items some button's work is going on, by what the
/// host reports.
pub fn busy_items(cx: &ViewCx<'_>) -> Vec<String> {
    let actions = cx.host.actions();
    let mut keys: Vec<String> = actions
        .iter()
        .filter(|action| action.state.is_live())
        .flat_map(|action| match &action.key.target {
            panel_spec::ActionTarget::Command(command) => vec![command.clone()],
            panel_spec::ActionTarget::Agent(_) => action.key.items.clone(),
        })
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// Paint the [`RUNNING_BADGE`] pill with its top right corner at
/// `corner`; the rectangle it took.
pub fn running_badge(ui: &Ui, theme: &Theme, corner: egui::Pos2) -> egui::Rect {
    let font = theme.font(theme.caption_size);
    let color = theme.pending;
    let galley = ui
        .painter()
        .layout_no_wrap(RUNNING_BADGE.to_owned(), font, color);
    let size = galley.size() + vec2(16.0, 4.0);
    let rect = egui::Rect::from_min_size(corner - vec2(size.x, 0.0), size);
    let painter = ui.painter();
    painter.rect_filled(rect, size.y / 2.0, theme.raised);
    painter.rect_filled(rect, size.y / 2.0, color.gamma_multiply(0.18));
    painter.circle_filled(egui::pos2(rect.left() + 7.0, rect.center().y), 2.5, color);
    painter.galley(
        egui::pos2(rect.left() + 12.0, rect.top() + 2.0),
        galley,
        color,
    );
    rect
}

/// What a part's status says in a table cell.
pub fn part_status_text(status: PartStatus) -> &'static str {
    match status {
        PartStatus::Made => "made",
        PartStatus::Missing => "not made yet",
        PartStatus::Pending => "being made",
        PartStatus::Stale => "out of date",
        PartStatus::Invalid => "breaks its contract",
    }
}

/// Where in a video its thumbnail's frame is taken, in milliseconds: a
/// second in, past a fade from black (a shorter video shows its last).
pub const POSTER_MS: u64 = 1_000;

/// The picture a [`thumbnail`] of `item` shows for `slot`, `width` points
/// wide: the address of the file chosen (not what the bare slot means),
/// and the texture the host has for it (a video's is its frame at
/// [`POSTER_MS`]); `None` when the item has no picture there.
fn thumbnail_picture(
    cx: &ViewCx<'_>,
    item: &SliceItem,
    slot: &str,
    width: f32,
) -> Option<(String, Option<egui::TextureId>)> {
    let (part, video) = picture_part(item, slot)?;
    let address = item.address_of_part(part);
    let max_side = (width * 2.0).ceil() as u32;
    let texture = match video {
        true => cx.host.frame(&FrameRequest {
            kind: SurfaceKind::Video,
            source: &item.key,
            slot: Some(&address),
            position_ms: POSTER_MS,
            playing: false,
            max_side,
        }),
        false => cx.host.image(&item.key, &address, max_side),
    };
    Some((address, texture))
}

/// The shape (width over height) of the picture a [`thumbnail`] of `item`
/// shows for `slot`, `width` points wide, when the host has it and its
/// size is known: what a gallery shapes its cards by, so a wide frame or
/// a tall portrait has no bars beside it.
pub fn thumbnail_shape(
    ui: &Ui,
    cx: &ViewCx<'_>,
    item: &SliceItem,
    slot: &str,
    width: f32,
) -> Option<f32> {
    let (address, texture) = thumbnail_picture(cx, item, slot, width)?;
    picture_size(ui, cx, &item.key, &address, Some(texture?))
        .map(|[w, h]| aspect(vec2(w as f32, h as f32)))
}

/// A picture of an item in a card of `size` points: the texture the host
/// gave for `slot` (or, with no slot named, the item's first image part,
/// else its first video part), a video's as its frame at [`POSTER_MS`],
/// drawn at its own shape in the card ([`crate::media::contained`]: a
/// wide tile sheet is a strip across it, never stretched to fill it); else
/// a quiet placeholder with the item's initial. Never blocks.
pub fn thumbnail(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    item: &SliceItem,
    slot: &str,
    size: egui::Vec2,
) -> Response {
    let picture = thumbnail_picture(cx, item, slot, size.x);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let theme = cx.theme;
    let side = size.min_elem();
    match &picture {
        Some((address, Some(id))) => {
            // The picture's true size, when known: the texture's is the
            // same shape, only ever scaled down whole.
            let shape = picture_size(ui, cx, &item.key, address, Some(*id))
                .map(|[w, h]| aspect(vec2(w as f32, h as f32)));
            let at = shape.map_or(rect, |shape| contained(shape, rect));
            if at != rect {
                ui.painter()
                    .rect_filled(rect, theme.radius / 2, theme.inset);
            }
            egui::Image::new(egui::load::SizedTexture::new(*id, at.size()))
                .corner_radius(theme.radius / 2)
                .paint_at(ui, at);
        }
        // No picture to wait for: the tile says so, and whose it is.
        None => no_picture(ui, theme, rect, &item_title(item)),
        Some((_, None)) => {
            ui.painter()
                .rect_filled(rect, theme.radius / 2, theme.inset);
            let initial = item_title(item)
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default();
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                initial,
                theme.font(side * 0.4),
                theme.text_tertiary,
            );
        }
    }
    response
}

/// What a [`thumbnail`] of an item with no picture says under its name.
pub const NO_PICTURE_YET: &str = "No picture yet";

/// A tile for an item that has no picture, in `rect`: a quiet outlined
/// well with the item's `name` and [`NO_PICTURE_YET`] under it, each cut
/// to the tile, so it reads as empty on purpose and never as a picture
/// that failed.
fn no_picture(ui: &Ui, theme: &Theme, rect: egui::Rect, name: &str) {
    let rounding = theme.radius / 2;
    let painter = ui.painter();
    painter.rect_filled(rect, rounding, theme.inset.gamma_multiply(0.6));
    painter.rect_stroke(
        rect,
        rounding,
        Stroke::new(1.0, theme.hairline),
        egui::StrokeKind::Inside,
    );
    let room = (rect.width() - 16.0).max(1.0);
    let (name, _) = crate::fit::line(ui, name, theme.font(theme.body_size), room);
    let (note, _) = crate::fit::line(ui, NO_PICTURE_YET, theme.font(theme.caption_size), room);
    let gap = 4.0;
    let top = rect.center().y - (name.size().y + gap + note.size().y) / 2.0;
    let centered = |width: f32| rect.center().x - width / 2.0;
    let under = top + name.size().y + gap;
    painter.galley(
        egui::pos2(centered(name.size().x), top),
        name,
        theme.text_secondary,
    );
    painter.galley(
        egui::pos2(centered(note.size().x), under),
        note,
        theme.text_tertiary,
    );
}

/// The part a [`thumbnail`] of `item` shows (`slot`, or with none named
/// its first image part, else its first video part), and whether it is a
/// video; none when it has no such part made or being made.
pub fn picture_part<'a>(item: &'a SliceItem, slot: &str) -> Option<(&'a SlicePart, bool)> {
    let named = |prefix: &str| {
        item.parts.iter().find(|part| {
            (slot.is_empty() || part.slot == slot)
                && part
                    .mime
                    .as_deref()
                    .is_none_or(|mime| mime.starts_with(prefix))
        })
    };
    named("image/")
        .map(|part| (part, false))
        .or_else(|| named("video/").map(|part| (part, true)))
        .filter(|(part, _)| part.status != PartStatus::Missing)
}

/// A quiet raised card around `add`, as wide as the room.
pub fn card(ui: &mut Ui, theme: &Theme, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(theme.raised)
        .stroke(Stroke::new(1.0, theme.hairline))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(theme.card_padding as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

/// Track dragging an item (a row or a tile) to a new place, when `enabled`
/// (a pack that arranges is attached): `index` is the item's place among
/// those shown, `rect`/`response` are its own. The dragged key and the
/// place under the pointer live in the component's `state`; when the drag
/// ends over a place, `out` carries the [`Reorder`].
pub fn drag_item(
    ui: &Ui,
    cx: &ViewCx<'_>,
    state: &mut ComponentState,
    key: &str,
    index: usize,
    response: &Response,
    out: &mut ViewResponse,
) {
    if !cx.needs.reorder {
        return;
    }
    if !state.is_object() {
        *state = Value::Object(serde_json::Map::new());
    }
    if response.drag_started() {
        state["drag"] = Value::String(key.to_owned());
    }
    let dragging = state.get("drag").and_then(Value::as_str).is_some();
    let pass = ui.ctx().cumulative_pass_nr();
    let over = ui
        .ctx()
        .pointer_latest_pos()
        .is_some_and(|at| response.rect.contains(at));
    if dragging && over {
        state["over"] = Value::from(index);
        state["over_pass"] = Value::from(pass);
    }
    if dragging && state.get("over") == Some(&Value::from(index)) {
        let y = response.rect.top();
        ui.painter().hline(
            response.rect.x_range(),
            y,
            Stroke::new(2.0, cx.theme.accent),
        );
    }
    if response.drag_stopped() && state.get("drag").and_then(Value::as_str) == Some(key) {
        // Only a place the pointer was over just now is where it dropped.
        let fresh = state
            .get("over_pass")
            .and_then(Value::as_u64)
            .is_some_and(|then| pass.saturating_sub(then) <= 1);
        let to = state.get("over").and_then(Value::as_u64).filter(|_| fresh);
        out.reorder = to.map(|to| Reorder {
            key: key.to_owned(),
            to: to as usize,
        });
        // Over nothing, nothing was dropped.
        state["drag"] = Value::Null;
        state["over"] = Value::Null;
    }
}

/// What an item's own menu calls making another like it.
pub const DUPLICATE: &str = "Duplicate";

/// The menu of an item's row or card (a right click on `response`), when
/// a pack offers one (`ctl.copy` on a list's rows): Duplicate, which `out`
/// then carries with the item's `key`. Nothing is copied here: the pack
/// that asked for the menu does it.
pub fn item_menu(cx: &ViewCx<'_>, key: &str, response: &Response, out: &mut ViewResponse) {
    if !cx.needs.duplicate {
        return;
    }
    response.context_menu(|ui| {
        let style = crate::controls::ButtonStyle::Secondary;
        if crate::controls::button(ui, DUPLICATE, style, true).clicked() {
            out.duplicate = Some(key.to_owned());
            ui.close();
        }
    });
}

/// How columns of `natural` widths share `room`, never more than `room`
/// in all: scaled up when they all fit; otherwise the narrow ones keep
/// theirs and the wide ones share the rest in proportion, none narrower
/// than `least` (or an equal share of `room`, when that is less).
pub fn share(natural: &[f32], room: f32, least: f32) -> Vec<f32> {
    let total: f32 = natural.iter().sum();
    if natural.is_empty() || total <= 0.0 {
        return natural.to_vec();
    }
    if total <= room {
        return natural.iter().map(|width| width * room / total).collect();
    }
    let fair = room / natural.len() as f32;
    let least = least.min(fair);
    let mut pinned: Vec<Option<f32>> = natural
        .iter()
        .map(|width| (*width <= fair).then_some(*width))
        .collect();
    loop {
        let kept: f32 = pinned.iter().flatten().sum();
        let free: f32 = natural
            .iter()
            .zip(&pinned)
            .filter(|(_, pin)| pin.is_none())
            .map(|(width, _)| width)
            .sum();
        let scale = (room - kept).max(0.0) / free;
        let mut more = false;
        for (width, pin) in natural.iter().zip(&mut pinned) {
            if pin.is_none() && width * scale < least {
                *pin = Some(least);
                more = true;
            }
        }
        if !more {
            return natural
                .iter()
                .zip(&pinned)
                .map(|(width, pin)| pin.unwrap_or_else(|| width * scale))
                .collect();
        }
    }
}

/// The most of a crowded table's room its first column (what each row
/// is, its title) takes before the others share the rest.
pub const LEAD_SHARE: f32 = 0.45;

/// [`share`], with the first column leading: when they don't all fit, it
/// keeps its own width (up to [`LEAD_SHARE`] of `room`) and the others
/// share what is left, so a row stays recognizable in a narrow list.
pub fn share_leading(natural: &[f32], room: f32, least: f32) -> Vec<f32> {
    let total: f32 = natural.iter().sum();
    match natural.split_first() {
        Some((first, rest)) if total > room && !rest.is_empty() => {
            let lead = first.min(room * LEAD_SHARE);
            let mut widths = vec![lead];
            widths.extend(share(rest, room - lead, least));
            widths
        }
        _ => share(natural, room, least),
    }
}

#[cfg(test)]
mod tests;
