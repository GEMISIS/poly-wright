//! `ctl.tile_paint`: painting a tile map's cells.
//!
//! It paints what the view shows ([`grid_of`]): a `tile_map@1` part's
//! grid (the `part` prop) or an item's grid field of the same rows. Its
//! palette is the linked tile set's tiles, in its sheet spec's order, each
//! drawn from its cell of the sheet and called by its name; then Erase
//! and, to hand drags back to selecting and panning, Select. One press, or
//! one drag over cells, with a tile in hand is one change: the cells it
//! passed take the tile's name (Erase: `null`), written as one `SetField`
//! (`/<field>/...`, the field from the `field` param, else `cells_from`,
//! else `cells`) or `SetPartValue` under the part's `/grid`: the cell
//! alone when one changes, its row when all are in one row, else all the
//! rows. Cells that already hold the tile are left alone. A thing placed
//! on a part's map dragged to another cell, whatever the hand holds, is
//! one `SetPartValue` of that entity (`/entities/<i>`) at its new `x` and
//! `y`. Off, with its reason, when the map's edit policy refuses.
//!
//! A part's map also holds things placed on its cells, each one of the
//! kinds its spec names. The palette offers one to place for each kind
//! ([`place_label`]), after the tiles: with it in hand, a press puts one
//! on the cell (a drag, on the cell it ends on). Erase over cells with
//! things on them takes those off and leaves the tiles under them; over
//! cells with none, it erases tiles as before. Either is one change of
//! the map's `entities`.
//!
//! A map that can't be shown (not made yet, or not held to its contract)
//! has nothing to paint: the view says why and offers to start it empty
//! ([`crate::media::START_EMPTY`]); its press is written here as the one
//! change [`Unreadable::start`] says, which the user can undo (live run
//! 13's level had no map, and the only way to one was a paid agent).

use egui::{Sense, Ui, vec2};
use panel_spec::PackRef;
use panel_spec::slice::{ModelSlice, MutationKind, ViewState};
use serde_json::{Map, Value, json};

use crate::fields::humanize;
use crate::media::{
    Drawn, Grid, Look, Swatch, Target, Unreadable, draw_look, grid_of, tile_hue, tile_picture,
};
use crate::pack::{ControllerPack, PackCx, PackOutput, refusal};
use crate::packs::{pack_state, reason};
use crate::view::{Props, ViewNeeds, ViewResponse};

/// A palette swatch's side.
pub const SWATCH: f32 = 32.0;
/// Room either side of the name on a tile with no picture.
pub const CHIP_PAD: f32 = 8.0;
/// What the eraser is called.
pub const ERASE: &str = "Erase";
/// What the hand-back-to-selecting tool is called.
pub const SELECT: &str = "Select";
/// What a map with no tile set to paint with says.
pub const NO_TILES: &str = "There are no tiles to paint with";
/// How the hand is kept while it holds a kind of thing to place: this,
/// then the kind's name.
const PLACING: &str = "place:";

/// What the palette calls placing a thing of `kind`: `Place start`.
pub fn place_label(kind: &str) -> String {
    format!("Place {}", humanize(kind).to_lowercase())
}

/// `ctl.tile_paint`.
pub struct TilePaint;

/// What the view is told, as the pack reads it: the binding's extras, the
/// component's props over them, and the pack's own params over both
/// (`field` and `link` for `cells_from` and `tiles_via_link`).
fn props_of(cx: &PackCx<'_>) -> Map<String, Value> {
    let mut props: Map<String, Value> = cx
        .binding
        .iter()
        .flat_map(|binding| binding.props.clone())
        .collect();
    props.extend(cx.props.clone());
    for (param, prop) in [("field", "cells_from"), ("link", "tiles_via_link")] {
        if let Some(value) = cx.attached.params.get(param) {
            props.insert(prop.to_owned(), value.clone());
        }
    }
    props
}

/// Why a map can't be painted.
#[derive(Debug, Clone, PartialEq)]
enum Cannot {
    /// It can't be shown: the view says why.
    Unreadable(Unreadable),
    /// It can't be written, for this reason.
    Refused(String),
}

/// The map `slice` is, or why it cannot be painted.
fn map_of<'a>(
    slice: &'a ModelSlice,
    props: &Props<'_>,
    cx: &PackCx<'_>,
) -> Result<Grid<'a>, Cannot> {
    let nowhere = || Cannot::Refused("There is no map to paint here".to_owned());
    let grid = grid_of(slice, props, cx.linked, cx.host)
        .ok_or_else(nowhere)?
        .map_err(Cannot::Unreadable)?;
    if grid.target == Target::Nowhere {
        return Err(nowhere());
    }
    if let Some(item) = grid.item {
        let kind = match grid.target {
            Target::Part { .. } => MutationKind::SetPartValue,
            _ => MutationKind::SetField,
        };
        if let Some(why) = refusal(item.policy, kind, &humanize(&item.kind)) {
            return Err(Cannot::Refused(why));
        }
    }
    Ok(grid)
}

/// What the hand holds.
#[derive(Debug, Clone, PartialEq)]
enum Hand<'a> {
    /// A tile of the palette.
    Tile(&'a Swatch),
    /// A kind of thing to place on the map.
    Place(&'a str),
    /// The eraser.
    Erase,
    /// Nothing: drags select and pan.
    Select,
    /// A tile the palette no longer has.
    Gone,
}

/// What the hand holds, as the pack's state keeps it (`tile`: a tile's
/// place, `place:` and a kind of `places`, `erase` or `select`): the
/// palette's first tile until one is picked.
fn hand<'a>(
    state: &mut ViewState,
    cx: &PackCx<'_>,
    (palette, places): (&'a [Swatch], &'a [String]),
) -> Hand<'a> {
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
        Some(Value::String(word)) if word.starts_with(PLACING) => {
            let kind = word.strip_prefix(PLACING).unwrap_or_default();
            let known = places.iter().find(|known| *known == kind);
            known.map_or(Hand::Gone, |kind| Hand::Place(kind))
        }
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
    let sheet = map.sheet.as_ref();
    let pictured = sheet.and_then(|sheet| tile_picture(cx.host, sheet, one.tile, SWATCH));
    // A tile with no picture (its sheet not made, or not its spec's grid)
    // is a chip with its name on it, whole (live run 12's set was made
    // with no pictures).
    let chip = pictured.is_none().then(|| {
        let font = theme.font(theme.caption_size);
        ui.painter()
            .layout_no_wrap(one.name.clone(), font, theme.text)
    });
    let width = chip
        .as_ref()
        .map_or(SWATCH, |name| (name.size().x + 2.0 * CHIP_PAD).max(SWATCH));
    let (rect, press) = ui.allocate_exact_size(vec2(width, SWATCH), Sense::click());
    ui.painter().rect_filled(rect, 4.0, theme.inset);
    match chip {
        Some(name) => {
            let painter = ui.painter();
            painter.rect_filled(rect.shrink(1.0), 4.0, tile_hue(theme, one.tile));
            painter.galley(rect.center() - name.size() / 2.0, name, theme.text);
        }
        None => {
            let drawn = Drawn {
                sheet,
                rounding: 4.0,
            };
            draw_look(
                ui.painter(),
                cx.host,
                theme,
                &drawn,
                (&Look::Tile(one.tile), rect),
                Some(&one.name),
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
    let press = press.on_hover_text(&one.name);
    press.widget_info(move || egui::WidgetInfo::selected(egui::Role::Button, true, picked, &name));
    press.clicked()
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
        let map = match map_of(slice, &props, cx) {
            Ok(map) => map,
            // The view says why, and offers to start it over.
            Err(Cannot::Unreadable(_)) => return PackOutput::default(),
            Err(Cannot::Refused(why)) => {
                reason(ui, cx, &why);
                return PackOutput::default();
            }
        };
        let palette = map.palette();
        let held = hand(state, cx, (&palette, &map.places));
        let mut chosen: Option<Value> = None;
        if palette.is_empty() {
            reason(ui, cx, NO_TILES);
        }
        ui.horizontal_wrapped(|ui| {
            for one in &palette {
                if swatch(ui, cx, &map, one, held == Hand::Tile(one)) {
                    chosen = Some(json!(one.tile));
                }
            }
            for kind in &map.places {
                let label = place_label(kind);
                if ui
                    .selectable_label(held == Hand::Place(kind), label)
                    .clicked()
                {
                    chosen = Some(json!(format!("{PLACING}{kind}")));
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
        let held = hand(state, cx, (&palette, &map.places));
        let (tool, ink) = match held {
            Hand::Tile(one) => ("paint", json!(one.tile)),
            // The view draws no tile for it: the map shows the thing
            // once it is placed.
            Hand::Place(_) => ("paint", Value::Null),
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
        if response.cells.is_empty() && response.marker.is_none() && !response.fix {
            return out;
        }
        let props = props_of(cx);
        let props = Props::new(&props);
        let map = match map_of(slice, &props, cx) {
            Ok(map) => map,
            Err(Cannot::Unreadable(unreadable)) if response.fix => {
                let policy = match slice {
                    ModelSlice::Item { item } => item.policy,
                    _ => panel_spec::EditPolicy::Locked,
                };
                let start = unreadable.start.map(|change| *change);
                out.mutations
                    .extend(start.filter(|change| policy.permits(change.kind())));
                return out;
            }
            Err(_) => return out,
        };
        if let Some(moved) = &response.marker {
            out.mutations
                .extend(map.move_entity(&moved.pointer, moved.to));
            return out;
        }
        let palette = map.palette();
        let value = match hand(state, cx, (&palette, &map.places)) {
            Hand::Tile(one) => one.value.clone(),
            Hand::Place(kind) => {
                let at = response.cells.last().copied();
                out.mutations
                    .extend(at.and_then(|at| map.place_entity(kind, at)));
                return out;
            }
            Hand::Erase => Value::Null,
            Hand::Select | Hand::Gone => return out,
        };
        // Erasing takes off what stands on the cells before their tiles.
        let lifted = match value {
            Value::Null => map.remove_entities(&response.cells),
            _ => None,
        };
        let change = lifted.or_else(|| map.paint(&response.cells, &value));
        out.mutations.extend(change);
        out
    }
}

#[cfg(test)]
mod tests;
