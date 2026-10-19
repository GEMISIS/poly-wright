//! Painted illustrations: the desks and windows first-run setup asks the
//! user to choose between.
//!
//! Like the icons, they are drawn with the painter from flat shapes in the
//! theme's colors, never images or glyphs, so they are crisp at any scale
//! and follow light and dark. Each is drawn on a 160 × 100 grid scaled to
//! the rect it is given (see [`Ink`]).
//!
//! | Illustration | Shows | Stands for |
//! |---|---|---|
//! | [`Scene::Focused`] | a laptop and a plant on a clean desk | only what you are working on |
//! | [`Scene::Balanced`] | one big monitor, tidy, a framed print | the essentials, close at hand |
//! | [`Scene::Everything`] | a command center of five screens | every signal at once |
//! | [`Scene::Light`], [`Scene::Dark`], [`Scene::System`] | a small PolyWright window in each look | how PolyWright looks |

use std::f32::consts::TAU;

use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};

use crate::theme::{Art, DARK, LIGHT, Palette, art_of, palette_of};

/// The grid every illustration is drawn on.
const GRID: (f32, f32) = (160.0, 100.0);

/// The corner of an illustration's backdrop, in points.
const CORNER: u8 = 8;

/// An illustration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scene {
    /// A clean, simple desk.
    Focused,
    /// A tidy desk with one big monitor.
    Balanced,
    /// A command center of screens.
    Everything,
    /// A PolyWright window in the light look.
    Light,
    /// A PolyWright window in the dark look.
    Dark,
    /// A PolyWright window half light, half dark, as the system has it.
    System,
    /// The Project Agent: a short conversation.
    Agent,
    /// Agents at work: a list of running and finished work.
    Activity,
    /// A speaker, muted.
    Quiet,
    /// A speaker, chiming.
    Chime,
}

/// Paint `scene` filling `rect`, in the painter's theme.
pub(crate) fn paint(painter: &Painter, rect: Rect, scene: Scene) {
    let ink = Ink::new(painter, rect);
    match scene {
        Scene::Focused => focused(&ink),
        Scene::Balanced => balanced(&ink),
        Scene::Everything => everything(&ink),
        Scene::Light => window_scene(&ink, &[(&LIGHT, ink.rect)]),
        Scene::Dark => window_scene(&ink, &[(&DARK, ink.rect)]),
        Scene::System => {
            let (left, right) = ink.rect.split_left_right_at_fraction(0.5);
            window_scene(&ink, &[(&LIGHT, left), (&DARK, right)]);
        }
        Scene::Agent => agent(&ink),
        Scene::Activity => activity(&ink),
        Scene::Quiet => speaker(&ink, false),
        Scene::Chime => speaker(&ink, true),
    }
}

/// What a screen in a scene shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    /// A page of writing with a heading.
    Doc,
    /// A dashboard: a sidebar, cards and a little chart.
    Dashboard,
    /// Lines of colored code.
    Code,
    /// A big chart over bars.
    Chart,
}

/// A painter scaled to the illustration grid: `x` and `y` are grid units,
/// 160 across and 100 down, centered in the rect it was given.
struct Ink {
    painter: Painter,
    /// The rect the grid fills.
    rect: Rect,
    /// Points per grid unit.
    unit: f32,
    /// The theme's palette, for the bright details.
    p: &'static Palette,
    /// The illustration colors.
    a: &'static Art,
}

impl Ink {
    /// A grid as big as fits in `rect`, centered.
    fn new(painter: &Painter, rect: Rect) -> Self {
        let unit = (rect.width() / GRID.0).min(rect.height() / GRID.1);
        let size = vec2(GRID.0, GRID.1) * unit;
        let rect = Rect::from_center_size(rect.center(), size);
        let theme = painter.ctx().theme();
        Self {
            painter: painter.with_clip_rect(rect.intersect(painter.clip_rect())),
            rect,
            unit,
            p: palette_of(theme),
            a: art_of(theme),
        }
    }

    /// The point at grid `(x, y)`.
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + vec2(x, y) * self.unit
    }

    /// The rect between grid corners.
    fn area(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(self.at(x0, y0), self.at(x1, y1))
    }

    /// A rounded rect between grid corners, its corners `r` grid units.
    fn rect(&self, (x0, y0, x1, y1): (f32, f32, f32, f32), r: f32, color: Color32) {
        let corner = CornerRadius::same((r * self.unit).round().clamp(0.0, 255.0) as u8);
        self.painter
            .rect_filled(self.area(x0, y0, x1, y1), corner, color);
    }

    /// A disc at grid `(x, y)` of radius `r` grid units.
    fn circle(&self, x: f32, y: f32, r: f32, color: Color32) {
        self.painter
            .circle_filled(self.at(x, y), r * self.unit, color);
    }

    /// A ring at grid `(x, y)`.
    fn ring(&self, x: f32, y: f32, r: f32, width: f32, color: Color32) {
        self.painter.circle_stroke(
            self.at(x, y),
            r * self.unit,
            Stroke::new(width * self.unit, color),
        );
    }

    /// A filled convex shape through grid points.
    fn poly(&self, points: &[(f32, f32)], color: Color32) {
        let points = points.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.painter
            .add(Shape::convex_polygon(points, color, Stroke::NONE));
    }

    /// An open line through grid points.
    fn line(&self, points: &[(f32, f32)], width: f32, color: Color32) {
        let points = points.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.painter
            .add(Shape::line(points, Stroke::new(width * self.unit, color)));
    }

    /// A leaf: an ellipse `long` by `wide` grid units at `(x, y)`, turned
    /// `angle` radians from upright.
    fn leaf(&self, (x, y): (f32, f32), long: f32, wide: f32, angle: f32, color: Color32) {
        let (sin, cos) = angle.sin_cos();
        let points: Vec<(f32, f32)> = (0..20)
            .map(|i| {
                let t = i as f32 / 20.0 * TAU;
                let (dx, dy) = (t.cos() * wide / 2.0, t.sin() * long / 2.0);
                (x + dx * cos - dy * sin, y + dx * sin + dy * cos)
            })
            .collect();
        self.poly(&points, color);
    }
}

/// The room every desk stands in: the wall, the floor, and the desk.
fn room(ink: &Ink) {
    let a = ink.a;
    let corner = CornerRadius::same(CORNER);
    ink.painter.rect_filled(ink.rect, corner, a.wall);
    let floor = CornerRadius {
        nw: 0,
        ne: 0,
        sw: CORNER,
        se: CORNER,
    };
    ink.painter
        .rect_filled(ink.area(0.0, 84.0, GRID.0, GRID.1), floor, a.floor);
    ink.rect((22.0, 88.5, 138.0, 91.0), 1.2, a.shadow);
    for x in [26.0, 130.0] {
        ink.rect((x, 70.0, x + 4.0, 90.0), 0.6, a.desk_leg);
    }
    ink.rect((16.0, 63.0, 144.0, 68.0), 1.2, a.desk);
    ink.rect((18.0, 68.0, 142.0, 71.5), 0.4, a.desk_edge);
}

/// A potted plant standing on the desk at `x`.
fn plant(ink: &Ink, x: f32, size: f32) {
    let (p, a) = (ink.p, ink.a);
    let s = size;
    ink.leaf(
        (x - 3.6 * s, 49.0 - 4.0 * s),
        12.0 * s,
        4.6 * s,
        -0.55,
        a.leaf_shade,
    );
    ink.leaf(
        (x + 3.8 * s, 50.0 - 4.0 * s),
        11.0 * s,
        4.4 * s,
        0.6,
        a.leaf_shade,
    );
    ink.leaf((x, 46.0 - 5.0 * s), 14.0 * s, 5.2 * s, 0.05, p.secondary);
    ink.leaf(
        (x - 2.0 * s, 52.0 - 2.0 * s),
        9.0 * s,
        4.0 * s,
        -1.0,
        p.secondary,
    );
    ink.leaf(
        (x + 2.4 * s, 52.0 - 2.0 * s),
        8.0 * s,
        3.6 * s,
        1.05,
        p.secondary,
    );
    let top = 63.0 - 9.0 * s;
    ink.poly(
        &[
            (x - 5.0 * s, top),
            (x + 5.0 * s, top),
            (x + 3.8 * s, 63.0),
            (x - 3.8 * s, 63.0),
        ],
        p.accent,
    );
    ink.rect(
        (x - 5.6 * s, top - 1.2 * s, x + 5.6 * s, top + 1.2 * s),
        0.6,
        p.accent_pressed,
    );
}

/// A mug of `color` standing on the desk at `x`.
fn mug(ink: &Ink, x: f32, color: Color32) {
    ink.ring(x + 3.6, 58.6, 2.2, 1.1, color);
    ink.rect((x - 3.4, 55.0, x + 3.4, 63.0), 1.2, color);
    ink.rect((x - 2.4, 55.0, x + 2.4, 56.0), 0.4, ink.a.shadow);
}

/// A keyboard on the desk, from `x0` to `x1`.
fn keyboard(ink: &Ink, x0: f32, x1: f32) {
    ink.rect((x0, 61.4, x1, 63.4), 0.6, ink.a.keyboard);
    ink.rect((x0 + 0.6, 63.0, x1 - 0.6, 63.4), 0.2, ink.a.shadow);
}

/// A monitor whose body spans the grid rect, showing `screen`, on a stand
/// down to the desk when `stand` is set.
fn monitor(ink: &Ink, body: (f32, f32, f32, f32), screen: Screen, stand: bool) {
    let a = ink.a;
    let (x0, y0, x1, y1) = body;
    if stand {
        let mid = (x0 + x1) / 2.0;
        ink.rect((mid - 2.4, y1 - 1.0, mid + 2.4, 61.0), 0.4, a.device_shade);
        ink.rect((mid - 8.0, 61.0, mid + 8.0, 63.0), 0.8, a.device_shade);
    }
    ink.rect(body, 1.6, a.device);
    let inner = (x0 + 1.4, y0 + 1.4, x1 - 1.4, y1 - 1.4);
    ink.rect(inner, 0.8, a.screen);
    content(ink, inner, screen);
}

/// What a screen shows, inside the grid rect `inner`.
fn content(ink: &Ink, inner: (f32, f32, f32, f32), screen: Screen) {
    let (p, a) = (ink.p, ink.a);
    let (x0, y0, x1, y1) = inner;
    let (w, h) = (x1 - x0, y1 - y0);
    let line = |fx0: f32, fy: f32, fx1: f32, color| {
        let y = y0 + fy * h;
        ink.rect((x0 + fx0 * w, y, x0 + fx1 * w, y + h * 0.06), 0.3, color);
    };
    match screen {
        Screen::Doc => {
            line(0.12, 0.14, 0.52, p.accent);
            for (i, end) in [0.86, 0.78, 0.82, 0.6].into_iter().enumerate() {
                line(0.12, 0.34 + i as f32 * 0.13, end, a.screen_line);
            }
            ink.rect(
                (x0 + 0.62 * w, y0 + 0.12 * h, x0 + 0.86 * w, y0 + 0.24 * h),
                0.6,
                p.secondary,
            );
        }
        Screen::Dashboard => {
            ink.rect(
                (x0, y0, x0 + 0.2 * w, y1),
                0.6,
                a.screen_line.gamma_multiply(0.5),
            );
            for i in 0..4 {
                line(0.04, 0.14 + i as f32 * 0.12, 0.15, a.screen_line);
            }
            line(0.28, 0.12, 0.6, p.text_secondary);
            let colors = [p.accent, p.secondary, p.info];
            for (i, color) in colors.into_iter().enumerate() {
                let left = x0 + (0.28 + i as f32 * 0.24) * w;
                let card = (left, y0 + 0.3 * h, left + 0.2 * w, y0 + 0.56 * h);
                ink.rect(card, 0.6, a.screen_line.gamma_multiply(0.6));
                let bar = (
                    left + 0.03 * w,
                    y0 + 0.46 * h,
                    left + 0.14 * w,
                    y0 + 0.5 * h,
                );
                ink.rect(bar, 0.3, color);
            }
            let chart: Vec<(f32, f32)> = [0.8, 0.72, 0.76, 0.66, 0.7, 0.62, 0.66]
                .into_iter()
                .enumerate()
                .map(|(i, fy)| (x0 + (0.3 + i as f32 * 0.1) * w, y0 + fy * h))
                .collect();
            ink.line(&chart, 0.8, p.secondary);
        }
        Screen::Code => {
            let rows = [
                (0.08, 0.4, p.accent),
                (0.14, 0.62, p.info),
                (0.14, 0.5, a.screen_line),
                (0.2, 0.7, p.secondary),
                (0.2, 0.46, p.warning),
                (0.14, 0.56, a.screen_line),
                (0.08, 0.3, p.accent),
            ];
            for (i, (start, end, color)) in rows.into_iter().enumerate() {
                line(start, 0.1 + i as f32 * 0.12, end, color);
            }
        }
        Screen::Chart => {
            for i in 0..6 {
                let fx = 0.12 + i as f32 * 0.13;
                let top = [0.6, 0.48, 0.66, 0.4, 0.52, 0.34][i];
                let bar = (
                    x0 + fx * w,
                    y0 + top * h,
                    x0 + (fx + 0.08) * w,
                    y0 + 0.86 * h,
                );
                ink.rect(bar, 0.3, p.accent.gamma_multiply(0.85));
            }
            let trend: Vec<(f32, f32)> = [0.5, 0.36, 0.42, 0.24, 0.3, 0.16]
                .into_iter()
                .enumerate()
                .map(|(i, fy)| (x0 + (0.16 + i as f32 * 0.13) * w, y0 + fy * h))
                .collect();
            ink.line(&trend, 0.9, p.secondary);
        }
    }
}

/// A clean, simple desk: a laptop and a plant, and room to think.
fn focused(ink: &Ink) {
    let a = ink.a;
    room(ink);
    // The laptop: its lid, the screen, then the base on the desk.
    ink.rect((60.0, 37.0, 100.0, 62.0), 1.6, a.device);
    let inner = (61.6, 38.6, 98.4, 60.6);
    ink.rect(inner, 0.8, a.screen);
    content(ink, inner, Screen::Doc);
    ink.poly(
        &[(55.0, 61.6), (105.0, 61.6), (103.0, 63.6), (57.0, 63.6)],
        a.device_shade,
    );
    ink.rect(
        (74.0, 61.6, 86.0, 62.4),
        0.3,
        a.keyboard.gamma_multiply(0.5),
    );
    plant(ink, 122.0, 0.9);
}

/// A tidy desk with one big monitor, a framed print, a plant and a mug.
fn balanced(ink: &Ink) {
    let (p, a) = (ink.p, ink.a);
    room(ink);
    // A print on the wall: the brand's shapes.
    ink.rect((116.0, 14.0, 138.0, 36.0), 1.0, a.paper);
    ink.rect((118.5, 16.5, 135.5, 33.5), 0.6, p.secondary_subtle);
    ink.circle(130.0, 28.0, 4.6, p.secondary);
    ink.poly(&[(124.0, 19.5), (129.0, 27.0), (119.0, 27.0)], p.accent);
    monitor(ink, (52.0, 18.0, 108.0, 54.0), Screen::Dashboard, true);
    keyboard(ink, 64.0, 96.0);
    plant(ink, 32.0, 1.0);
    mug(ink, 122.0, p.info);
}

/// A command center: five screens, notes on the wall, and mugs.
fn everything(ink: &Ink) {
    let (p, a) = (ink.p, ink.a);
    room(ink);
    for (x, y, color) in [
        (6.0, 8.0, p.warning),
        (12.0, 18.0, p.secondary),
        (146.0, 10.0, p.info),
    ] {
        ink.rect((x, y, x + 8.0, y + 8.0), 0.6, color);
        ink.rect((x + 1.6, y + 2.6, x + 6.4, y + 3.4), 0.2, a.shadow);
    }
    // The poles that hold the top row, behind everything else.
    ink.rect((79.0, 24.0, 81.0, 32.0), 0.3, a.device_shade);
    ink.rect((40.0, 25.0, 120.0, 26.6), 0.4, a.device_shade);
    monitor(ink, (24.0, 4.0, 76.0, 27.0), Screen::Code, false);
    monitor(ink, (84.0, 4.0, 136.0, 27.0), Screen::Chart, false);
    monitor(ink, (12.0, 31.0, 52.0, 57.0), Screen::Dashboard, true);
    monitor(ink, (108.0, 31.0, 148.0, 57.0), Screen::Code, true);
    monitor(ink, (54.0, 29.0, 106.0, 58.0), Screen::Dashboard, true);
    keyboard(ink, 62.0, 96.0);
    ink.rect((100.0, 60.6, 105.0, 63.4), 1.4, a.keyboard);
    mug(ink, 24.0, p.accent);
    mug(ink, 138.0, p.info);
}

/// Small PolyWright windows, one per `(palette, clip)`, each painted in
/// that palette and kept to its clip, over the illustration's backdrop.
fn window_scene(ink: &Ink, looks: &[(&'static Palette, Rect)]) {
    let corner = CornerRadius::same(CORNER);
    ink.painter.rect_filled(ink.rect, corner, ink.a.wall);
    for &(palette, clip) in looks {
        let look = Ink {
            painter: ink
                .painter
                .with_clip_rect(clip.intersect(ink.painter.clip_rect())),
            p: palette,
            ..*ink
        };
        window(&look);
    }
    if looks.len() > 1 {
        let x = ink.rect.center().x;
        ink.painter.vline(
            x,
            ink.at(0.0, 10.0).y..=ink.at(0.0, 90.0).y,
            Stroke::new(1.0, ink.p.border_strong),
        );
    }
}

/// A small PolyWright window in the ink's palette: its toolbar, the nav
/// and two cards.
fn window(ink: &Ink) {
    let p = ink.p;
    let frame = ink.area(16.0, 12.0, 144.0, 90.0);
    ink.painter.rect(
        frame.translate(vec2(0.0, 1.5 * ink.unit)),
        CornerRadius::same(6),
        ink.a.shadow,
        Stroke::NONE,
        StrokeKind::Inside,
    );
    ink.painter.rect(
        frame,
        CornerRadius::same(6),
        p.base,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    // The toolbar, with the window's three dots.
    ink.rect((16.5, 12.5, 143.5, 21.0), 1.4, p.toolbar);
    for (i, color) in [p.accent, p.warning, p.success].into_iter().enumerate() {
        ink.circle(22.0 + i as f32 * 4.6, 16.8, 1.5, color);
    }
    // The nav, with a selected row.
    ink.rect((16.5, 21.0, 46.0, 89.5), 0.0, p.sidebar);
    ink.rect((19.0, 27.0, 43.5, 32.0), 1.0, p.raised);
    ink.rect((21.5, 28.8, 36.0, 30.2), 0.4, p.text);
    for i in 0..3 {
        let y = 36.0 + i as f32 * 6.0;
        ink.rect(
            (21.5, y, 38.0 - i as f32 * 3.0, y + 1.4),
            0.4,
            p.text_tertiary,
        );
    }
    // The page: a title, a line, two cards and the primary button.
    ink.rect((54.0, 28.0, 96.0, 31.4), 0.6, p.text);
    ink.rect((54.0, 35.0, 124.0, 36.6), 0.4, p.text_tertiary);
    for (x, color) in [(54.0, p.accent), (94.0, p.secondary)] {
        ink.rect((x, 42.0, x + 36.0, 66.0), 1.4, p.hairline);
        ink.rect((x + 0.5, 42.5, x + 35.5, 65.5), 1.2, p.raised);
        ink.rect((x + 4.0, 47.0, x + 22.0, 48.6), 0.4, p.text_secondary);
        ink.rect((x + 4.0, 57.0, x + 14.0, 61.0), 0.8, color);
    }
    ink.rect((54.0, 74.0, 76.0, 80.0), 1.6, p.accent);
    ink.rect((58.0, 76.4, 72.0, 77.6), 0.4, p.on_accent);
}

/// The plain backdrop the small pictures sit on.
fn backdrop(ink: &Ink) {
    ink.painter
        .rect_filled(ink.rect, CornerRadius::same(CORNER), ink.a.wall);
}

/// The Project Agent: the user's message, and a reply beside the agent's
/// spark.
fn agent(ink: &Ink) {
    let p = ink.p;
    backdrop(ink);
    ink.rect((62.0, 14.0, 144.0, 40.0), 6.0, p.info_subtle);
    ink.rect((72.0, 23.0, 132.0, 26.0), 1.2, p.info);
    ink.rect((72.0, 30.0, 112.0, 33.0), 1.2, p.info.gamma_multiply(0.6));
    ink.circle(26.0, 62.0, 9.0, p.accent);
    ink.poly(
        &[(26.0, 55.0), (28.0, 60.0), (26.0, 69.0), (24.0, 60.0)],
        p.on_accent,
    );
    ink.poly(
        &[(19.0, 62.0), (24.0, 60.5), (33.0, 62.0), (24.0, 63.5)],
        p.on_accent,
    );
    ink.rect((42.0, 50.0, 132.0, 88.0), 6.0, p.raised);
    for (i, end) in [118.0, 124.0, 92.0].into_iter().enumerate() {
        let y = 59.0 + i as f32 * 8.0;
        ink.rect((52.0, y, end, y + 3.0), 1.2, p.text_tertiary);
    }
}

/// Agents at work: a finished row, a running row and a waiting one, over a
/// little pace line.
fn activity(ink: &Ink) {
    let p = ink.p;
    backdrop(ink);
    let rows = [
        (p.success, 112.0),
        (p.accent, 128.0),
        (p.border_strong, 96.0),
    ];
    for (i, (color, end)) in rows.into_iter().enumerate() {
        let y = 14.0 + i as f32 * 20.0;
        ink.rect((16.0, y, 144.0, y + 14.0), 4.0, p.raised);
        ink.circle(26.0, y + 7.0, 3.6, color);
        ink.rect((36.0, y + 5.6, end, y + 8.4), 1.2, p.text_tertiary);
    }
    let pace = [
        (16.0, 88.0),
        (40.0, 82.0),
        (62.0, 86.0),
        (86.0, 74.0),
        (110.0, 79.0),
        (144.0, 70.0),
    ];
    ink.line(&pace, 2.4, p.secondary);
}

/// A speaker: with sound waves when it chimes, struck through when muted.
fn speaker(ink: &Ink, on: bool) {
    let p = ink.p;
    backdrop(ink);
    let tone = if on { p.accent } else { p.text_tertiary };
    ink.rect((50.0, 40.0, 62.0, 60.0), 2.0, tone);
    ink.poly(
        &[(60.0, 40.0), (80.0, 24.0), (80.0, 76.0), (60.0, 60.0)],
        tone,
    );
    if on {
        for (i, r) in [12.0, 22.0].into_iter().enumerate() {
            let arc: Vec<(f32, f32)> = (0..=12)
                .map(|step| {
                    let t = -0.9 + step as f32 / 12.0 * 1.8;
                    (84.0 + t.cos() * r, 50.0 + t.sin() * r)
                })
                .collect();
            ink.line(
                &arc,
                3.6 - i as f32,
                p.accent.gamma_multiply(1.0 - 0.3 * i as f32),
            );
        }
    } else {
        ink.line(&[(92.0, 36.0), (116.0, 64.0)], 4.0, tone);
        ink.line(&[(116.0, 36.0), (92.0, 64.0)], 4.0, tone);
    }
}

#[cfg(test)]
mod tests;
