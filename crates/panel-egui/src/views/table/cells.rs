//! What a table's cell shows for a date, a color or a web address
//! ([`crate::values`]): a date in words, a color as a swatch before its
//! hex value, a web address as where it goes, in the color of a link. A
//! value that is none of them is shown as it is stored, like any text.

use egui::{Color32, Rect, Ui, pos2, vec2};
use panel_spec::slice::SliceItem;
use serde_json::Value;

use super::Column;
use crate::fields::FieldKind;
use crate::theme::Theme;
use crate::values;

/// The side of a color's swatch in a row.
pub const SWATCH: f32 = 12.0;
/// The room a swatch takes before its text, its gap with it.
pub const SWATCH_ROOM: f32 = SWATCH + 6.0;

/// What a column's values are read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Held {
    /// As they are stored.
    #[default]
    Plain,
    /// Days, with a time of day when `time`.
    Date {
        /// Whether each has a time of day.
        time: bool,
    },
    /// Colors.
    Color,
    /// Web addresses.
    Url,
}

impl Held {
    /// What a column of fields of `kind` is read as.
    pub fn of(kind: &FieldKind) -> Self {
        match kind {
            FieldKind::Date { time } => Self::Date { time: *time },
            FieldKind::Color => Self::Color,
            FieldKind::Url => Self::Url,
            _ => Self::Plain,
        }
    }

    /// The kind of field it reads, when it reads one its own way.
    fn kind(self) -> Option<FieldKind> {
        match self {
            Self::Plain => None,
            Self::Date { time } => Some(FieldKind::Date { time }),
            Self::Color => Some(FieldKind::Color),
            Self::Url => Some(FieldKind::Url),
        }
    }

    /// `stored`, as its cell reads: a date in words, a color's hex value,
    /// a web address without how it starts. `None` for a text that is none
    /// of them, and for a column read as stored.
    pub fn said(self, stored: &str) -> Option<String> {
        values::said(&self.kind()?, &Value::from(stored))
    }
}

/// What `item` holds for `column` as text, when it holds text.
fn stored<'a>(item: &'a SliceItem, column: &Column) -> Option<&'a str> {
    item.fields.get(&column.spec).and_then(Value::as_str)
}

/// The color `item` holds for `column`, when the column is of colors and
/// it holds one: its cell starts with a swatch of it.
pub fn swatch_of(item: &SliceItem, column: &Column) -> Option<[u8; 3]> {
    let text = stored(item, column).filter(|_| column.held == Held::Color)?;
    values::color(text)
}

/// The room before the text of `column`'s cell for `item`: a swatch's,
/// when it has one.
pub fn lead(item: &SliceItem, column: &Column) -> f32 {
    match swatch_of(item, column) {
        Some(_) => SWATCH_ROOM,
        None => 0.0,
    }
}

/// The color `column`'s text for `item` is painted in: a link's for a web
/// address that opens, else the text's own.
pub fn tint(theme: &Theme, item: &SliceItem, column: &Column) -> Color32 {
    let link = column.held == Held::Url && stored(item, column).is_some_and(values::opens);
    match link {
        true => theme.accent,
        false => theme.text,
    }
}

/// Paint `rgb` as a swatch starting at `x`, centred on `y`.
pub fn paint_swatch(ui: &Ui, theme: &Theme, rgb: [u8; 3], x: f32, y: f32) {
    let rect = Rect::from_min_size(pos2(x, y - SWATCH / 2.0), vec2(SWATCH, SWATCH));
    let [red, green, blue] = rgb;
    ui.painter()
        .rect_filled(rect, 3.0, Color32::from_rgb(red, green, blue));
    ui.painter().rect_stroke(
        rect,
        3.0,
        egui::Stroke::new(1.0, theme.border),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests;
