//! Line icons and the logo mark, painted with egui's painter so they never
//! depend on a font.
//!
//! Every icon is drawn on a 16-point grid with a 1.5-point stroke and round
//! ends, scaled to the size asked for:
//!
//! ```ignore
//! icons::show(ui, Icon::Folder, 16.0, colors(ui).text_secondary);
//! icons::paint(ui.painter(), rect, Icon::Check, colors(ui).success);
//! icons::logo(ui, 28.0);
//! ```

use std::f32::consts::TAU;

use crate::theme::Palette;
use eframe::egui::{
    self, Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, epaint::PathShape, epaint::PathStroke, vec2,
};

/// The stroke of a line icon on its 16-point grid.
pub const STROKE: f32 = 1.5;

/// Every icon the shell draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    /// Back.
    ArrowLeft,
    /// Forward, "go".
    ArrowRight,
    /// Send; move up.
    ArrowUp,
    /// Move down.
    ArrowDown,
    /// A collapsed disclosure, a crumb separator.
    ChevronRight,
    /// An expanded disclosure, a menu.
    ChevronDown,
    /// Add.
    Plus,
    /// Less, such as zooming out.
    Minus,
    /// Fit to the view: four corners.
    Fit,
    /// Close.
    Close,
    /// Done.
    Check,
    /// Stop: a filled square.
    Stop,
    /// More actions: three dots.
    More,
    /// A folder.
    Folder,
    /// The project's start page: a house.
    Home,
    /// Settings.
    Gear,
    /// A panel of the workspace.
    Panel,
    /// The agent.
    Sparkle,
    /// The conversation.
    Chat,
    /// Tasks.
    Tasks,
    /// Decisions.
    Book,
    /// History: what landed, and a conflict's comparison.
    Diff,
    /// Report a bug.
    Bug,
    /// Information.
    Info,
    /// A warning triangle.
    Warning,
    /// Opens outside the app.
    External,
    /// Search: a magnifier.
    Search,
    /// A bell: notifications.
    Bell,
    /// A filled dot.
    Dot,
    /// A still frame of the spinner: an arc.
    Spinner,
    /// A project file: a page with its corner folded.
    File,
    /// A picture: a frame with a sun over hills.
    Picture,
    /// A clip: a frame with a play mark.
    Film,
    /// A sound: a waveform.
    Sound,
    /// A 3D model: a cube.
    Cube,
}

impl Icon {
    /// Every icon.
    pub const ALL: [Self; 35] = [
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::ArrowUp,
        Self::ArrowDown,
        Self::ChevronRight,
        Self::ChevronDown,
        Self::Plus,
        Self::Minus,
        Self::Fit,
        Self::Close,
        Self::Check,
        Self::Stop,
        Self::More,
        Self::Folder,
        Self::Home,
        Self::Gear,
        Self::Panel,
        Self::Sparkle,
        Self::Chat,
        Self::Tasks,
        Self::Book,
        Self::Diff,
        Self::Bug,
        Self::Info,
        Self::Warning,
        Self::External,
        Self::Search,
        Self::Bell,
        Self::Dot,
        Self::Spinner,
        Self::File,
        Self::Picture,
        Self::Film,
        Self::Sound,
        Self::Cube,
    ];
}

/// Maps the 16-point grid onto a rect.
struct Grid<'a> {
    painter: &'a Painter,
    origin: Pos2,
    scale: f32,
    color: Color32,
}

impl Grid<'_> {
    /// The point `(x, y)` of the grid.
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    /// The stroke width, scaled.
    fn width(&self) -> f32 {
        STROKE * self.scale
    }

    /// An open polyline through `points`, with round ends.
    fn line(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|&(x, y)| self.at(x, y)).collect();
        let width = self.width();
        for end in [points.first(), points.last()].into_iter().flatten() {
            self.painter.circle_filled(*end, width / 2.0, self.color);
        }
        self.painter
            .add(PathShape::line(points, PathStroke::new(width, self.color)));
    }

    /// A closed outline through `points`.
    fn outline(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.painter.add(PathShape::closed_line(
            points,
            PathStroke::new(self.width(), self.color),
        ));
    }

    /// A circle's outline.
    fn ring(&self, x: f32, y: f32, r: f32) {
        self.painter.circle_stroke(
            self.at(x, y),
            r * self.scale,
            Stroke::new(self.width(), self.color),
        );
    }

    /// A filled circle.
    fn disc(&self, x: f32, y: f32, r: f32) {
        self.painter
            .circle_filled(self.at(x, y), r * self.scale, self.color);
    }

    /// A rounded rectangle's outline from `(x0, y0)` to `(x1, y1)`.
    fn frame(&self, (x0, y0): (f32, f32), (x1, y1): (f32, f32), r: f32) {
        self.painter.rect_stroke(
            Rect::from_min_max(self.at(x0, y0), self.at(x1, y1)),
            CornerRadius::same((r * self.scale).round() as u8),
            Stroke::new(self.width(), self.color),
            StrokeKind::Middle,
        );
    }

    /// A shape filled from its center: `points` must all be visible from
    /// the center, as a star's are.
    fn fan(&self, center: (f32, f32), points: &[(f32, f32)]) {
        let mut mesh = Mesh::default();
        let c = self.at(center.0, center.1);
        mesh.colored_vertex(c, self.color);
        for &(x, y) in points {
            mesh.colored_vertex(self.at(x, y), self.color);
        }
        let n = points.len() as u32;
        for i in 0..n {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
        }
        self.painter.add(Shape::mesh(mesh));
    }
}

/// Paint `icon` in `color`, filling the square centered in `rect`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let square = Rect::from_center_size(rect.center(), Vec2::splat(side));
    let g = Grid {
        painter,
        origin: square.min,
        scale: side / 16.0,
        color,
    };
    match icon {
        Icon::ArrowLeft => {
            g.line(&[(13.0, 8.0), (3.0, 8.0)]);
            g.line(&[(7.5, 3.5), (3.0, 8.0), (7.5, 12.5)]);
        }
        Icon::ArrowRight => {
            g.line(&[(3.0, 8.0), (13.0, 8.0)]);
            g.line(&[(8.5, 3.5), (13.0, 8.0), (8.5, 12.5)]);
        }
        Icon::ArrowUp => {
            g.line(&[(8.0, 13.0), (8.0, 3.0)]);
            g.line(&[(3.5, 7.5), (8.0, 3.0), (12.5, 7.5)]);
        }
        Icon::ArrowDown => {
            g.line(&[(8.0, 3.0), (8.0, 13.0)]);
            g.line(&[(3.5, 8.5), (8.0, 13.0), (12.5, 8.5)]);
        }
        Icon::ChevronRight => g.line(&[(6.0, 3.5), (10.5, 8.0), (6.0, 12.5)]),
        Icon::ChevronDown => g.line(&[(3.5, 6.0), (8.0, 10.5), (12.5, 6.0)]),
        Icon::Plus => {
            g.line(&[(8.0, 3.0), (8.0, 13.0)]);
            g.line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Minus => g.line(&[(3.0, 8.0), (13.0, 8.0)]),
        Icon::Fit => {
            g.line(&[(2.5, 6.0), (2.5, 2.5), (6.0, 2.5)]);
            g.line(&[(10.0, 2.5), (13.5, 2.5), (13.5, 6.0)]);
            g.line(&[(13.5, 10.0), (13.5, 13.5), (10.0, 13.5)]);
            g.line(&[(6.0, 13.5), (2.5, 13.5), (2.5, 10.0)]);
        }
        Icon::Close => {
            g.line(&[(4.0, 4.0), (12.0, 12.0)]);
            g.line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Check => g.line(&[(3.0, 8.5), (6.5, 12.0), (13.0, 4.5)]),
        Icon::Stop => {
            painter.rect_filled(
                Rect::from_min_max(g.at(4.0, 4.0), g.at(12.0, 12.0)),
                CornerRadius::same((2.0 * g.scale).round() as u8),
                color,
            );
        }
        Icon::More => {
            for x in [3.0, 8.0, 13.0] {
                g.disc(x, 8.0, 1.35);
            }
        }
        Icon::Folder => g.outline(&[
            (2.0, 4.0),
            (6.5, 4.0),
            (8.0, 5.75),
            (14.0, 5.75),
            (14.0, 12.75),
            (2.0, 12.75),
        ]),
        Icon::Home => g.outline(&[
            (2.5, 7.5),
            (8.0, 2.5),
            (13.5, 7.5),
            (13.5, 13.5),
            (2.5, 13.5),
        ]),
        Icon::Gear => {
            g.ring(8.0, 8.0, 2.25);
            g.ring(8.0, 8.0, 5.0);
            for tooth in 0..8 {
                let angle = tooth as f32 * TAU / 8.0;
                let (sin, cos) = angle.sin_cos();
                g.line(&[
                    (8.0 + 5.0 * cos, 8.0 + 5.0 * sin),
                    (8.0 + 6.75 * cos, 8.0 + 6.75 * sin),
                ]);
            }
        }
        Icon::Panel => {
            g.frame((2.0, 3.0), (14.0, 13.0), 2.0);
            g.line(&[(6.25, 3.0), (6.25, 13.0)]);
        }
        Icon::Sparkle => g.fan(
            (8.0, 8.0),
            &[
                (8.0, 1.0),
                (9.4, 6.6),
                (15.0, 8.0),
                (9.4, 9.4),
                (8.0, 15.0),
                (6.6, 9.4),
                (1.0, 8.0),
                (6.6, 6.6),
            ],
        ),
        Icon::Chat => g.outline(&[
            (2.0, 3.0),
            (14.0, 3.0),
            (14.0, 11.0),
            (8.0, 11.0),
            (4.5, 14.0),
            (4.5, 11.0),
            (2.0, 11.0),
        ]),
        Icon::Tasks => {
            for y in [4.0, 8.0, 12.0] {
                g.disc(3.0, y, 1.1);
                g.line(&[(6.0, y), (13.5, y)]);
            }
        }
        Icon::Book => {
            g.line(&[
                (8.0, 4.5),
                (5.5, 3.25),
                (2.0, 3.25),
                (2.0, 12.25),
                (5.5, 12.25),
                (8.0, 13.5),
            ]);
            g.line(&[
                (8.0, 4.5),
                (10.5, 3.25),
                (14.0, 3.25),
                (14.0, 12.25),
                (10.5, 12.25),
                (8.0, 13.5),
            ]);
            g.line(&[(8.0, 4.5), (8.0, 13.5)]);
        }
        Icon::Diff => {
            g.line(&[(8.0, 2.5), (8.0, 8.5)]);
            g.line(&[(5.0, 5.5), (11.0, 5.5)]);
            g.line(&[(5.0, 12.5), (11.0, 12.5)]);
        }
        Icon::Bug => {
            g.frame((5.0, 5.5), (11.0, 14.0), 3.0);
            g.line(&[(8.0, 8.0), (8.0, 14.0)]);
            g.line(&[(6.0, 2.5), (7.0, 4.5)]);
            g.line(&[(10.0, 2.5), (9.0, 4.5)]);
            for (y0, y1) in [(7.5, 8.5), (12.5, 11.5)] {
                g.line(&[(2.0, y0), (5.0, y1)]);
                g.line(&[(14.0, y0), (11.0, y1)]);
            }
        }
        Icon::Info => {
            g.ring(8.0, 8.0, 6.5);
            g.disc(8.0, 5.0, 1.0);
            g.line(&[(8.0, 7.5), (8.0, 11.5)]);
        }
        Icon::Warning => {
            g.outline(&[(8.0, 2.0), (14.75, 13.75), (1.25, 13.75)]);
            g.line(&[(8.0, 6.5), (8.0, 9.5)]);
            g.disc(8.0, 11.75, 0.95);
        }
        Icon::External => {
            g.line(&[
                (12.5, 9.5),
                (12.5, 13.0),
                (3.0, 13.0),
                (3.0, 3.5),
                (6.5, 3.5),
            ]);
            g.line(&[(9.5, 3.0), (13.0, 3.0), (13.0, 6.5)]);
            g.line(&[(13.0, 3.0), (7.5, 8.5)]);
        }
        Icon::Search => {
            g.ring(7.0, 7.0, 4.5);
            g.line(&[(10.5, 10.5), (13.5, 13.5)]);
        }
        Icon::Bell => {
            g.outline(&[
                (2.75, 11.75),
                (4.25, 9.75),
                (4.25, 6.75),
                (5.25, 4.25),
                (8.0, 3.0),
                (10.75, 4.25),
                (11.75, 6.75),
                (11.75, 9.75),
                (13.25, 11.75),
            ]);
            g.line(&[(8.0, 1.5), (8.0, 3.0)]);
            g.line(&[(6.5, 14.0), (9.5, 14.0)]);
        }
        Icon::Dot => g.disc(8.0, 8.0, 3.5),
        Icon::Spinner => paint_spinner(painter, rect, color, 0.0),
        Icon::File => {
            g.outline(&[
                (3.5, 2.0),
                (9.5, 2.0),
                (12.5, 5.0),
                (12.5, 14.0),
                (3.5, 14.0),
            ]);
            g.line(&[(9.5, 2.0), (9.5, 5.0), (12.5, 5.0)]);
            g.line(&[(6.0, 8.5), (10.0, 8.5)]);
            g.line(&[(6.0, 11.0), (10.0, 11.0)]);
        }
        Icon::Picture => {
            g.frame((2.0, 3.0), (14.0, 13.0), 1.5);
            g.ring(5.75, 6.25, 1.25);
            g.line(&[
                (2.75, 11.75),
                (6.5, 8.5),
                (9.0, 10.5),
                (11.0, 8.75),
                (13.25, 10.75),
            ]);
        }
        Icon::Film => {
            g.frame((2.0, 3.0), (14.0, 13.0), 1.5);
            g.outline(&[(6.75, 5.75), (10.5, 8.0), (6.75, 10.25)]);
        }
        Icon::Sound => {
            g.line(&[(3.0, 7.0), (3.0, 9.0)]);
            g.line(&[(5.5, 5.0), (5.5, 11.0)]);
            g.line(&[(8.0, 2.75), (8.0, 13.25)]);
            g.line(&[(10.5, 5.5), (10.5, 10.5)]);
            g.line(&[(13.0, 7.0), (13.0, 9.0)]);
        }
        Icon::Cube => {
            g.outline(&[
                (8.0, 1.75),
                (13.5, 4.75),
                (13.5, 11.25),
                (8.0, 14.25),
                (2.5, 11.25),
                (2.5, 4.75),
            ]);
            g.line(&[(2.5, 4.75), (8.0, 7.75), (13.5, 4.75)]);
            g.line(&[(8.0, 7.75), (8.0, 14.25)]);
        }
    }
}

/// Paint the spinner, an arc of three quarters of a circle, turned to
/// `angle` radians. Animating `angle` makes it spin.
pub fn paint_spinner(painter: &Painter, rect: Rect, color: Color32, angle: f32) {
    let side = rect.width().min(rect.height());
    let radius = side / 2.0 - side / 16.0 * STROKE;
    let center = rect.center();
    let steps = 32;
    let points: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = angle + i as f32 / steps as f32 * TAU * 0.75;
            center + vec2(t.cos(), t.sin()) * radius
        })
        .collect();
    painter.add(PathShape::line(
        points,
        PathStroke::new(side / 16.0 * STROKE * 1.1, color),
    ));
}

/// Allocate a `size`-point square and paint `icon` in it, in `color`. The
/// icon is decoration: it senses nothing.
pub fn show(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint(ui.painter(), rect, icon, color);
    response
}

/// The color of the logo tile in `palette` at `t`, from 0 (top left) to 1
/// (bottom right).
fn gradient_at(palette: &Palette, t: f32) -> Color32 {
    let [from, to] = palette.logo;
    from.lerp_to_gamma(to, t.clamp(0.0, 1.0))
}

/// Paint the logo mark, "Building blocks", in the square centered in
/// `rect`. On a 64-unit grid: an accent tile (radius 15) shading softly
/// toward the pressed accent; a white square (x 15–31, y 31–47, radius 3);
/// beside it a mint quarter disc whose corner sits at (33, 47), radius 16,
/// curving at its top right; and on top a white triangle at 90%: (23, 13),
/// (33, 29), (13, 29). Many shapes, built by a maker. Flat shapes, no
/// outlines.
pub fn paint_logo(painter: &Painter, rect: Rect) {
    let p = crate::theme::palette_of(painter.ctx().theme());
    let side = rect.width().min(rect.height());
    let tile = Rect::from_center_size(rect.center(), Vec2::splat(side));
    let unit = side / 64.0;
    let at = |x: f32, y: f32| tile.min + vec2(x, y) * unit;

    // The tile, its fill shading along the diagonal.
    let mut outline = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(
        &mut outline,
        egui::epaint::RoundedRect::new(tile, 15.0 * unit),
    );
    let along = |q: Pos2| {
        let d = q - tile.min;
        (d.x + d.y) / (2.0 * side)
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(tile.center(), gradient_at(p, 0.5));
    for q in &outline {
        mesh.colored_vertex(*q, gradient_at(p, along(*q)));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(mesh));
    // A mesh has no antialiasing: a hairline of the tile's own color softens
    // its edge.
    painter.add(PathShape::closed_line(
        outline,
        PathStroke::new(unit.max(0.5), gradient_at(p, 0.5)),
    ));

    // The white square.
    painter.rect_filled(
        Rect::from_min_max(at(15.0, 31.0), at(31.0, 47.0)),
        CornerRadius::same((3.0 * unit).round() as u8),
        p.logo_mark,
    );
    // The mint quarter disc.
    let corner = at(33.0, 47.0);
    let steps = 24;
    let mut quarter = vec![corner];
    quarter.extend((0..=steps).map(|i| {
        let t = -TAU / 4.0 + i as f32 / steps as f32 * TAU / 4.0;
        corner + vec2(t.cos(), t.sin()) * 16.0 * unit
    }));
    painter.add(Shape::convex_polygon(quarter, p.secondary, Stroke::NONE));
    // The triangle.
    painter.add(Shape::convex_polygon(
        vec![at(23.0, 13.0), at(33.0, 29.0), at(13.0, 29.0)],
        p.logo_mark.gamma_multiply(0.9),
        Stroke::NONE,
    ));
}

/// Allocate a `size`-point square and paint the logo mark in it.
pub fn logo(ui: &mut Ui, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_logo(ui.painter(), rect);
    response
}

#[cfg(test)]
mod tests;
