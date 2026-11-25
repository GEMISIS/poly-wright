//! `view.tile_set`: one item's tile sheet, as its named tiles.
//!
//! Bound to the part that holds to `tile_sheet@1`, it says how many tiles
//! the set names and their size, then shows each tile, in the spec's order,
//! as its own cell of the sheet over the name a map's cell holds it by.
//! The sheet is cut only by its spec ([`Sheet`]): until its picture is
//! known to be exactly the spec's grid, and when it is not, each tile is a
//! swatch in its own hue, and a sheet that is not its spec's grid says why.
//! A sheet not made yet says so.
//!
//! A click picks a tile, for every view of the set on the panel
//! ([`crate::view::PICKED`]): the picked one is ringed here and on the raw
//! sheet. A part held to no `tile_sheet@1` contract, or whose spec isn't
//! complete, shows as invalid with its problems, never cut some other way.

use egui::{Sense, Stroke, Ui, vec2};
use panel_spec::contract::ContractError;
use panel_spec::slice::{ModelSlice, split_slot};

use crate::media::tiles::{tile_hue, tile_picture};
use crate::media::tileset::{Picture, Sheet};
use crate::media::{NOT_MADE, part_name};
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse, pick, picked};

/// What a part that is no tile sheet says.
pub const INVALID_SET: &str =
    "This tile set can't be cut into tiles: its part doesn't hold to its contract (tile_sheet@1)";
/// What a set whose spec names no tile says.
pub const NO_TILES: &str = "This tile set names no tiles yet";
/// The side of a tile's picture.
pub const TILE_SIDE: f32 = 56.0;
/// How wide a tile's cell is: its picture, and room for its name.
pub const CELL_WIDTH: f32 = 92.0;

/// `view.tile_set`.
pub struct TileSet;

/// What is said over a set's tiles: how many it names, and their size.
pub fn tiles_readout(sheet: &Sheet) -> String {
    let side = sheet.spec.tile_size;
    match sheet.spec.tiles.len() {
        1 => format!("1 tile, {side} x {side} px"),
        many => format!("{many} tiles, {side} x {side} px each"),
    }
}

/// The problem of a part that holds to no `tile_sheet@1` contract.
fn no_contract() -> ContractError {
    ContractError::new(
        "",
        "one part held to tile_sheet@1: a tile set's sheet",
        "a part that names no such contract",
    )
    .fix("give the part the tile_sheet@1 contract, with its tile size and its tiles' names")
}

/// The sheet `slice` shows, when it is one item's part held to
/// `tile_sheet@1` with a complete spec; else its problems.
fn sheet_of(cx: &ViewCx<'_>, slice: &ModelSlice) -> Result<Sheet, Vec<ContractError>> {
    let ModelSlice::Asset { item, slot } = slice else {
        return Err(vec![no_contract()]);
    };
    let size = |item: &str, slot: &str| cx.host.image_size(item, slot);
    let sheet = Sheet::of(item, &size).unwrap_or_else(|| Err(vec![no_contract()]))?;
    match split_slot(&sheet.slot).0 == slot {
        true => Ok(sheet),
        false => Err(vec![no_contract()]),
    }
}

impl ViewComponent for TileSet {
    fn id(&self) -> &'static str {
        "view.tile_set"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        _props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        let out = ViewResponse::default();
        let theme = cx.theme;
        if states::stateful(ui, theme, slice, cx.empty_hint) {
            return out;
        }
        let sheet = match sheet_of(cx, slice) {
            Ok(sheet) => sheet,
            Err(errors) => {
                let invalid = states::Invalid {
                    title: INVALID_SET,
                    errors: &errors,
                    fix: None,
                    part: &part_name(slice),
                };
                states::invalid(ui, theme, &invalid);
                return out;
            }
        };
        if sheet.picture == Picture::NotMade {
            states::empty(ui, theme, NOT_MADE);
            return out;
        }
        let names = sheet.names();
        if names.is_empty() {
            states::empty(ui, theme, NO_TILES);
            return out;
        }
        let quiet = |text: String, color| {
            egui::RichText::new(text)
                .size(theme.caption_size)
                .color(color)
        };
        ui.label(quiet(tiles_readout(&sheet), theme.text_secondary));
        // A picture that is not the spec's grid is not cut: why.
        if let Some(problem) = sheet.problem() {
            let why = format!("Its picture is not cut into its tiles: {problem}");
            ui.add(egui::Label::new(quiet(why, theme.warn)).wrap());
        }
        ui.add_space(theme.gap / 2.0);
        let chosen = picked(state, &sheet.item).min(names.len() - 1);
        let mut clicked = None;
        let cell = vec2(CELL_WIDTH, TILE_SIDE + theme.caption_size + 10.0);
        let down = egui::Layout::top_down(egui::Align::Center);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(theme.gap / 2.0, theme.gap);
            for (at, name) in names.iter().enumerate() {
                let response = ui
                    .allocate_ui_with_layout(cell, down, |ui| {
                        ui.set_width(CELL_WIDTH);
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(TILE_SIDE, TILE_SIDE), Sense::click());
                        let rounding = theme.radius / 2;
                        ui.painter().rect_filled(rect, rounding, theme.inset);
                        let inner = rect.shrink(4.0);
                        match tile_picture(cx.host, &sheet, at, TILE_SIDE) {
                            Some((texture, uv)) => {
                                ui.painter().image(texture, inner, uv, egui::Color32::WHITE);
                            }
                            None => {
                                ui.painter()
                                    .rect_filled(inner, rounding, tile_hue(theme, at));
                            }
                        }
                        let on = at == chosen;
                        if on {
                            ui.painter().rect_stroke(
                                rect,
                                rounding,
                                Stroke::new(2.0, theme.accent),
                                egui::StrokeKind::Inside,
                            );
                        }
                        let called = name.clone();
                        response.widget_info(move || {
                            egui::WidgetInfo::selected(egui::Role::Button, true, on, &called)
                        });
                        // A name wider than its cell is cut, and whole on
                        // hover.
                        let text = quiet(name.clone(), theme.text_secondary);
                        ui.add(egui::Label::new(text).truncate());
                        response
                    })
                    .inner;
                if response.clicked() {
                    clicked = Some(at);
                }
            }
        });
        if let Some(at) = clicked {
            pick(state, &sheet.item, at);
        }
        out
    }
}

#[cfg(test)]
mod tests;
