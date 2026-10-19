//! The selected node's details: a popover beside it with its label, what
//! the panel says about it, the file behind it, and what can be done:
//! open the file, open the panel that shows more, or ask the Project Agent.

use eframe::egui::{self, Align, Id, Layout, Margin, Order, Rect, Stroke, Ui, pos2, vec2};
use polywright_diagram::{Link, Node};

use super::card;
use super::{DiagramAction, NodeDetail};
use crate::icons::Icon;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{Button, IconButton, Size, tag};

/// The popover's width.
const WIDTH: f32 = 300.0;

/// What the user did in the popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outcome {
    /// Asked for something.
    Act(DiagramAction),
    /// Closed it.
    Close,
}

/// What the Project Agent is asked about `node`.
pub(super) fn question(node: &Node) -> String {
    format!(
        "Tell me about “{}” in this diagram (node `{}`): what it does and what it connects to.",
        node.title(),
        node.id
    )
}

/// Show `node`'s details beside `anchor`, its box on screen, within
/// `canvas`.
pub(super) fn show(
    ui: &Ui,
    id: Id,
    anchor: Rect,
    canvas: Rect,
    node: &Node,
    detail: &NodeDetail,
) -> Option<Outcome> {
    let link = node.link.as_ref();
    let text = detail
        .text
        .as_deref()
        .or_else(|| link.and_then(|link| link.tooltip.as_deref()));
    let file = detail
        .file
        .as_deref()
        .or_else(|| link.and_then(Link::project_path));
    let gap = space::S12;
    let beside = anchor.right() + gap;
    let x = if beside + WIDTH <= canvas.right() - gap {
        beside
    } else {
        anchor.left() - gap - WIDTH
    };
    let mut outcome = None;
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(pos2(x, anchor.top()))
        .constrain_to(canvas.shrink(gap))
        .show(ui.ctx(), |ui| {
            let p = colors(ui);
            egui::Frame::NONE
                .fill(p.overlay)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(radius::CARD)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(space::S16 as i8))
                .show(ui, |ui| {
                    ui.set_width(WIDTH - 2.0 * space::S16);
                    ui.spacing_mut().item_spacing.y = space::S4;
                    ui.horizontal(|ui| {
                        let (dot, _) =
                            ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                        let color = card::tone(p, ui.visuals().dark_mode, node);
                        ui.painter().circle_filled(dot.center(), 4.0, color);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if IconButton::new(Icon::Close, "Close details")
                                .show(ui)
                                .clicked()
                            {
                                outcome = Some(Outcome::Close);
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(
                                    egui::Label::new(Text::Headline.color(node.title(), p.text))
                                        .truncate(),
                                );
                            });
                        });
                    });
                    if let Some(subtitle) = node.subtitle() {
                        ui.label(Text::Mono.color(subtitle, p.text_tertiary));
                    }
                    if let Some(text) = text {
                        ui.add_space(space::S4);
                        ui.add(
                            egui::Label::new(Text::Callout.color(text, p.text_secondary)).wrap(),
                        );
                    }
                    if let Some(file) = file {
                        ui.add_space(space::S4);
                        tag(ui, file, Tone::Neutral);
                    }
                    ui.add_space(space::S8);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(space::S8, space::S8);
                        if let Some(file) = file
                            && Button::secondary("Open file")
                                .icon(Icon::External)
                                .size(Size::Small)
                                .show(ui)
                                .clicked()
                        {
                            outcome = Some(Outcome::Act(DiagramAction::OpenFile(file.to_string())));
                        }
                        if let Some(panel) = &detail.panel
                            && Button::secondary("Open panel")
                                .icon(Icon::Panel)
                                .size(Size::Small)
                                .show(ui)
                                .clicked()
                        {
                            outcome = Some(Outcome::Act(DiagramAction::OpenPanel(panel.clone())));
                        }
                        if Button::secondary("Ask the Project Agent about this")
                            .icon(Icon::Sparkle)
                            .size(Size::Small)
                            .show(ui)
                            .clicked()
                        {
                            outcome = Some(Outcome::Act(DiagramAction::Ask(question(node))));
                        }
                    });
                });
        });
    outcome
}
