//! What tells the user a chart runs on past its canvas, and the ways to
//! move what shows. Over each edge that hides part of the chart the
//! canvas's own fill fades the chart out and a soft shade darkens the
//! edge, so it shows over bare canvas and over nodes in both themes; both
//! follow the canvas's rounded corners. A band along the canvas's top,
//! kept clear of the chart, holds "Show all" (the whole chart, however
//! small) and "Back to start" (where it was first drawn): side by side
//! when they fit across, else one above the other.

use egui::{Color32, Mesh, Pos2, Rect, Ui, Vec2, pos2, vec2};

use super::scale::Hidden;
use crate::controls::{self, ButtonStyle};

/// The button that shows the whole chart, offered while part of it is
/// hidden.
pub const SHOW_ALL: &str = "Show all";
/// The button that brings a moved or zoomed chart back to where it was
/// first drawn.
pub const BACK: &str = "Back to start";

/// How far the fill's fade reaches into the canvas, at most.
pub const FADE: f32 = 28.0;
/// How far the shade reaches into the canvas, at most.
pub const SHADE: f32 = 14.0;
/// The space around the buttons in their band.
pub const BAND_PAD: f32 = 6.0;

/// The colours over a hidden edge: the canvas's fill, and the shade.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Veil {
    /// The canvas's own fill, which the chart fades into.
    pub fill: Color32,
    /// The shade along the edge.
    pub shade: Color32,
}

impl Veil {
    /// The veil over a canvas filled `fill`: a darker shade on a dark one,
    /// where a light one would not show.
    pub fn over(fill: Color32) -> Self {
        let [r, g, b, _] = fill.to_array();
        let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
        let alpha = if luma < 128.0 { 150 } else { 40 };
        Self {
            fill,
            shade: Color32::from_black_alpha(alpha),
        }
    }
}

/// The fades over each edge of `area` (the part of the canvas the chart
/// is drawn in) that hides part of the chart: for each such edge the
/// fill's fade, then the shade; none for the others. `radii` round its
/// top corners and its bottom ones (the top's are square under a band).
pub fn fades(area: Rect, radii: (f32, f32), veil: Veil, hidden: Hidden) -> Vec<Mesh> {
    let (wide, tall) = (area.width(), area.height());
    let (top, bottom) = radii;
    let sides = [
        (
            hidden.left,
            (area.left_top(), Vec2::Y, Vec2::X),
            tall,
            wide,
            (top, bottom),
        ),
        (
            hidden.right,
            (area.right_top(), Vec2::Y, -Vec2::X),
            tall,
            wide,
            (top, bottom),
        ),
        (
            hidden.top,
            (area.left_top(), Vec2::X, Vec2::Y),
            wide,
            tall,
            (top, top),
        ),
        (
            hidden.bottom,
            (area.left_bottom(), Vec2::X, -Vec2::Y),
            wide,
            tall,
            (bottom, bottom),
        ),
    ];
    sides
        .into_iter()
        .filter(|side| side.0)
        .flat_map(|(_, edge, length, depth, ends)| {
            [
                strip(
                    edge,
                    (length, FADE.min(depth / 3.0)),
                    ends,
                    (veil.fill, Color32::TRANSPARENT),
                ),
                strip(
                    edge,
                    (length, SHADE.min(depth / 4.0)),
                    ends,
                    (veil.shade, Color32::TRANSPARENT),
                ),
            ]
        })
        .collect()
}

/// A gradient along one edge `length` long from `start`, running `along`
/// it and reaching `reach` `inward`: `colors.0` at the edge to `colors.1`,
/// its outer side following the corners rounded by `ends` (at its start,
/// at its end).
fn strip(
    (start, along, inward): (Pos2, Vec2, Vec2),
    (length, reach): (f32, f32),
    ends: (f32, f32),
    colors: (Color32, Color32),
) -> Mesh {
    let first = ends.0.clamp(0.0, length / 2.0);
    let last = ends.1.clamp(0.0, length / 2.0);
    let mut mesh = Mesh::default();
    for t in stops(length, (first, last)) {
        let bend = if t <= first {
            corner(first, t)
        } else {
            corner(last, length - t)
        };
        let outer = start + along * t + inward * bend;
        mesh.colored_vertex(outer, colors.0);
        mesh.colored_vertex(outer + inward * reach, colors.1);
    }
    let pairs = mesh.vertices.len() as u32 / 2;
    for at in 0..pairs.saturating_sub(1) {
        let a = 2 * at;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    mesh
}

/// The points along an edge `length` long the gradient is drawn through:
/// a few round each corner (of the radii `first` and `last`), so the
/// outline bends with them.
fn stops(length: f32, (first, last): (f32, f32)) -> Vec<f32> {
    const STEPS: u16 = 8;
    let step = |radius: f32, at: u16| radius * f32::from(at) / f32::from(STEPS);
    (0..=STEPS)
        .map(|at| step(first, at))
        .chain((0..=STEPS).map(|at| length - last + step(last, at)))
        .collect()
}

/// How far in from a straight edge the outline of a corner rounded by
/// `radius` is, `near` along from the end of the edge.
pub fn corner(radius: f32, near: f32) -> f32 {
    if near >= radius {
        return 0.0;
    }
    let off = radius - near;
    radius - (radius * radius - off * off).max(0.0).sqrt()
}

/// What the user asked of the buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// Show the whole chart.
    ShowAll,
    /// Back to where it was first drawn.
    Back,
}

/// The sizes of "Show all" and "Back to start" as `ui` draws them.
pub fn sizes(ui: &Ui) -> (Vec2, Vec2) {
    let size = |label: &str| {
        let text = egui::WidgetText::from(label).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Button,
        );
        let padded = text.size() + 2.0 * ui.spacing().button_padding;
        vec2(padded.x, padded.y.max(ui.spacing().interact_size.y))
    };
    (size(SHOW_ALL), size(BACK))
}

/// Where the buttons of `sizes` go in a band along the top of `canvas`,
/// `gap` apart: "Show all" at its right, "Back to start" left of it when
/// both fit across, else under it. Their places, and the band's height.
pub fn band(canvas: Rect, sizes: (Vec2, Vec2), gap: f32) -> ((Rect, Rect), f32) {
    let (all, back) = sizes;
    let right = canvas.right() - BAND_PAD;
    let top = canvas.top() + BAND_PAD;
    let all_at = Rect::from_min_size(pos2(right - all.x, top), all);
    let across = all.x + gap + back.x <= canvas.width() - 2.0 * BAND_PAD;
    let back_at = if across {
        Rect::from_min_size(pos2(all_at.left() - gap - back.x, top), back)
    } else {
        Rect::from_min_size(pos2(right - back.x, all_at.bottom() + gap), back)
    };
    let height = all_at.union(back_at).bottom() - canvas.top() + BAND_PAD;
    ((all_at, back_at), height)
}

/// Offer "Show all" and "Back to start" (each when `offer` says) at their
/// `places`, drawn inside `canvas` only. The one clicked, if any.
pub fn buttons(
    ui: &mut Ui,
    places: (Rect, Rect),
    canvas: Rect,
    offer: (bool, bool),
) -> Option<Asked> {
    let mut asked = None;
    for (on, place, label, what) in [
        (offer.0, places.0, SHOW_ALL, Asked::ShowAll),
        (offer.1, places.1, BACK, Asked::Back),
    ] {
        if !on {
            continue;
        }
        let mut at = ui.new_child(egui::UiBuilder::new().max_rect(place));
        at.set_clip_rect(canvas.intersect(ui.clip_rect()));
        if controls::button(&mut at, label, ButtonStyle::Secondary, true).clicked() {
            asked = Some(what);
        }
    }
    asked
}

#[cfg(test)]
mod tests;
