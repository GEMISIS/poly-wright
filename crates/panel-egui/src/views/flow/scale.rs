//! The geometry of a flowchart in its canvas: how far it is scaled to fit,
//! how far it may be moved, and where it ends up when zoomed about a point.
//! Pure functions of sizes, so the drawing and the tests share them.

use egui::{Vec2, vec2};

use crate::theme::Theme;

/// The smallest scale a chart is fitted down to. Boxes and every text in
/// them follow one scale, and the smallest text a chart draws is its
/// caption (edge labels, subtitles, group titles). A node's title, in the
/// body size, is never drawn smaller than the theme's caption size, so at
/// the floor the caption text is at the caption size times the caption
/// over the body: the least the theme itself calls readable. A chart that
/// needs less than this is drawn at it, and moved, not shrunk further.
pub fn floor(theme: &Theme) -> f32 {
    (theme.caption_size / theme.body_size).clamp(0.1, 1.0)
}

/// The scale that shows a `chart` whole in `room`, by the axis that is
/// tighter: never above 1 (a small chart is not blown up) and never below
/// `floor`.
pub fn fitted(floor: f32, chart: Vec2, room: Vec2) -> f32 {
    let across = room.x.max(0.0) / chart.x.max(1.0);
    let down = room.y.max(0.0) / chart.y.max(1.0);
    across.min(down).min(1.0).max(floor)
}

/// How much of `room` the `drawn` chart leaves either side of itself, per
/// axis: half of what is spare while it fits that axis (centred), and
/// nothing once it overflows it (it starts at the top or the left).
pub fn spare(room: Vec2, drawn: Vec2) -> Vec2 {
    ((room - drawn) / 2.0).max(vec2(0.0, 0.0))
}

/// `pan` kept where the `drawn` chart stays in view in `room`: an axis it
/// overflows runs from its far edge to its start (top or left); an axis it
/// fits has no pan (the chart is centred there, and is not moved).
pub fn clamp_pan(pan: Vec2, room: Vec2, drawn: Vec2) -> Vec2 {
    let axis = |pan: f32, room: f32, drawn: f32| {
        if drawn > room {
            pan.clamp(room - drawn, 0.0)
        } else {
            0.0
        }
    };
    vec2(axis(pan.x, room.x, drawn.x), axis(pan.y, room.y, drawn.y))
}

/// The scale where the whole `chart` shows in `room` (never above 1): where
/// zooming out stops.
pub fn whole(chart: Vec2, room: Vec2) -> f32 {
    fitted(0.0, chart, room)
}

/// A font size for `size` at `scale`: down to a quarter of a point, never
/// up, so text is never wider than the box scaled with it and the sizes
/// are few.
pub fn sized(size: f32, scale: f32) -> f32 {
    (size * scale * 4.0).floor() / 4.0
}

/// The pan that keeps the point of the chart under `anchor` (a position in
/// the room) where it is when the scale goes from `from` to `to`.
pub fn zoomed_pan(
    (pan, anchor): (Vec2, Vec2),
    room: Vec2,
    chart: Vec2,
    (from, to): (f32, f32),
) -> Vec2 {
    let origin = spare(room, chart * from) + pan;
    let under = (anchor - origin) / from;
    let wanted = anchor - under * to;
    wanted - spare(room, chart * to)
}

#[cfg(test)]
mod tests;
