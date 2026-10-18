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
    /// Send.
    ArrowUp,
    /// A collapsed disclosure, a crumb separator.
    ChevronRight,
    /// An expanded disclosure, a menu.
    ChevronDown,
    /// Add.
    Plus,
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
    /// Changes.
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
    /// A filled dot.
    Dot,
    /// A still frame of the spinner: an arc.
    Spinner,
}

impl Icon {
    /// Every icon.
    pub const ALL: [Self; 26] = [
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::ArrowUp,
        Self::ChevronRight,
        Self::ChevronDown,
        Self::Plus,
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
        Self::Dot,
        Self::Spinner,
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
        self.painter.add(PathShape::line(
            points,
            PathStroke::new(width, self.color),
        ));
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
        Icon::ChevronRight => g.line(&[(6.0, 3.5), (10.5, 8.0), (6.0, 12.5)]),
        Icon::ChevronDown => g.line(&[(3.5, 6.0), (8.0, 10.5), (12.5, 6.0)]),
        Icon::Plus => {
            g.line(&[(8.0, 3.0), (8.0, 13.0)]);
            g.line(&[(3.0, 8.0), (13.0, 8.0)]);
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
            g.line(&[(12.5, 9.5), (12.5, 13.0), (3.0, 13.0), (3.0, 3.5), (6.5, 3.5)]);
            g.line(&[(9.5, 3.0), (13.0, 3.0), (13.0, 6.5)]);
            g.line(&[(13.0, 3.0), (7.5, 8.5)]);
        }
        Icon::Search => {
            g.ring(7.0, 7.0, 4.5);
            g.line(&[(10.5, 10.5), (13.5, 13.5)]);
        }
        Icon::Dot => g.disc(8.0, 8.0, 3.5),
        Icon::Spinner => paint_spinner(painter, rect, color, 0.0),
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

/// Paint the logo mark in the square centered in `rect`: a rounded tile with
/// a diagonal accent gradient, holding a white faceted hexagon whose top is
/// cut into a W.
pub fn paint_logo(painter: &Painter, rect: Rect) {
    let p = crate::theme::palette_of(painter.ctx().theme());
    let gradient_at = |t: f32| gradient_at(p, t);
    let side = rect.width().min(rect.height());
    let tile = Rect::from_center_size(rect.center(), Vec2::splat(side));
    let corner = side * 0.24;
    let mut outline = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(
        &mut outline,
        egui::epaint::RoundedRect::new(tile, corner),
    );
    let along = |p: Pos2| {
        let d = p - tile.min;
        (d.x + d.y) / (2.0 * side)
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(tile.center(), gradient_at(0.5));
    for p in &outline {
        mesh.colored_vertex(*p, gradient_at(along(*p)));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(mesh));
    // A soft edge, since a mesh is not antialiased.
    painter.rect_stroke(
        tile,
        CornerRadius::same(corner.round() as u8),
        Stroke::new(side / 64.0, gradient_at(0.5).gamma_multiply(0.6)),
        StrokeKind::Inside,
    );

    // The hexagon, point up, faceted into the three faces of a block: a
    // bright top and two shaded sides.
    let c = tile.center() + vec2(0.0, -side * 0.01);
    let r = side * 0.32;
    let v: Vec<Pos2> = (0..6)
        .map(|i| {
            let t = -TAU / 4.0 + i as f32 * TAU / 6.0;
            c + vec2(t.cos(), t.sin()) * r
        })
        .collect();
    let faces = [
        (vec![v[5], v[0], v[1], c], 1.0),
        (vec![v[5], c, v[3], v[4]], 0.82),
        (vec![c, v[1], v[2], v[3]], 0.64),
    ];
    for (points, shade) in faces {
        let color = p.logo_mark.gamma_multiply(shade);
        painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    }
    // The cut: a notch up from the bottom point, which leaves two feet, a W.
    let bottom = v[3];
    let notch = vec![
        bottom + vec2(-r * 0.3, -r * 0.173),
        bottom + vec2(0.0, -r * 0.5),
        bottom + vec2(r * 0.3, -r * 0.173),
        bottom + vec2(0.0, side * 0.02),
    ];
    let notch_color = gradient_at(along(bottom + vec2(0.0, -r * 0.2)));
    painter.add(Shape::convex_polygon(notch, notch_color, Stroke::NONE));
}

/// Allocate a `size`-point square and paint the logo mark in it.
pub fn logo(ui: &mut Ui, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_logo(ui.painter(), rect);
    response
}

#[cfg(test)]
mod tests;
