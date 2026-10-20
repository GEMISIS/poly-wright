//! What floats over the canvas: a node's menu beside it, with its actions
//! and "Open", and the field that renames it in place.

use egui::{Area, Id, Key, Margin, Order, Rect, Stroke, Ui, pos2};
use pipeui_graph::GraphNode;

use crate::controls::{ButtonSpec, ButtonStyle, Controls, FieldSpec};
use crate::theme::Theme;

/// The menu's width.
const WIDTH: f32 = 220.0;

/// The space between a node and its menu.
const GAP: f32 = 12.0;

/// What the menu's item for a node's `open` says.
pub(crate) const OPEN: &str = "Open";

/// What the rename field is called.
pub(crate) const RENAME: &str = "Rename";

/// What the user picked in a node's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pick {
    /// One of its actions, by id.
    Action(String),
    /// Its "Open".
    Open,
}

/// Whether `node`'s menu has anything in it.
pub(crate) fn has_items(node: &GraphNode) -> bool {
    !node.actions.is_empty() || node.open.is_some()
}

/// `node`'s menu beside `anchor`, its box on screen, within `canvas`: its
/// label, its text, its actions and "Open" when it has an `open`. What
/// the user picked, if anything.
pub(crate) fn menu(
    ui: &Ui,
    controls: &dyn Controls,
    theme: &Theme,
    id: Id,
    anchor: Rect,
    canvas: Rect,
    node: &GraphNode,
) -> Option<Pick> {
    let beside = anchor.right() + GAP;
    let x = match beside + WIDTH <= canvas.right() - GAP {
        true => beside,
        false => anchor.left() - GAP - WIDTH,
    };
    Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(pos2(x, anchor.top()))
        .constrain_to(canvas.shrink(GAP))
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(theme.raised)
                .stroke(Stroke::new(1.0, theme.border))
                .corner_radius(theme.radius)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(WIDTH - 20.0);
                    let label = egui::RichText::new(&node.label)
                        .size(theme.heading_size)
                        .strong()
                        .color(theme.text);
                    ui.add(egui::Label::new(label).truncate());
                    if let Some(text) = &node.text {
                        let text = egui::RichText::new(text)
                            .font(theme.mono())
                            .color(theme.text_tertiary);
                        ui.label(text);
                    }
                    let mut picked = None;
                    let mut item = |ui: &mut Ui, label: &str, pick: Pick| {
                        let spec = ButtonSpec {
                            label,
                            style: ButtonStyle::Plain,
                            icon: None,
                            busy: false,
                            enabled: true,
                        };
                        if controls.button(ui, &spec).clicked() {
                            picked = Some(pick);
                        }
                    };
                    for action in &node.actions {
                        item(ui, &action.label, Pick::Action(action.id.clone()));
                    }
                    if node.open.is_some() {
                        item(ui, OPEN, Pick::Open);
                    }
                    picked
                })
                .inner
        })
        .inner
}

/// The field that renames a node, over `anchor`, its box on screen,
/// holding `text`. It takes the keyboard focus when `focus`. `Some(true)`
/// when Enter commits it, `Some(false)` when it is left any other way
/// (Escape, a click elsewhere), `None` while it is being edited.
pub(crate) fn rename(
    ui: &Ui,
    controls: &dyn Controls,
    theme: &Theme,
    id: Id,
    anchor: Rect,
    text: &mut String,
    focus: bool,
) -> Option<bool> {
    Area::new(id.with("area"))
        .order(Order::Foreground)
        .fixed_pos(anchor.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(theme.raised)
                .stroke(Stroke::new(1.0, theme.accent))
                .corner_radius(theme.radius)
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width(anchor.width().max(160.0));
                    let spec = FieldSpec {
                        id,
                        label: RENAME,
                        placeholder: "",
                        multiline: false,
                        secret: false,
                        max_length: None,
                    };
                    let response = controls.text_field(ui, &spec, text);
                    if focus {
                        response.request_focus();
                    }
                    let enter = ui.input(|input| input.key_pressed(Key::Enter));
                    response.lost_focus().then_some(enter)
                })
                .inner
        })
        .inner
}
