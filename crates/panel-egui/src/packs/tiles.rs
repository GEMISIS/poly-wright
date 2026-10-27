//! `ctl.tile_paint`: painting a tile map's cells.
//!
//! Its palette is the map's linked tiles (the `link` param, else the
//! binding's `tiles_via_link`, else `tiles`), each drawn from its picture
//! (`asset`, else `tile_asset`, else `content`), plus Erase and, to hand
//! drags back to selecting and panning, Select. Pressing or dragging over
//! a cell with a tile in hand sets that cell (`SetField` of
//! `/<field>/<row>/<column>`, the field from the `field` param, else
//! `cells_from`, else `cells`) to the tile's place in the link; Erase sets
//! it to null. A cell that already holds the tile is left alone. Off, with
//! its reason, when the map's edit policy refuses.

use egui::{Rect, Sense, Ui, pos2, vec2};
use panel_spec::PackRef;
use panel_spec::slice::{ModelSlice, Mutation, MutationKind, ViewState};
use serde_json::{Value, json};

use crate::fields::humanize;
use crate::pack::{ControllerPack, PackCx, PackOutput, refusal};
use crate::packs::{pack_state, reason};
use crate::view::{ViewNeeds, ViewResponse};

/// How many numbered tiles a grid with no tile link offers.
pub const PLAIN: usize = 8;
/// A palette swatch's side.
pub const SWATCH: f32 = 28.0;

/// `ctl.tile_paint`.
pub struct TilePaint;

/// What the pack paints on: the item's key (or the field's), the grid
/// field's pointer, the tiles, and the rows as they are.
struct Map {
    item: String,
    path: String,
    tiles: Vec<String>,
    rows: Vec<Vec<Value>>,
}

/// A text the pack's params or the binding's extras name.
fn named<'a>(cx: &'a PackCx<'_>, param: &str, extra: &str, or: &'a str) -> &'a str {
    cx.attached
        .param_str(param)
        .or_else(|| cx.binding?.props.get(extra)?.as_str())
        .unwrap_or(or)
}

/// The map `slice` is, or why it cannot be painted.
fn map_of(cx: &PackCx<'_>, slice: &ModelSlice) -> Result<Map, String> {
    let rows = |value: Option<&Value>| -> Vec<Vec<Value>> {
        value
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .map(|row| row.as_array().cloned().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default()
    };
    match slice {
        ModelSlice::Item { item } => {
            if let Some(why) = refusal(item.policy, MutationKind::SetField, &humanize(&item.kind)) {
                return Err(why);
            }
            let field = named(cx, "field", "cells_from", "cells");
            let link = named(cx, "link", "tiles_via_link", "tiles");
            Ok(Map {
                item: item.key.clone(),
                path: format!("/{field}"),
                tiles: item.refs.get(link).cloned().unwrap_or_default(),
                rows: rows(item.fields.get(field)),
            })
        }
        ModelSlice::Field { item, path, value } => Ok(Map {
            item: item.clone(),
            path: path.clone(),
            tiles: Vec::new(),
            rows: rows(Some(value)),
        }),
        _ => Err("There is no map to paint here".to_owned()),
    }
}

/// What a cell holds when painted with the tile in hand: a tile's place,
/// or null for Erase.
fn ink(state: &mut ViewState, cx: &PackCx<'_>) -> Option<Value> {
    let hand = pack_state(state, cx).get("tile").cloned()?;
    Some(if hand == json!("erase") {
        Value::Null
    } else {
        hand
    })
}

impl ControllerPack for TilePaint {
    fn id(&self) -> &'static str {
        "ctl.tile_paint"
    }

    fn configure(&self, _attached: &PackRef, needs: &mut ViewNeeds) {
        needs.cells = true;
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        let map = match map_of(cx, slice) {
            Ok(map) => map,
            Err(why) => {
                reason(ui, cx, &why);
                return PackOutput::default();
            }
        };
        let asset = named(cx, "asset", "tile_asset", "content").to_owned();
        let hand = pack_state(state, cx)
            .get("tile")
            .cloned()
            .unwrap_or(json!(0));
        let count = if map.tiles.is_empty() {
            PLAIN
        } else {
            map.tiles.len()
        };
        let mut chosen: Option<Value> = None;
        ui.horizontal_wrapped(|ui| {
            for at in 0..count {
                let (rect, press) = ui.allocate_exact_size(vec2(SWATCH, SWATCH), Sense::click());
                let texture = map
                    .tiles
                    .get(at)
                    .and_then(|key| cx.host.image(key, &asset, 64));
                match texture {
                    Some(texture) => {
                        let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        ui.painter()
                            .image(texture, rect, full, egui::Color32::WHITE);
                    }
                    None => {
                        ui.painter().rect_filled(
                            rect,
                            4.0,
                            cx.theme.series(at).gamma_multiply(0.7),
                        );
                    }
                }
                let picked = hand == json!(at);
                if picked {
                    ui.painter().rect_stroke(
                        rect,
                        4.0,
                        egui::Stroke::new(2.0, cx.theme.accent),
                        egui::StrokeKind::Outside,
                    );
                }
                let name = format!("Tile {}", at + 1);
                press.widget_info(move || {
                    egui::WidgetInfo::selected(egui::Role::Button, true, picked, name.clone())
                });
                if press.clicked() {
                    chosen = Some(json!(at));
                }
            }
            if ui
                .selectable_label(hand == json!("erase"), "Erase")
                .clicked()
            {
                chosen = Some(json!("erase"));
            }
            if ui
                .selectable_label(hand == json!("select"), "Select")
                .clicked()
            {
                chosen = Some(json!("select"));
            }
        });
        let tool = match &chosen {
            Some(Value::String(word)) if word == "select" => Some("select"),
            Some(_) => Some("paint"),
            None => None,
        };
        if let (Some(choice), Some(tool)) = (chosen, tool) {
            pack_state(state, cx)["tile"] = choice;
            let here = state
                .components
                .entry(cx.instance.to_owned())
                .or_insert_with(|| json!({}));
            if !here.is_object() {
                *here = json!({});
            }
            here["tool"] = json!(tool);
        }
        PackOutput::default()
    }

    fn handle_input(
        &self,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let (Some([row, col]), Ok(map)) = (response.cell, map_of(cx, slice)) else {
            return out;
        };
        // A tile in hand; the first tile until one is picked.
        let value = match ink(state, cx) {
            Some(Value::String(_)) => return out,
            Some(value) => value,
            None => json!(0),
        };
        let have = map
            .rows
            .get(row as usize)
            .and_then(|cells| cells.get(col as usize));
        if have.is_some_and(|have| *have != value) {
            out.mutations.push(Mutation::SetField {
                item: map.item,
                path: format!("{}/{row}/{col}", map.path),
                value,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests;
