//! `ctl.tile_paint`: painting a tile map's cells.
//!
//! It paints what the view shows ([`grid_of`]): an item's grid field or,
//! with a `part` binding prop, a JSON part's rows. Its palette is the
//! map's tiles: for rows of lists, each linked tile (the `link` param,
//! else `tiles_via_link`, else `tiles`), drawn from its picture (`asset`,
//! else `tile_asset`, else `content`), or [`PLAIN`] numbered ones when
//! none is linked; for rows of strings, each tile the legend names, marked
//! with its character. Then Erase and, to hand drags back to selecting
//! and panning, Select. Pressing or dragging over a cell with a tile in
//! hand sets that cell: a field's by `SetField` (`/<field>/<row>/<column>`,
//! the field from the `field` param, else `cells_from`, else `cells`), a
//! part's by `SetPartValue` at the same place in its file; a row of
//! characters is written whole with the cell's character changed. A
//! listed cell takes the tile's place in the link, a character the one
//! its legend gives the tile; Erase empties it. A cell that already holds
//! the tile is left alone. Off, with its reason, when the map's edit
//! policy refuses.

use egui::{Rect, Sense, Ui, pos2, vec2};
use panel_spec::PackRef;
use panel_spec::slice::{ModelSlice, MutationKind, ViewState};
use serde_json::{Map, Value, json};

use crate::fields::humanize;
use crate::media::{Grid, Target, grid_of};
use crate::pack::{ControllerPack, PackCx, PackOutput, refusal};
use crate::packs::{pack_state, reason};
use crate::view::{Props, ViewNeeds, ViewResponse};

/// How many numbered tiles a grid with no tile link offers.
pub const PLAIN: usize = 8;
/// A palette swatch's side.
pub const SWATCH: f32 = 28.0;

/// `ctl.tile_paint`.
pub struct TilePaint;

/// What the view is told, as the pack reads it: the binding's extras, the
/// component's props over them, and the pack's own params over both
/// (`field`, `link` and `asset` for `cells_from`, `tiles_via_link` and
/// `tile_asset`).
fn props_of(cx: &PackCx<'_>) -> Map<String, Value> {
    let mut props: Map<String, Value> = cx
        .binding
        .iter()
        .flat_map(|binding| binding.props.clone())
        .collect();
    props.extend(cx.props.clone());
    for (param, prop) in [
        ("field", "cells_from"),
        ("link", "tiles_via_link"),
        ("asset", "tile_asset"),
    ] {
        if let Some(value) = cx.attached.params.get(param) {
            props.insert(prop.to_owned(), value.clone());
        }
    }
    props
}

/// The map `slice` is, or why it cannot be painted.
fn map_of<'a>(slice: &'a ModelSlice, props: &Props<'_>) -> Result<Grid<'a>, String> {
    let grid = grid_of(slice, props)
        .filter(|grid| grid.target != Target::Nowhere)
        .ok_or_else(|| "There is no map to paint here".to_owned())?;
    if let Some(item) = grid.item {
        let kind = match grid.target {
            Target::Part { .. } => MutationKind::SetPartValue,
            _ => MutationKind::SetField,
        };
        if let Some(why) = refusal(item.policy, kind, &humanize(&item.kind)) {
            return Err(why);
        }
    }
    Ok(grid)
}

/// What the hand holds: `None` to select rather than paint, else the
/// tile's place (`None` for Erase); the palette's first tile until one
/// is picked.
fn ink(state: &mut ViewState, cx: &PackCx<'_>, first: Option<usize>) -> Option<Option<usize>> {
    match pack_state(state, cx).get("tile") {
        None => Some(first),
        Some(Value::String(word)) => (word == "erase").then_some(None),
        Some(tile) => Some(tile.as_u64().map(|tile| tile as usize)),
    }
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
        let props = props_of(cx);
        let props = Props::new(&props);
        let map = match map_of(slice, &props) {
            Ok(map) => map,
            Err(why) => {
                reason(ui, cx, &why);
                return PackOutput::default();
            }
        };
        let asset = props.str("tile_asset").unwrap_or("content");
        let palette = map.palette(PLAIN);
        let first = palette.first().map(|(tile, _)| json!(tile));
        let hand = pack_state(state, cx)
            .get("tile")
            .cloned()
            .or(first)
            .unwrap_or_default();
        let mut chosen: Option<Value> = None;
        ui.horizontal_wrapped(|ui| {
            for (at, mark) in palette {
                let (rect, press) = ui.allocate_exact_size(vec2(SWATCH, SWATCH), Sense::click());
                let texture = map
                    .tiles
                    .get(at)
                    .and_then(|key| cx.host.image(key, asset, 64));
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
                        if let Some(mark) = mark {
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                mark,
                                cx.theme.font(cx.theme.caption_size),
                                cx.theme.text,
                            );
                        }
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
                let name = match mark {
                    Some(mark) => format!("Tile {} ({mark})", at + 1),
                    None => format!("Tile {}", at + 1),
                };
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
        let props = props_of(cx);
        let props = Props::new(&props);
        let (Some(cell), Ok(map)) = (response.cell, map_of(slice, &props)) else {
            return out;
        };
        let first = map.palette(PLAIN).first().map(|(tile, _)| *tile);
        if let Some(tile) = ink(state, cx, first) {
            out.mutations.extend(map.paint(cell, tile));
        }
        out
    }
}

#[cfg(test)]
mod tests;
