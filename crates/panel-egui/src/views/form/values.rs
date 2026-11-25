//! The controls of a date, a color and a web address ([`crate::values`]),
//! in a form and in a cell of a table of rows, and how each reads where it
//! is not edited.
//!
//! Each is typed as the text it is stored as, so a value that is none (one
//! an agent or an import wrote, or one half typed) stays in its box as it
//! is, with what is wrong said by the form. A color has a swatch that opens
//! a palette beside its box; a web address that opens has a link under it.
//!
//! The palette is drawn here, not egui's own picker: that one carries a
//! copy button whose glyph the app's fonts lack, and commits a color for
//! every shade a drag passes over.

use egui::{Color32, Id, Response, Ui, vec2};
use serde_json::Value;

use super::control::{Edit, Place};
use crate::controls::{self, settled};
use crate::fields::{Field, FieldKind, json_text};
use crate::theme::Theme;
use crate::values::{self, COLOR_HINT, DATE_HINT, MOMENT_HINT, URL_HINT};

/// What a color nobody set shows in its swatch, until one is picked.
pub const NO_COLOR: [u8; 3] = [128, 128, 128];
/// How wide a color's hex box is.
pub const HEX_WIDTH: f32 = 96.0;
/// The side of the swatch a color is read by.
pub const SWATCH: f32 = 14.0;
/// What a color's swatch is called after its field, for whoever can't
/// see it.
pub const PICK: &str = "pick a color";
/// How many colors a row of the palette holds.
pub const PALETTE_HUES: usize = 12;
/// The saturation and value of each row of hues in the palette, deep
/// first.
pub const PALETTE_SHADES: [(f32, f32); 4] = [(1.0, 0.55), (0.85, 0.9), (0.5, 1.0), (0.2, 1.0)];
/// The side of a color in the palette, and the gap between two.
const PALETTE_CELL: f32 = 18.0;
/// The gap between two colors of the palette.
const PALETTE_GAP: f32 = 3.0;
/// What the link under a web address says before where it goes.
pub const OPEN: &str = "Open";

/// How `field`'s value is written, as an empty box shows it.
fn example(field: &Field) -> &'static str {
    match field.kind {
        FieldKind::Date { time: true } => MOMENT_HINT,
        FieldKind::Date { time: false } => DATE_HINT,
        FieldKind::Color => COLOR_HINT,
        _ => URL_HINT,
    }
}

/// What `field`'s empty box says in `place`: in a form what its kind says
/// to put in it, else how it is written; in a cell its column's name.
fn hint<'f>(field: &'f Field, place: Place<'_>) -> &'f str {
    match place {
        Place::Form => field.hint.as_deref().unwrap_or(example(field)),
        Place::Cell(_) => &field.label,
    }
}

/// `field`'s control for `current` in `place`, for a date, a color or a
/// web address. What the user did, if anything.
pub fn control(
    ui: &mut Ui,
    field: &Field,
    id: Id,
    place: Place<'_>,
    current: &Value,
) -> Option<Edit> {
    match (&field.kind, place) {
        (FieldKind::Color, Place::Form) => color(ui, field, id, current),
        (FieldKind::Url, Place::Form) => url(ui, field, id, current),
        _ => typed(ui, field, id, place, current),
    }
}

/// A box the value is typed in as it is stored, committed when it
/// settles. In a cell, one that doesn't fit says what is wrong on hover
/// (a form says it under the field).
fn typed(ui: &mut Ui, field: &Field, id: Id, place: Place<'_>, current: &Value) -> Option<Edit> {
    let mut text = json_text(current);
    let hint = hint(field, place);
    let response = controls::text_field(ui, id, place.label(field), hint, false, &mut text);
    place.name(ui, &response);
    let wrong = values::problem(&field.kind, current).filter(|_| place != Place::Form);
    let response = match wrong {
        Some(why) => response.on_hover_text(why),
        None => response,
    };
    Edit::when(Value::String(text), response.changed(), settled(&response))
}

/// A color: a swatch that opens a palette to pick from, beside the box
/// its hex value is typed in. A pick is committed at once; what is typed,
/// when it settles.
fn color(ui: &mut Ui, field: &Field, id: Id, current: &Value) -> Option<Edit> {
    let mut text = json_text(current);
    let (picked, changed, settled) = ui
        .vertical(|ui| {
            let name = ui.label(&field.label);
            ui.horizontal(|ui| {
                let picked = well(ui, &field.label, values::color(&text));
                if let Some(rgb) = picked {
                    text = values::hex(rgb);
                }
                let edit = egui::TextEdit::singleline(&mut text)
                    .id(id)
                    .hint_text(hint(field, Place::Form))
                    .desired_width(HEX_WIDTH);
                let typed = ui.add(edit).labelled_by(name.id);
                (picked.is_some(), typed.changed(), settled(&typed))
            })
            .inner
        })
        .inner;
    Edit::when(Value::String(text), picked || changed, picked || settled)
}

/// The swatch of a color field called `label`, showing `held` (grey for
/// none), which opens the palette when pressed; the color picked from it
/// this frame, if one was.
fn well(ui: &mut Ui, label: &str, held: Option<[u8; 3]>) -> Option<[u8; 3]> {
    let side = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), egui::Sense::click());
    paint(ui, rect, held.unwrap_or(NO_COLOR));
    let name = format!("{label}: {PICK}");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, name.clone()));
    let mut picked = None;
    egui::Popup::menu(&response).show(|ui| {
        ui.spacing_mut().item_spacing = vec2(PALETTE_GAP, PALETTE_GAP);
        for row in palette().chunks(PALETTE_HUES) {
            ui.horizontal(|ui| {
                for rgb in row {
                    let (rect, cell) = ui.allocate_exact_size(
                        vec2(PALETTE_CELL, PALETTE_CELL),
                        egui::Sense::click(),
                    );
                    paint(ui, rect, *rgb);
                    let hex = values::hex(*rgb);
                    cell.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, hex.clone())
                    });
                    if cell.clicked() {
                        picked = Some(*rgb);
                    }
                }
            });
        }
    });
    picked
}

/// The colors a color's palette offers, row by row, [`PALETTE_HUES`] to a
/// row: a row of greys from black to white, then every hue from deep to
/// pale. Any other color is typed as its hex value.
pub fn palette() -> Vec<[u8; 3]> {
    let last = (PALETTE_HUES - 1) as f32;
    let greys = (0..PALETTE_HUES).map(|at| {
        let level = (at as f32 / last * 255.0).round() as u8;
        [level, level, level]
    });
    let shades = PALETTE_SHADES.iter().flat_map(|(saturation, value)| {
        (0..PALETTE_HUES).map(move |at| {
            let hue = at as f32 / PALETTE_HUES as f32;
            egui::ecolor::Hsva::new(hue, *saturation, *value, 1.0).to_srgb()
        })
    });
    greys.chain(shades).collect()
}

/// Fill `rect` with `rgb`, a hairline round it so a color near the
/// background's still shows.
fn paint(ui: &Ui, rect: egui::Rect, rgb: [u8; 3]) {
    let [red, green, blue] = rgb;
    ui.painter()
        .rect_filled(rect, 3.0, Color32::from_rgb(red, green, blue));
    let edge = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter()
        .rect_stroke(rect, 3.0, edge, egui::StrokeKind::Inside);
}

/// A web address: the box it is typed in, and under it a link that opens
/// it, once it is one that opens.
fn url(ui: &mut Ui, field: &Field, id: Id, current: &Value) -> Option<Edit> {
    let mut text = json_text(current);
    let hint = hint(field, Place::Form);
    let response = controls::text_field(ui, id, &field.label, hint, false, &mut text);
    if values::opens(&text) {
        link(ui, &text, &format!("{OPEN} {}", values::url_said(&text)));
    }
    Edit::when(Value::String(text), response.changed(), settled(&response))
}

/// A link saying `label` that opens `url` in the browser.
fn link(ui: &mut Ui, url: &str, label: &str) -> Response {
    ui.add(egui::Hyperlink::from_label_and_url(label, url.trim()).open_in_new_tab(true))
}

/// A square of `rgb`, `side` points a side.
pub fn swatch(ui: &mut Ui, rgb: [u8; 3], side: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
    paint(ui, rect, rgb);
    response
}

/// `value` of `field` as it reads where it is not edited, when it is a
/// date, a color or a web address that fits: a date in words, a color as a
/// swatch beside its hex value, a web address as a link that opens.
/// Whether it was drawn: anything else is left to be shown as it is.
pub fn read(ui: &mut Ui, theme: &Theme, field: &Field, value: &Value) -> bool {
    let Some(said) = values::said(&field.kind, value) else {
        return false;
    };
    let text = egui::RichText::new(&said).color(theme.text);
    match (&field.kind, value.as_str()) {
        (FieldKind::Color, _) => {
            ui.horizontal(|ui| {
                let rgb = values::color(&said).unwrap_or(NO_COLOR);
                swatch(ui, rgb, SWATCH);
                ui.label(text);
            });
        }
        (FieldKind::Url, Some(url)) => {
            link(ui, url, &said);
        }
        _ => {
            ui.add(egui::Label::new(text).wrap());
        }
    }
    true
}

#[cfg(test)]
mod tests;
