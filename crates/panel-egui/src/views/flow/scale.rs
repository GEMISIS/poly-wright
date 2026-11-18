//! The geometry of a flowchart in its canvas: how far it is scaled to fit
//! across (height is free), where it is placed, how far it may be moved,
//! and where it ends up when zoomed about a point.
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

/// The scale that shows a chart `chart` wide whole across a room `room`
/// wide: never above 1 (a small chart is not blown up) and never below
/// `floor`. Height is free: a canvas takes the whole height of what it
/// draws.
pub fn fitted(floor: f32, chart: f32, room: f32) -> f32 {
    (room.max(0.0) / chart.max(1.0)).min(1.0).max(floor)
}

/// How much of `room` the `drawn` chart leaves either side of itself, per
/// axis: half of what is spare while it fits that axis (centred), and
/// nothing once it overflows it (it starts at the top or the left).
pub fn spare(room: Vec2, drawn: Vec2) -> Vec2 {
    ((room - drawn) / 2.0).max(vec2(0.0, 0.0))
}

/// Where the `drawn` chart's top-left goes in `room`, before any pan:
/// centred across while it fits across; down, where its top is at rest
/// (`rest`, its height at zoom 1), centred in a room taller than that, so
/// a chart zoomed out keeps its top where it was; at the top of an axis it
/// overflows.
pub fn place(room: Vec2, drawn: Vec2, rest: f32) -> Vec2 {
    let down = if drawn.y > room.y {
        0.0
    } else {
        ((room.y - rest) / 2.0).max(0.0)
    };
    vec2(spare(room, drawn).x, down)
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

/// The scale where the whole of a chart `chart` wide shows across a room
/// `room` wide (never above 1): where zooming out stops. Height is free,
/// so it is judged across alone, and does not follow the canvas's own
/// height.
pub fn whole(chart: f32, room: f32) -> f32 {
    (room.max(0.0) / chart.max(1.0)).min(1.0)
}

/// A font size for `size` at `scale`: down to a quarter of a point, never
/// up, so text is never wider than the box scaled with it and the sizes
/// are few.
pub fn sized(size: f32, scale: f32) -> f32 {
    (size * scale * 4.0).floor() / 4.0
}

/// The pan that keeps the point of the chart under `anchor` (a position in
/// the room) where it is when the scale goes from `from` to `to`: the
/// chart is `chart` at scale 1 and `rest` tall at rest (see [`place`]).
pub fn zoomed_pan(
    (pan, anchor): (Vec2, Vec2),
    room: Vec2,
    (chart, rest): (Vec2, f32),
    (from, to): (f32, f32),
) -> Vec2 {
    let origin = place(room, chart * from, rest) + pan;
    let under = (anchor - origin) / from;
    let wanted = anchor - under * to;
    wanted - place(room, chart * to, rest)
}

/// How far across a chart drawn from the start of a room `room` wide can
/// reach before any of it is hidden: the room, the canvas's `margin` past
/// its far side, and half a point. [`hidden`] uses the same, so "hides
/// part" means one thing.
pub fn seen(room: f32, margin: f32) -> f32 {
    room + margin + SLACK
}

/// Half a point: no part of a chart.
const SLACK: f32 = 0.5;

/// How much of a chart `chart` wide shows across at `floor` in what a
/// canvas `seen` holds (see [`seen`]): the share of its width, 1 when all
/// of it shows. Height is free: a canvas takes the whole height of what it
/// draws.
pub fn shown(floor: f32, chart: f32, seen: f32) -> f32 {
    (seen.max(0.0) / (chart * floor).max(1.0)).min(1.0)
}

/// Whether a chart is drawn the other way (laid out across instead of
/// down, or down instead of across), by width alone: when, at `floor`,
/// its `author`'s layout (that wide) hides part of it across what a
/// canvas `seen` holds and the `other` layout (its width asked for only
/// then) hides less. The author's way is kept whenever it fits across,
/// and on a tie. It is decided from these widths alone, so the same pane
/// always gets the same layout and a resize crosses from one to the other
/// once.
pub fn turned(floor: f32, author: f32, other: impl FnOnce() -> f32, seen: f32) -> bool {
    let theirs = shown(floor, author, seen);
    theirs < 1.0 && shown(floor, other(), seen) > theirs
}

/// Whether a chart is drawn the other way in a canvas with a height to fit
/// as well as a width: its pane's share of the panel's first screen. The
/// `author`'s layout and the `other` are their sizes at scale 1, the room
/// is `room` inside the margins (across, and down that share), and `seen`
/// is what the canvas holds across (see [`seen`]).
///
/// Width comes first, as in [`turned`]: a layout that hides part of the
/// chart across at `floor` loses to one that hides less. When both show
/// whole across, the one that shows the whole chart largest inside the room
/// ([`largest`]) is drawn, so a long chain is not a thin column in a wide,
/// short pane, nor a strip of small boxes in a narrow, tall one. The
/// author's way is kept on a tie. It is decided from these sizes alone:
/// the same sizes always give the same layout.
pub fn turned_to_fit(floor: f32, (author, other): (Vec2, Vec2), room: Vec2, seen: f32) -> bool {
    let (theirs, mine) = (shown(floor, author.x, seen), shown(floor, other.x, seen));
    if theirs < 1.0 || mine < 1.0 {
        return mine > theirs;
    }
    largest(other, room) > largest(author, room)
}

/// The scale that shows the whole of a chart `chart` big (at scale 1)
/// inside `room`, never above 1: how large it is seen whole there. A room
/// with no height left counts as a point, so a chart is still judged by
/// its width.
pub fn largest(chart: Vec2, room: Vec2) -> f32 {
    let room = room.max(Vec2::splat(1.0));
    let chart = chart.max(Vec2::splat(1.0));
    (room.x / chart.x).min(room.y / chart.y).min(1.0)
}

/// The edges of its canvas a drawn chart runs past, so hides something
/// behind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hidden {
    /// Something lies past the left edge.
    pub left: bool,
    /// Past the right edge.
    pub right: bool,
    /// Past the top edge.
    pub top: bool,
    /// Past the bottom edge.
    pub bottom: bool,
}

impl Hidden {
    /// Whether any part of the chart is hidden.
    pub fn any(self) -> bool {
        self.left || self.right || self.top || self.bottom
    }
}

/// The edges a chart `drawn` that big, its top-left at `at` in the room,
/// runs past: the room is `room` and the canvas `margin` more on each side,
/// so a chart only in the margin hides nothing. Half a point is no part.
pub fn hidden(room: Vec2, drawn: Vec2, at: Vec2, margin: f32) -> Hidden {
    let slack = margin + SLACK;
    let end = at + drawn;
    Hidden {
        left: at.x < -slack,
        right: end.x > room.x + slack,
        top: at.y < -slack,
        bottom: end.y > room.y + slack,
    }
}

#[cfg(test)]
mod tests;
