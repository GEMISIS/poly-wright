//! Pieces that structure a page: cards, labels, headers, key/value rows,
//! empty states, breadcrumbs, disclosures and dividers.
//!
//! ```ignore
//! card(ui, CardOpts::default(), |ui| { ui.label("Inside"); });
//! if card(ui, CardOpts { interactive: true, name: "Open Roadmap", ..CardOpts::default() }, |ui| { .. }).clicked() { .. }
//! section_label(ui, "Northstar panels");
//! page_header(ui, Header { title: "Decisions", subtitle: Some("Choices you made…"), ..Header::default() });
//! key_value(ui, "Model connection", "Connected", Tone::Success);
//! empty_state(ui, Icon::Diff, "No changes to review", "When a specialist…", Some(Button::secondary("Ask")));
//! if let Some(index) = breadcrumb(ui, &["Projects", "New project"]) { .. }
//! disclosure(ui, "Details", |ui| { ui.label("OPENROUTER_API_KEY is not set."); });
//! ```

use std::f32::consts::FRAC_PI_2;

use eframe::egui::{
    self, Align, CornerRadius, Frame, Layout, Margin, Rect, Response, Role, Sense, Shadow, Shape,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, epaint::PathShape, epaint::PathStroke,
    pos2, vec2,
};

use super::button::Button;
use super::fit;
use super::indicator::tag;
use super::{blend, ease, focus_ring, hand};
use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, colors, motion, radius, space};

/// How a [`card`] looks and behaves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardOpts<'a> {
    /// Clickable, keyboard-activatable, and lighter under the pointer.
    pub interactive: bool,
    /// Tinted with the accent, for the one card that stands out, such as
    /// New project.
    pub accent: bool,
    /// The space between the card's edge and its contents.
    pub padding: f32,
    /// What screen readers call an interactive card.
    pub name: &'a str,
}

impl Default for CardOpts<'_> {
    fn default() -> Self {
        Self {
            interactive: false,
            accent: false,
            padding: space::S16,
            name: "",
        }
    }
}

/// A card: raised, outlined with a hairline, rounded, with `add`'s contents
/// inside. It takes the full width it is given. In light, a whisper of
/// shadow lifts it.
pub fn card(ui: &mut Ui, opts: CardOpts<'_>, add: impl FnOnce(&mut Ui)) -> Response {
    // One body for every caller, however many closure types there are.
    card_boxed(ui, opts, Box::new(add))
}

/// The card, drawn once for every kind of contents.
fn card_boxed(ui: &mut Ui, opts: CardOpts<'_>, add: Box<dyn FnOnce(&mut Ui) + '_>) -> Response {
    let p = colors(ui);
    let shadow_slot = ui.painter().add(Shape::Noop);
    let fill_slot = ui.painter().add(Shape::Noop);
    let sense = if opts.interactive && ui.is_enabled() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui
        .scope_builder(UiBuilder::new().sense(sense), |ui| {
            Frame::NONE
                .inner_margin(Margin::same(opts.padding as i8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.with_layout(Layout::top_down(Align::Min), add);
                });
        })
        .response;
    let rect = response.rect;
    let corner = CornerRadius::same(radius::CARD);
    let ease = if opts.interactive {
        ease(ui, &response)
    } else {
        super::Ease {
            hover: 0.0,
            press: 0.0,
        }
    };
    let (fill, border) = if opts.accent {
        (
            blend(ease, p.accent_subtle, p.accent_subtle, p.accent_subtle),
            blend(ease, p.accent_subtle_border, p.accent, p.accent),
        )
    } else {
        (
            blend(ease, p.raised, p.raised_hover, p.raised_hover),
            blend(ease, p.hairline, p.border, p.border_strong),
        )
    };
    let shadow = Shadow {
        offset: [0, 1],
        blur: 3,
        spread: 0,
        color: p.card_shadow,
    };
    ui.painter().set(shadow_slot, shadow.as_shape(rect, corner));
    ui.painter().set(
        fill_slot,
        Shape::Rect(egui::epaint::RectShape::new(
            rect,
            corner,
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        )),
    );
    if opts.interactive {
        let enabled = ui.is_enabled();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, opts.name));
        focus_ring(ui, &response, rect, corner);
        hand(ui, response)
    } else {
        response
    }
}

/// A section label in small spaced capitals, such as `NORTHSTAR PANELS`.
pub fn section_label(ui: &mut Ui, text: &str) -> Response {
    ui.label(Text::Label.color(text, colors(ui).text_tertiary))
}

/// What a [`page_header`] shows.
#[derive(Default)]
pub struct Header<'a> {
    /// A mono tag above the title, such as `web app`, and its tone.
    pub tag: Option<(&'a str, Tone)>,
    /// The title.
    pub title: &'a str,
    /// A line under the title.
    pub subtitle: Option<&'a str>,
    /// Buttons on the right, top-aligned with the title.
    pub actions: Option<&'a mut dyn FnMut(&mut Ui)>,
}

/// A page's header: an optional tag, the title, an optional subtitle, and
/// actions on the right.
pub fn page_header(ui: &mut Ui, header: Header<'_>) {
    let p = colors(ui);
    let Header {
        tag: header_tag,
        title,
        subtitle,
        actions,
    } = header;
    ui.horizontal_top(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if let Some(actions) = actions {
                ui.add_space(0.0);
                actions(ui);
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                if let Some((text, tone)) = header_tag {
                    tag(ui, text, tone);
                    ui.add_space(space::S4);
                }
                ui.add(egui::Label::new(Text::Title.color(title, p.text)).wrap());
                if let Some(subtitle) = subtitle {
                    ui.add_space(space::S2);
                    ui.add(
                        egui::Label::new(Text::Callout.color(subtitle, p.text_secondary)).wrap(),
                    );
                }
            });
        });
    });
}

/// One row of keys and values: `key` on the left, `value` on the right in
/// mono and in `tone`'s color. When the two don't fit side by side but each
/// fits alone, the value goes on a second line under the key, so neither is
/// cut. Only a text too long for a line of its own is cut with "…", the
/// tooltip then saying both in full.
pub fn key_value(ui: &mut Ui, key: &str, value: &str, tone: Tone) -> Response {
    let p = colors(ui);
    let width = ui.available_width();
    let lead = fit::natural(ui, key, Text::Callout.font());
    let trail = fit::natural(ui, value, Text::Mono.font());
    let stacked = lead + space::S16 + trail > width && lead <= width && trail <= width;
    let height = if stacked { STACKED_ROW } else { 32.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let name = format!("{key}: {value}");
    response.widget_info(|| WidgetInfo::labeled(Role::Row, true, &name));
    let (lead, trail) = if stacked {
        (width, width)
    } else {
        fit::share(width, lead, trail, space::S16)
    };
    let (key_line, key_cut) = fit::line(ui, key, Text::Callout.font(), lead);
    let (value_line, value_cut) = fit::line(ui, value, Text::Mono.font(), trail);
    let color = match tone {
        Tone::Neutral => p.text,
        other => p.tone(other),
    };
    let painter = ui.painter();
    if stacked {
        let gap = space::S4;
        let total = key_line.size().y + gap + value_line.size().y;
        let top = rect.center().y - total / 2.0;
        let below = top + key_line.size().y + gap;
        painter.galley(pos2(rect.left(), top), key_line, p.text_secondary);
        painter.galley(pos2(rect.left(), below), value_line, color);
    } else {
        let middle = rect.center().y;
        let at = pos2(rect.left(), middle - key_line.size().y / 2.0);
        painter.galley(at, key_line, p.text_secondary);
        let size = value_line.size();
        painter.galley(
            pos2(rect.right() - size.x, middle - size.y / 2.0),
            value_line,
            color,
        );
    }
    if key_cut || value_cut {
        response.on_hover_text(name)
    } else {
        response
    }
}

/// How tall a key and value row is when the value goes under the key.
const STACKED_ROW: f32 = 54.0;

/// A hairline across the available width, with a little space around it.
pub fn divider(ui: &mut Ui) {
    let p = colors(ui);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, p.hairline),
    );
}

/// A calm placeholder for a page or list with nothing in it: the icon in a
/// soft circle, a title, a sentence, and an optional action, centered.
/// Returns the action's response.
pub fn empty_state(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    body: &str,
    action: Option<Button>,
) -> Option<Response> {
    let p = colors(ui);
    let mut clicked = None;
    ui.vertical_centered(|ui| {
        ui.set_max_width(380.0);
        ui.add_space(space::S8);
        let (circle, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
        ui.painter()
            .circle_filled(circle.center(), 28.0, p.raised_hover);
        icons::paint(
            ui.painter(),
            Rect::from_center_size(circle.center(), Vec2::splat(24.0)),
            icon,
            p.text_tertiary,
        );
        ui.add_space(space::S12);
        ui.label(Text::Headline.color(title, p.text));
        ui.add_space(space::S4);
        ui.add(
            egui::Label::new(Text::Callout.color(body, p.text_secondary))
                .wrap()
                .halign(Align::Center),
        );
        if let Some(button) = action {
            ui.add_space(space::S16);
            clicked = Some(button.show(ui));
        }
        ui.add_space(space::S8);
    });
    clicked
}

/// A breadcrumb trail such as `Projects / New project`: earlier crumbs are
/// clickable, the last is where the user is. Returns the crumb clicked.
pub fn breadcrumb(ui: &mut Ui, crumbs: &[&str]) -> Option<usize> {
    let p = colors(ui);
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        for (index, crumb) in crumbs.iter().enumerate() {
            let last = index + 1 == crumbs.len();
            if last {
                ui.label(Text::BodyStrong.color(*crumb, p.text));
                continue;
            }
            let galley = egui::WidgetText::from(Text::Body.rich(*crumb)).into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                Text::Body.font(),
            );
            let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
            let enabled = ui.is_enabled();
            response.widget_info(|| WidgetInfo::labeled(Role::Link, enabled, *crumb));
            let ease = ease(ui, &response);
            let color = p.text_secondary.lerp_to_gamma(p.text, ease.hover);
            ui.painter().galley(rect.min, galley, color);
            focus_ring(ui, &response, rect, CornerRadius::same(2));
            if hand(ui, response).clicked() {
                clicked = Some(index);
            }
            ui.label(Text::Body.color("/", p.text_tertiary));
        }
    });
    clicked
}

/// A disclosure for technical details: a header with a chevron that turns
/// as it opens, and `add`'s contents below while it is open. Closed at
/// first. Returns the header.
pub fn disclosure(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) -> Response {
    let add: Box<dyn FnOnce(&mut Ui) + '_> = Box::new(add);
    // A column of its own, so it works inside a row too.
    ui.vertical(|ui| disclosure_column(ui, label, add)).inner
}

/// The disclosure, in a top-down layout.
fn disclosure_column(ui: &mut Ui, label: &str, add: Box<dyn FnOnce(&mut Ui) + '_>) -> Response {
    let p = colors(ui);
    let id = ui.scope_id().with("disclosure").with(label);
    let mut open = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let galley = egui::WidgetText::from(Text::Callout.rich(label)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        Text::Callout.font(),
    );
    let size = vec2(14.0 + 6.0 + galley.size().x, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        open = !open;
        ui.data_mut(|data| data.insert_temp(id, open));
    }
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, open, label));
    let turn = ui.ctx().animate_bool_with_time(id, open, motion::HOVER);
    let ease = ease(ui, &response);
    let color = p.text_secondary.lerp_to_gamma(p.text, ease.hover);
    let chevron =
        Rect::from_center_size(pos2(rect.left() + 7.0, rect.center().y), Vec2::splat(14.0));
    paint_chevron(ui, chevron, turn * FRAC_PI_2, color);
    ui.painter().galley(
        pos2(
            chevron.right() + 6.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    focus_ring(ui, &response, rect, CornerRadius::same(4));
    let response = hand(ui, response);
    if open {
        ui.indent(id.with("body"), add);
    }
    response
}

/// A right-pointing chevron in `rect`, turned clockwise by `angle` radians.
pub(crate) fn paint_chevron(ui: &Ui, rect: Rect, angle: f32, color: egui::Color32) {
    let scale = rect.width() / 16.0;
    let (sin, cos) = angle.sin_cos();
    let points = [(6.0_f32, 3.5_f32), (10.5, 8.0), (6.0, 12.5)]
        .map(|(x, y)| {
            let (dx, dy) = (x - 8.0, y - 8.0);
            rect.center() + vec2(dx * cos - dy * sin, dx * sin + dy * cos) * scale
        })
        .to_vec();
    ui.painter().add(PathShape::line(
        points,
        PathStroke::new(icons::STROKE * scale, color),
    ));
}
