//! `view.gallery`: items as thumbnails.
//!
//! The host supplies each picture ([`crate::ViewHost::image`]); until it
//! has one a tile shows a placeholder with the item's initial. An item
//! whose `asset` slot holds several pictures (a tile set's tiles) shows
//! one tile for each, numbered in its caption. Tiles reflow to the width,
//! never past it. The selected tiles are highlighted, a click is reported
//! (the item's key), and with `ctl.arrange` a tile drags to a new place.

use egui::{Sense, Stroke, Ui, pos2, vec2};
use panel_spec::slice::{ModelSlice, SliceItem};

use crate::media::{Tile, TileSet};
use crate::view::{pick, picked};
use serde_json::Value;

use crate::fit;
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::{RUNNING_BADGE, busy_items, drag_item, item_title, running_badge, thumbnail};

/// The least a tile is wide.
pub const MIN_TILE: f32 = 120.0;
/// The most a tile is wide.
pub const MAX_TILE: f32 = 220.0;
/// The tallest the gallery gets before it scrolls.
pub const MAX_HEIGHT: f32 = 520.0;

/// `view.gallery`.
pub struct Gallery;

/// How many tiles of at least [`MIN_TILE`] fit in `width` with `gap`
/// between them, at least one, and how wide each then is (at most
/// [`MAX_TILE`]).
pub fn tiles_across(width: f32, gap: f32) -> (usize, f32) {
    let across = (((width + gap) / (MIN_TILE + gap)).floor() as usize).max(1);
    let side = ((width - gap * (across - 1) as f32) / across as f32).clamp(1.0, MAX_TILE);
    (across, side)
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
        let ModelSlice::Collection { items } = slice else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let theme = cx.theme;
        if items.is_empty() {
            states::empty(ui, theme, cx.empty_hint);
            return ViewResponse::default();
        }
        let gap = theme.gap;
        let (across, side) = tiles_across(ui.available_width(), gap);
        let caption = props.str("caption");
        let slot = props.str("asset").unwrap_or_default();
        let caption_height = theme.caption_size + 10.0;
        let row_height = side + caption_height + gap;
        // Each item, or each of its tiles (its pictures, or its atlas
        // sheet's cells): the item, the tile, and its number among them.
        let size = |item: &str, slot: &str| cx.host.image_size(item, slot);
        let cards: Vec<(&SliceItem, Option<Tile>, Option<usize>)> = items
            .iter()
            .flat_map(|item| {
                let keys = [item.key.clone()];
                let set = match slot.is_empty() {
                    true => TileSet::default(),
                    false => TileSet::of(&keys, &[item], Some(slot), None, &size),
                };
                match set.tiles.len() {
                    0 | 1 => vec![(item, None, None)],
                    _ => set
                        .tiles
                        .into_iter()
                        .enumerate()
                        .map(|(n, tile)| (item, Some(tile), Some(n + 1)))
                        .collect(),
                }
            })
            .collect();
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
                        for (at, &(item, ref tile, number)) in cards
                            .iter()
                            .enumerate()
                            .take((row + 1) * across)
                            .skip(row * across)
                        {
                            let text = caption
                                .and_then(|field| item.fields.get(field))
                                .and_then(Value::as_str)
                                .map_or_else(|| item_title(item), str::to_owned);
                            // A tile by the name its set gives it, else its
                            // number.
                            let named = tile.as_ref().and_then(|tile| tile.name.clone());
                            let text = match (named, number) {
                                (Some(name), _) => name,
                                (None, Some(n)) => format!("{text} {n}"),
                                (None, None) => text,
                            };
                            let response = ui
                                .vertical(|ui| {
                                    ui.set_width(side);
                                    let response = match tile {
                                        Some(tile) => tile_card(ui, cx, tile, side),
                                        None => thumbnail(ui, cx, item, slot, side),
                                    };
                                    let (galley, _) =
                                        fit::line(ui, &text, theme.font(theme.caption_size), side);
                                    let (rect, _) = ui.allocate_exact_size(
                                        vec2(side, caption_height),
                                        Sense::hover(),
                                    );
                                    ui.painter().galley(
                                        pos2(rect.left(), rect.top() + 4.0),
                                        galley,
                                        theme.text_secondary,
                                    );
                                    response
                                })
                                .inner;
                            let tile = response.rect;
                            let response = ui.interact(
                                tile,
                                cx.id.with(("tile", at)),
                                Sense::click_and_drag(),
                            );
                            // Of a set, only its picked tile is ringed, and
                            // inside the tile: a ring past it would be cut
                            // off at the gallery's edge.
                            let shown = number.is_none_or(|n| picked(state, &item.key) + 1 == n);
                            let ringed = cx.selected.contains(&item.key) && shown;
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
                        }
                    });
                    ui.add_space(gap);
                }
            });
        out
    }
}

/// One tile of an item's set as a card's picture, `side` points square:
/// its file, or its cell of the atlas sheet; a quiet well until the host
/// has the picture.
fn tile_card(ui: &mut Ui, cx: &ViewCx<'_>, tile: &Tile, side: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let rounding = cx.theme.radius / 2;
    ui.painter().rect_filled(rect, rounding, cx.theme.inset);
    if let Some(texture) = cx.host.image(&tile.item, &tile.slot, (side * 2.0) as u32) {
        ui.painter()
            .image(texture, rect, tile.uv(), egui::Color32::WHITE);
    }
    response
}

#[cfg(test)]
mod tests;
