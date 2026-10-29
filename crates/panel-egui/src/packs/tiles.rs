//! `ctl.tile_paint`: painting a tile map's cells.
//!
//! It paints what the view shows ([`grid_of`]): an item's grid field or,
//! with a `part` prop, a JSON part's rows. Its palette is the map's tiles
//! as the legend names them ([`crate::media::tileset`]): each tile the
//! legend gives a value, drawn from its picture (a tile set's file, or an
//! atlas sheet's cell) and called by its name; with no legend, each tile
//! of the set (the `link` param, else `tiles_via_link`, else `tiles`; the
//! `asset` param, else `tile_asset`), or [`PLAIN`] numbered ones when none
//! is linked. Then Erase and, to hand drags back to selecting and panning,
//! Select. One press, or one drag over cells, with a tile in hand is one
//! change: the cells it passed take the value the legend gives the tile
//! (Erase: the legend's empty value), written as one `SetField`
//! (`/<field>/...`, the field from the `field` param, else `cells_from`,
//! else `cells`) or `SetPartValue` at the same place in the part's file:
//! the cell alone when one changes, its row when all are in one row, else
//! all the rows. A row of characters is written whole. Cells that already
//! hold the tile are left alone. A thing placed on a part's map dragged
//! to another cell, whatever the hand holds, is one `SetPartValue` of
//! where the part holds it, in the form it is held. Off, with its reason,
//! when the map's edit policy refuses.
//!
//! A part's map not made yet that its host says how to start
//! ([`SliceItem::starts`]: an empty map of the planned size) has nothing
//! to paint: in place of the palette, its width and height (the planned
//! size until changed) and [`START_EMPTY`], which starts it as one
//! [`Mutation::StartPart`] the user can undo (live run 13's level had no
//! map, and the only way to one was a paid agent).
//!
//! [`SliceItem::starts`]: panel_spec::slice::SliceItem::starts

use egui::{Sense, Ui, vec2};
use panel_spec::PackRef;
use panel_spec::slice::{ModelSlice, Mutation, MutationKind, ViewState};
use serde_json::{Map, Value, json};

use crate::fields::humanize;
use crate::media::{
    Drawn, Grid, Look, Swatch, Target, draw_look, grid_of, tile_hue, tile_picture, tileset,
};
use crate::pack::{ControllerPack, PackCx, PackOutput, refusal};
use crate::packs::{pack_state, reason};
use crate::view::{Props, ViewNeeds, ViewResponse};

/// How many numbered tiles a grid with no tile link offers.
pub const PLAIN: usize = 8;
/// A palette swatch's side.
pub const SWATCH: f32 = 32.0;
/// Room either side of the name on a tile with no picture.
pub const CHIP_PAD: f32 = 8.0;
/// What the eraser is called.
pub const ERASE: &str = "Erase";
/// What the hand-back-to-selecting tool is called.
pub const SELECT: &str = "Select";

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
fn map_of<'a>(
    slice: &'a ModelSlice,
    props: &Props<'_>,
    cx: &PackCx<'_>,
) -> Result<Grid<'a>, String> {
    let grid = grid_of(slice, props, cx.linked, cx.host)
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

/// What the hand holds.
#[derive(Debug, Clone, PartialEq)]
enum Hand<'a> {
    /// A tile of the palette.
    Tile(&'a Swatch),
    /// The eraser.
    Erase,
    /// Nothing: drags select and pan.
    Select,
    /// A tile the palette no longer has.
    Gone,
}

/// What the hand holds, as the pack's state keeps it (`tile`: a tile's
/// place, `erase` or `select`): the palette's first tile until one is
/// picked.
fn hand<'a>(state: &mut ViewState, cx: &PackCx<'_>, palette: &'a [Swatch]) -> Hand<'a> {
    let tile = |at: Option<u64>| {
        palette
            .iter()
            .find(|swatch| Some(swatch.tile as u64) == at)
            .map_or(Hand::Gone, Hand::Tile)
    };
    match pack_state(state, cx).get("tile") {
        None => palette.first().map_or(Hand::Gone, Hand::Tile),
        Some(Value::String(word)) if word == "erase" => Hand::Erase,
        Some(Value::String(word)) if word == "select" => Hand::Select,
        Some(other) => tile(other.as_u64()),
    }
}

/// The view's own state, an object.
fn view_state<'a>(state: &'a mut ViewState, cx: &PackCx<'_>) -> &'a mut Value {
    let here = state
        .components
        .entry(cx.instance.to_owned())
        .or_insert_with(|| json!({}));
    if !here.is_object() {
        *here = json!({});
    }
    here
}

/// Draw one swatch of the palette; whether it was clicked.
fn swatch(ui: &mut Ui, cx: &PackCx<'_>, map: &Grid<'_>, one: &Swatch, picked: bool) -> bool {
    let theme = cx.theme;
    let pictured = tile_picture(cx.host, &map.set, one.tile, (SWATCH * 2.0) as u32).is_some();
    // A named tile with no picture (yet) is a chip with its name on it,
    // whole (live run 12's set was made with no pictures).
    let chip = one.name.clone().filter(|_| !pictured).map(|name| {
        let font = theme.font(theme.caption_size);
        ui.painter().layout_no_wrap(name, font, theme.text)
    });
    let width = chip
        .as_ref()
        .map_or(SWATCH, |name| (name.size().x + 2.0 * CHIP_PAD).max(SWATCH));
    let (rect, press) = ui.allocate_exact_size(vec2(width, SWATCH), Sense::click());
    let mark = tileset::value_text(&one.value);
    ui.painter().rect_filled(rect, 4.0, theme.inset);
    match chip {
        Some(name) => {
            let painter = ui.painter();
            painter.rect_filled(rect.shrink(1.0), 4.0, tile_hue(theme, one.tile));
            painter.galley(rect.center() - name.size() / 2.0, name, theme.text);
        }
        None => {
            let drawn = Drawn {
                set: &map.set,
                asset: tileset::CONTENT,
                rounding: 4.0,
            };
            draw_look(
                ui.painter(),
                cx.host,
                theme,
                &drawn,
                (&Look::Tile(one.tile), rect),
                mark.as_deref(),
            );
        }
    }
    let stroke = match picked {
        true => egui::Stroke::new(2.0, cx.theme.accent),
        false => egui::Stroke::new(1.0, cx.theme.hairline),
    };
    ui.painter()
        .rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Outside);
    let name = one.label();
    let tip = match (&one.name, mark) {
        (Some(name), Some(mark)) => format!("{name} (writes {mark})"),
        (_, mark) => format!("{name} (writes {})", mark.unwrap_or_default()),
    };
    let press = press.on_hover_text(tip);
    press.widget_info(move || egui::WidgetInfo::selected(egui::Role::Button, true, picked, &name));
    press.clicked()
}

/// What starting a map by hand is called.
pub const START_EMPTY: &str = "Start an empty map";

/// The most cells a side of a map started by hand has.
pub const MAX_START_SIDE: f64 = 1000.0;

/// A map part not made yet that its host says how to start: the item,
/// the part's slot, and what it starts from ([`SliceItem::starts`]).
///
/// [`SliceItem::starts`]: panel_spec::slice::SliceItem::starts
struct Unmade<'a> {
    item: &'a panel_spec::slice::SliceItem,
    slot: &'a str,
    start: &'a Value,
}

/// The map part `slice` shows (the `part` prop), when it is not made and
/// its host says what it starts from.
fn unmade<'a>(slice: &'a ModelSlice, props: &Props<'a>) -> Option<Unmade<'a>> {
    let ModelSlice::Item { item } = slice else {
        return None;
    };
    let slot = props.str("part")?;
    let made = item.part(slot).is_some_and(crate::media::is_made);
    let start = item.starts.get(slot).filter(|_| !made)?;
    Some(Unmade { item, slot, start })
}

/// The size of the map `start` holds, `[width, height]` in cells.
pub fn size_of(start: &Value) -> [usize; 2] {
    let rows = rows_of(start).map_or(&[][..], Vec::as_slice);
    let width = |row: &Value| {
        let text = || row.as_str().map(|text| text.chars().count());
        row.as_array().map(Vec::len).or_else(text).unwrap_or(0)
    };
    [rows.iter().map(width).max().unwrap_or(0), rows.len()]
}

/// The rows of a map `doc`: the whole of it when it is a list, else its
/// first member of [`crate::media::GRID_MEMBERS`] that is one.
fn rows_of(doc: &Value) -> Option<&Vec<Value>> {
    doc.as_array().or_else(|| {
        crate::media::GRID_MEMBERS
            .iter()
            .find_map(|name| doc.get(*name).and_then(Value::as_array))
    })
}

/// `start`, an empty map, made `[width, height]` cells big: each row cut
/// or filled out with its empty cell (its first), rows cut or more of
/// them added, and its own `width` and `height`, when it says them, saying
/// the new size. A value with no rows is as it was.
pub fn resized(start: &Value, [width, height]: [usize; 2]) -> Value {
    let mut out = start.clone();
    let rows = match out.as_array_mut() {
        Some(rows) => Some(rows),
        None => {
            let member = crate::media::GRID_MEMBERS
                .iter()
                .find(|name| out.get(**name).is_some_and(Value::is_array));
            member.and_then(|name| out.get_mut(*name).and_then(Value::as_array_mut))
        }
    };
    let Some(rows) = rows else {
        return out;
    };
    let Some(first) = rows.first().cloned() else {
        return out;
    };
    let one = |row: &Value| match row {
        Value::String(text) => {
            let blank = text.chars().next().unwrap_or('.');
            Value::from(String::from(blank).repeat(width))
        }
        Value::Array(cells) => {
            let empty = cells.first().cloned().unwrap_or(Value::Null);
            Value::Array(vec![empty; width])
        }
        other => other.clone(),
    };
    *rows = vec![one(&first); height];
    for (side, cells) in [("width", width), ("height", height)] {
        if let Some(said) = out.get_mut(side).filter(|said| said.is_number()) {
            *said = Value::from(cells);
        }
    }
    out
}

/// The way to start the map part `start` by hand: its width and height
/// (its host's planned size until changed) and [`START_EMPTY`], which
/// writes it as one change the user can undo; off, with why, when the
/// item's edit policy refuses.
fn start_by_hand(
    ui: &mut Ui,
    cx: &PackCx<'_>,
    state: &mut ViewState,
    start: Unmade<'_>,
) -> PackOutput {
    let mut out = PackOutput::default();
    let planned = size_of(start.start);
    let kept = pack_state(state, cx);
    let mut size = ["start_width", "start_height"]
        .into_iter()
        .zip(planned)
        .map(|(name, planned)| {
            kept.get(name)
                .and_then(Value::as_f64)
                .unwrap_or(planned as f64)
        });
    let mut width = size.next().unwrap_or(0.0);
    let mut height = size.next().unwrap_or(0.0);
    let refused = refusal(
        start.item.policy,
        MutationKind::StartPart,
        &humanize(&start.item.kind),
    );
    let mut pressed = false;
    ui.horizontal_wrapped(|ui| {
        for (label, side) in [("Width", &mut width), ("Height", &mut height)] {
            let spec = crate::controls::NumberSpec {
                label,
                min: Some(1.0),
                max: Some(MAX_START_SIDE),
                step: None,
                slider: false,
                integer: true,
                unit: Some("cells"),
            };
            crate::controls::number(ui, &spec, side);
        }
        let style = crate::controls::ButtonStyle::Primary;
        pressed = crate::controls::button(ui, START_EMPTY, style, refused.is_none()).clicked();
    });
    if let Some(why) = &refused {
        reason(ui, cx, why);
    }
    let kept = pack_state(state, cx);
    kept["start_width"] = json!(width);
    kept["start_height"] = json!(height);
    if pressed {
        let value = resized(start.start, [width as usize, height as usize]);
        out.mutations.push(Mutation::StartPart {
            item: start.item.key.clone(),
            slot: start.slot.to_owned(),
            value,
        });
    }
    out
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
        if let Some(start) = unmade(slice, &props) {
            return start_by_hand(ui, cx, state, start);
        }
        let map = match map_of(slice, &props, cx) {
            Ok(map) => map,
            Err(why) => {
                reason(ui, cx, &why);
                return PackOutput::default();
            }
        };
        let palette = map.palette(PLAIN);
        let held = hand(state, cx, &palette);
        let mut chosen: Option<Value> = None;
        ui.horizontal_wrapped(|ui| {
            for one in &palette {
                if swatch(ui, cx, &map, one, held == Hand::Tile(one)) {
                    chosen = Some(json!(one.tile));
                }
            }
            if ui.selectable_label(held == Hand::Erase, ERASE).clicked() {
                chosen = Some(json!("erase"));
            }
            if ui.selectable_label(held == Hand::Select, SELECT).clicked() {
                chosen = Some(json!("select"));
            }
        });
        if let Some(choice) = chosen.clone() {
            pack_state(state, cx)["tile"] = choice;
        }
        // The view draws a gesture with what the hand holds, and drags
        // select rather than paint with nothing in it.
        let held = hand(state, cx, &palette);
        let (tool, ink) = match held {
            Hand::Tile(one) => ("paint", json!(one.tile)),
            Hand::Erase => ("paint", json!("erase")),
            Hand::Select | Hand::Gone => ("select", Value::Null),
        };
        let here = view_state(state, cx);
        if chosen.is_some() {
            here["tool"] = json!(tool);
        }
        if here.get("ink") != Some(&ink) {
            here["ink"] = ink;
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
        if response.cells.is_empty() && response.marker.is_none() {
            return out;
        }
        let props = props_of(cx);
        let props = Props::new(&props);
        let Ok(map) = map_of(slice, &props, cx) else {
            return out;
        };
        if let Some(moved) = &response.marker {
            out.mutations
                .extend(map.move_entity(&moved.pointer, moved.to));
            return out;
        }
        let palette = map.palette(PLAIN);
        let value = match hand(state, cx, &palette) {
            Hand::Tile(one) => one.value.clone(),
            Hand::Erase => map.eraser(),
            Hand::Select | Hand::Gone => return out,
        };
        out.mutations.extend(map.paint(&response.cells, &value));
        out
    }
}

#[cfg(test)]
mod tests;
