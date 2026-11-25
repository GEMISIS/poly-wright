//! `view.gallery`: items as thumbnails.
//!
//! Bound to items and told its cards are items (`cards: items`, as every
//! list an arrangement compiles to is), it is one card for each item,
//! whatever the item's `asset` slot holds: the slot's picture (a tile
//! set's whole sheet, an animated part's key pose, the first of several
//! pictures) over the item's name. Live, a list of tile sets showed the 21
//! tiles of the one set and never its name, and a list of characters
//! showed one twice, as "key pose" and "sheet".
//!
//! Bound to items and told nothing, it is a palette: an item whose slot
//! holds several pictures shows a card for each, and one whose slot holds
//! to `tile_sheet@1` a card for each tile its spec cuts the sheet into (a
//! tile map's palette, a tile editor's picker).
//!
//! Bound to one item's file (`{item: $set, asset: sheet}`), it is that
//! item alone, by the slot bound: its tile sheet's tiles (each by the name
//! its spec gives it) or its slot's pictures as cards (an animated part's
//! say which is its key pose and which its sheet), the picked one ringed,
//! and `Not made yet` until the slot has a picture.
//!
//! The host supplies each picture ([`crate::ViewHost::image`]); until it
//! has one a card shows a placeholder with the item's initial. Cards
//! reflow to the width, never past it, and take the shape of the pictures
//! they hold ([`card_shape`]), so a row of wide frames has no bars over
//! and under each. A caption too long for its card runs onto a second
//! line, and one cut even so reads whole on hover. The selected cards are
//! highlighted, a click is reported (the item's key), and with
//! `ctl.arrange` a card drags to a new place. With `ctl.copy` on its rows,
//! a card's own menu (a right click) offers to duplicate its item.

use egui::{Sense, Stroke, Ui, pos2, vec2};
use panel_spec::catalog::{CARDS_ITEMS, GALLERY_CARDS};
use panel_spec::slice::{ModelSlice, SliceItem, SlicePart};

use crate::media::{NOT_MADE, Tile, aspect, contained, is_made, picture_size, tiles_of};
use crate::view::{pick, picked};
use serde_json::Value;

use crate::fit;
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::{
    RUNNING_BADGE, busy_items, drag_item, item_menu, item_title, running_badge, thumbnail,
    thumbnail_shape,
};

/// The least a tile is wide.
pub const MIN_TILE: f32 = 120.0;
/// The most a tile is wide.
pub const MAX_TILE: f32 = 220.0;
/// The tallest the gallery gets before it scrolls.
pub const MAX_HEIGHT: f32 = 520.0;
/// The tallest and the widest a card's picture is, as its width over its
/// height: a picture past either is fitted inside a card of that shape.
pub const SHAPES: [f32; 2] = [0.5, 3.0];
/// How many cards are asked for their picture's shape before the cards
/// are square: the first rows, never a long list's every picture.
pub const SHAPED_BY: usize = 12;
/// The most lines a caption runs to.
pub const CAPTION_LINES: usize = 2;

/// What a gallery calls an animated part's sheet (the picture its index
/// names as `sheet`).
pub const SHEET: &str = "sheet";
/// What a gallery calls an animated part's key pose (the picture its
/// index names as `key`).
pub const KEY_POSE: &str = "key pose";

/// `view.gallery`.
pub struct Gallery;

/// One card of a gallery: the item, its tile (for one of several), the
/// tile's number among them and its role in an animated part.
type Card<'a> = (
    &'a SliceItem,
    Option<Tile>,
    Option<usize>,
    Option<&'static str>,
);

/// What `part`, a picture in `slot` of `item`, is to the animated part
/// the slot holds: its sheet or its key pose, as the slot's JSON index
/// names them; `None` in a slot with no index (a tile set's pictures),
/// or for a picture it names neither.
pub fn piece_role(item: &SliceItem, slot: &str, part: &SlicePart) -> Option<&'static str> {
    let index = item.index(slot)?;
    let name = crate::media::file_name(part);
    let names = |field: &str| index.get(field).and_then(Value::as_str) == Some(name);
    match () {
        _ if names("sheet") => Some(SHEET),
        _ if names("key") => Some(KEY_POSE),
        _ => None,
    }
}

/// How many tiles of at least [`MIN_TILE`] fit in `width` with `gap`
/// between them, at least one, and how wide each then is (at most
/// [`MAX_TILE`]).
pub fn tiles_across(width: f32, gap: f32) -> (usize, f32) {
    let across = (((width + gap) / (MIN_TILE + gap)).floor() as usize).max(1);
    let side = ((width - gap * (across - 1) as f32) / across as f32).clamp(1.0, MAX_TILE);
    (across, side)
}

/// The shape (width over height) every card of a gallery has: that of the
/// first picture whose shape is known (`known`, in card order), kept
/// within [`SHAPES`]; square while none is. One shape for all keeps the
/// rows even, and a gallery's pictures are nearly always of one shape (a
/// film's frames, a cast's portraits, a set's tiles).
pub fn card_shape(known: impl IntoIterator<Item = Option<f32>>) -> f32 {
    known
        .into_iter()
        .flatten()
        .next()
        .map_or(1.0, |shape| shape.clamp(SHAPES[0], SHAPES[1]))
}

/// The cards of one item's file in `slot`: each tile of its sheet, or
/// each of the slot's pictures; one card for an item with none or one,
/// however many tiles its set names.
fn cards_of<'a>(
    item: &'a SliceItem,
    slot: &str,
    size: &dyn Fn(&str, &str) -> Option<[u32; 2]>,
) -> Vec<Card<'a>> {
    let tiles = match slot.is_empty() {
        true => Vec::new(),
        false => tiles_of(item, slot, size),
    };
    let pictures = item.pictures(slot);
    let role = |tile: &Tile| {
        pictures
            .iter()
            .filter(|(address, _)| *address == tile.slot)
            .find_map(|(_, part)| piece_role(item, slot, part))
    };
    match (tiles.len(), pictures.is_empty()) {
        (0 | 1, _) | (_, true) => vec![(item, None, None, None)],
        _ => tiles
            .into_iter()
            .enumerate()
            .map(|(n, tile)| {
                let role = role(&tile);
                (item, Some(tile), Some(n + 1), role)
            })
            .collect(),
    }
}

/// What the card `card` is called under its picture: a tile by the name
/// its set gives it, a picture of an animated part by its role, one of
/// several by its number, an item by its `caption` field or its title.
fn caption_of(card: &Card<'_>, caption: Option<&str>) -> String {
    let (item, tile, number, played) = card;
    let text = caption
        .and_then(|field| item.fields.get(field))
        .and_then(Value::as_str)
        .map_or_else(|| item_title(item), str::to_owned);
    let named = tile.as_ref().and_then(|tile| tile.name.clone());
    match (named, played, number) {
        (Some(name), _, _) => name,
        (None, Some(role), _) => format!("{text} · {role}"),
        (None, None, Some(n)) => format!("{text} {n}"),
        (None, None, None) => text,
    }
}

impl ViewComponent for Gallery {
    fn id(&self) -> &'static str {
        "view.gallery"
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
        // Many items, each by its `asset` slot; or one item's file, the
        // item alone by the slot it is bound to.
        let (items, slot, one) = match slice {
            ModelSlice::Collection { items } => {
                let slot = props.str("asset").unwrap_or_default();
                (items.as_slice(), slot, false)
            }
            ModelSlice::Asset { item, slot } => (std::slice::from_ref(item), slot.as_str(), true),
            _ => {
                states::unsupported(ui, cx.theme, self.id(), slice);
                return ViewResponse::default();
            }
        };
        let theme = cx.theme;
        if items.is_empty() {
            states::empty(ui, theme, cx.empty_hint);
            return ViewResponse::default();
        }
        let made = |item: &SliceItem| item.pictures(slot).iter().any(|(_, part)| is_made(part));
        if one && !items.iter().any(made) {
            states::empty(ui, theme, NOT_MADE);
            return ViewResponse::default();
        }
        let gap = theme.gap;
        let (across, side) = tiles_across(ui.available_width(), gap);
        let caption = props.str("caption");
        // A card for each item, of a list of items; else one for each of
        // an item's tiles (its pictures, or its tile sheet's tiles).
        let size = |item: &str, slot: &str| cx.host.image_size(item, slot);
        let listed = !one && props.str(GALLERY_CARDS) == Some(CARDS_ITEMS);
        let cards: Vec<Card<'_>> = match listed {
            true => items.iter().map(|item| (item, None, None, None)).collect(),
            false => items
                .iter()
                .flat_map(|item| cards_of(item, slot, &size))
                .collect(),
        };
        let texts: Vec<String> = cards.iter().map(|card| caption_of(card, caption)).collect();
        let font = theme.font(theme.caption_size);
        // Every card as high as the tallest caption needs, so rows stay
        // even: one line, or two when a caption is wider than its card.
        let long = |text: &String| fit::natural(ui, text, font.clone()) > side;
        let lines = match texts.iter().any(long) {
            true => CAPTION_LINES,
            false => 1,
        };
        let caption_height = lines as f32 * (theme.caption_size + 3.0) + 7.0;
        let shape = card_shape(cards.iter().take(SHAPED_BY).map(|(item, tile, _, _)| {
            match tile {
                Some(tile) => picture_size(ui, cx, &tile.item, &tile.slot, None)
                    .map(|size| tile_shape(tile.uv, Some(size))),
                None => thumbnail_shape(ui, cx, item, slot, side),
            }
        }));
        let picture = vec2(side, (side / shape).round());
        let row_height = picture.y + caption_height + gap;
        let rows = cards.len().div_ceil(across);
        let busy = busy_items(cx);
        let mut out = ViewResponse::default();
        egui::ScrollArea::vertical()
            .id_salt(cx.id.with("tiles"))
            .max_height(MAX_HEIGHT)
            .min_scrolled_height((rows as f32 * row_height).min(MAX_HEIGHT))
            .auto_shrink([false, true])
            .show_rows(ui, row_height, rows, |ui, shown| {
                ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                for row in shown {
                    ui.horizontal_top(|ui| {
                        for (at, (&(item, ref tile, number, _), text)) in cards
                            .iter()
                            .zip(&texts)
                            .enumerate()
                            .take((row + 1) * across)
                            .skip(row * across)
                        {
                            let (response, cut) = ui
                                .vertical(|ui| {
                                    ui.set_width(side);
                                    let response = match tile {
                                        Some(tile) => tile_card(ui, cx, tile, picture),
                                        None => thumbnail(ui, cx, item, slot, picture),
                                    };
                                    let (galley, cut) =
                                        fit::lines(ui, text, font.clone(), side, lines);
                                    let (rect, _) = ui.allocate_exact_size(
                                        vec2(side, caption_height),
                                        Sense::hover(),
                                    );
                                    ui.painter().galley(
                                        pos2(rect.left(), rect.top() + 4.0),
                                        galley,
                                        theme.text_secondary,
                                    );
                                    (response, cut)
                                })
                                .inner;
                            let tile = response.rect;
                            let response = ui.interact(
                                tile,
                                cx.id.with(("tile", at)),
                                Sense::click_and_drag(),
                            );
                            // A caption cut even on its lines reads whole
                            // on hover.
                            let response = match cut {
                                true => response.on_hover_text(text),
                                false => response,
                            };
                            // Of a set, only its picked tile is ringed, and
                            // inside the tile: a ring past it would be cut
                            // off at the gallery's edge. One item's tiles
                            // are that item's, picked or not.
                            let shown = number.is_none_or(|n| picked(state, &item.key) + 1 == n);
                            let chosen = match one {
                                true => number.is_some(),
                                false => cx.selected.contains(&item.key),
                            };
                            let ringed = chosen && shown;
                            if ringed {
                                ui.painter().rect_stroke(
                                    tile,
                                    theme.radius / 2,
                                    Stroke::new(2.0, theme.accent),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let running = busy.contains(&item.key);
                            if running {
                                running_badge(ui, theme, tile.right_top() + vec2(-6.0, 6.0));
                            }
                            let name = match running {
                                true => format!("{text} ({RUNNING_BADGE})"),
                                false => text.clone(),
                            };
                            response.widget_info(move || {
                                egui::WidgetInfo::selected(egui::Role::Button, true, ringed, &name)
                            });
                            if response.clicked() {
                                out.clicked = Some(item.key.clone());
                                if let Some(n) = number {
                                    pick(state, &item.key, n - 1);
                                }
                            }
                            if response.hovered() {
                                out.hovered = Some(item.key.clone());
                            }
                            drag_item(ui, cx, state, &item.key, at, &response, &mut out);
                            item_menu(cx, &item.key, &response, &mut out);
                        }
                    });
                    ui.add_space(gap);
                }
            });
        out
    }
}

/// One tile of an item's set as a card's picture, `size` points big: its
/// file, or its cell of the tile sheet, drawn at its own shape in the
/// card ([`tile_shape`]); a quiet well until the host has the picture.
fn tile_card(ui: &mut Ui, cx: &ViewCx<'_>, tile: &Tile, size: egui::Vec2) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let rounding = cx.theme.radius / 2;
    ui.painter().rect_filled(rect, rounding, cx.theme.inset);
    if let Some(texture) = cx.host.image(&tile.item, &tile.slot, (size.x * 2.0) as u32) {
        let size = picture_size(ui, cx, &tile.item, &tile.slot, Some(texture));
        let at = contained(tile_shape(tile.uv, size), rect);
        ui.painter()
            .image(texture, at, tile.uv, egui::Color32::WHITE);
    }
    response
}

/// The shape (width over height) of the part `uv` of a picture `size`
/// pixels big: a cut sheet's tile is square, a whole picture its own
/// shape (live run 14's 4646 x 468 strip, not its spec's grid, was
/// stretched into each square card); square when the size isn't known.
pub fn tile_shape(uv: egui::Rect, size: Option<[u32; 2]>) -> f32 {
    let Some([w, h]) = size else {
        return 1.0;
    };
    aspect(vec2(uv.width() * w as f32, uv.height() * h as f32))
}

#[cfg(test)]
mod tests;
