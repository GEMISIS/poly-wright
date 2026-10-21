//! What `raster` is told: the tool its gestures use (its `tool` port), and
//! the ops it applies (its `ops` port). Each op names its `op`; colors are
//! `#rrggbb` or `#rrggbbaa` (the color in hand when absent), places are in
//! pixels, and `frame` is the frame shown when absent.

use egui::Color32;
use serde_json::Value;

use super::sheet::{Sheet, parse_hex};
use super::view::line_between;
use super::{area, index, number, point, points};

/// What a gesture on the canvas does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tool {
    /// Paint pixels.
    #[default]
    Pencil,
    /// Make pixels transparent.
    Eraser,
    /// Fill an area of one color.
    Fill,
    /// A straight line.
    Line,
    /// A rectangle, outlined or filled.
    Rect,
    /// Take the color under the pointer.
    Picker,
    /// Select an area.
    Select,
    /// Nothing: gestures only emit `pointer`.
    None,
}

/// Every tool by name.
pub(crate) const TOOLS: [(&str, Tool); 8] = [
    ("pencil", Tool::Pencil),
    ("eraser", Tool::Eraser),
    ("fill", Tool::Fill),
    ("line", Tool::Line),
    ("rect", Tool::Rect),
    ("picker", Tool::Picker),
    ("select", Tool::Select),
    ("none", Tool::None),
];

/// The tool in hand and how it paints.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Brush {
    /// What a gesture does.
    pub tool: Tool,
    /// The color it paints, overriding the color in hand.
    pub color: Option<Color32>,
    /// Whether a rectangle is filled.
    pub filled: bool,
    /// How far a fill spreads into nearby colors, 0-255 per channel.
    pub tolerance: u8,
}

/// The brush a `tool` value names: a tool's name, or `{"tool", "color",
/// "fill", "tolerance"}`; an unknown tool does nothing.
pub(crate) fn brush(value: &Value) -> Brush {
    let name = value
        .as_str()
        .or_else(|| value.get("tool").and_then(Value::as_str))
        .unwrap_or_default();
    let tool = TOOLS
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(Tool::None, |(_, tool)| *tool);
    Brush {
        tool,
        color: value
            .get("color")
            .and_then(Value::as_str)
            .and_then(parse_hex),
        filled: value.get("fill").and_then(Value::as_bool).unwrap_or(false),
        tolerance: tolerance(value),
    }
}

/// The tolerance an op or tool names, 0 when none.
fn tolerance(value: &Value) -> u8 {
    number(value, "tolerance").map_or(0, |t| t.clamp(0.0, 255.0) as u8)
}

/// Where ops act, which they may change: the frame shown and the
/// selection.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Cursor {
    /// The frame shown.
    pub frame: usize,
    /// The selected area, `[x, y, w, h]`.
    pub selection: Option<[usize; 4]>,
    /// Whether an op changed the selection.
    pub selected: bool,
}

/// Apply `op` to `sheet`, with `ink` the color in hand.
pub(crate) fn apply(sheet: &mut Sheet, cursor: &mut Cursor, op: &Value, ink: Color32) {
    let count = sheet.frames.len();
    let frame = index(op, "frame")
        .filter(|frame| *frame < count)
        .unwrap_or(cursor.frame);
    let color = named(op, "color").unwrap_or(ink);
    match op.get("op").and_then(Value::as_str).unwrap_or_default() {
        "set" => points(op)
            .into_iter()
            .for_each(|at| sheet.put(frame, at, color)),
        "erase" => points(op)
            .into_iter()
            .for_each(|at| sheet.put(frame, at, Color32::TRANSPARENT)),
        "clear" => {
            let whole = [0, 0, sheet.width, sheet.height];
            let target = match area(op) {
                Some(asked) => sheet.clip(asked),
                None => Some(cursor.selection.unwrap_or(whole)),
            };
            if let Some(target) = target {
                sheet.paint(frame, target, Color32::TRANSPARENT);
            }
        }
        "line" => {
            if let (Some(a), Some(b)) = (point(op, "from"), point(op, "to")) {
                sheet.line_any(frame, a, b, color);
            }
        }
        "rect" => rect(sheet, frame, op, color),
        "fill" => {
            if let Some(at) = points(op).first().and_then(|at| sheet.inside(*at)) {
                sheet.fill(frame, at, color, tolerance(op));
            }
        }
        "stamp" => stamp(sheet, frame, op),
        "replace" => {
            if let (Some(from), Some(to)) = (named(op, "from"), named(op, "to")) {
                sheet.replace(frame, from, to, tolerance(op));
            }
        }
        "frame_add" => cursor.frame = sheet.add_frame(frame),
        "frame_delete" => cursor.frame = sheet.remove_frame(frame),
        "frame_select" => cursor.frame = frame,
        "select" => {
            cursor.selection = area(op).and_then(|asked| sheet.clip(asked));
            cursor.selected = true;
        }
        _ => {}
    }
}

/// The color an op names as `key`.
fn named(op: &Value, key: &str) -> Option<Color32> {
    op.get(key).and_then(Value::as_str).and_then(parse_hex)
}

/// A rectangle: its outline, or filled with `"fill": true`.
fn rect(sheet: &mut Sheet, frame: usize, op: &Value, color: Color32) {
    let Some([x, y, w, h]) = area(op).filter(|[_, _, w, h]| *w > 0 && *h > 0) else {
        return;
    };
    if op.get("fill").and_then(Value::as_bool).unwrap_or(false) {
        if let Some(target) = sheet.clip([x, y, w, h]) {
            sheet.paint(frame, target, color);
        }
        return;
    }
    let (right, bottom) = (x + w - 1, y + h - 1);
    for (a, b) in [
        ([x, y], [right, y]),
        ([right, y], [right, bottom]),
        ([x, bottom], [right, bottom]),
        ([x, y], [x, bottom]),
    ] {
        for at in line_between(a, b) {
            sheet.put(frame, at, color);
        }
    }
}

/// Paste pixels at `x`, `y`: `pixels` (colors row by row, `width` to a
/// row), or the area `from` (`{"x", "y", "width", "height", "frame"}`) of
/// the picture as it was.
fn stamp(sheet: &mut Sheet, frame: usize, op: &Value) {
    let Some(at) = points(op).first().copied() else {
        return;
    };
    let source = op.get("from").and_then(|from| {
        let taken = index(from, "frame")
            .filter(|frame| *frame < sheet.frames.len())
            .unwrap_or(frame);
        let target = sheet.clip(area(from)?)?;
        Some((target[2], sheet.region(taken, target)))
    });
    let given = || {
        let width = index(op, "width")?;
        let list = op.get("pixels")?.as_array()?;
        let colors = list.iter().map(|item| {
            item.as_str()
                .and_then(parse_hex)
                .unwrap_or(Color32::TRANSPARENT)
        });
        Some((width, colors.collect()))
    };
    if let Some((width, pixels)) = source.or_else(given) {
        sheet.stamp(frame, at, width, &pixels);
    }
}
