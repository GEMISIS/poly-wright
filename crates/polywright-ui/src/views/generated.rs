//! A generated panel's body: the banner while it is only proposed (Keep it
//! or Remove), and its A2UI tree, drawn natively. Buttons send their action
//! to the Project Agent; checkboxes and text fields edit the panel's local
//! data. The panel container draws its header.

use eframe::egui::{self, Margin, Ui};
use polywright_a2ui::{Node, TextVariant};
use polywright_core::Command;
use polywright_core::workspace::ViewSpec;

use super::common;
use super::{Out, ViewEdit};
use crate::a2ui_bridge::EditValue;
use crate::icons::{self, Icon};
use crate::model::workspace::{GeneratedView, Workspace};
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{Button, Size, checkbox, disclosure, divider, text_field};

/// What a proposed panel says about itself.
pub(crate) const PROPOSED_NOTE: &str = "The Project Agent proposed this panel.";

/// Draw the generated panel `id`'s body.
pub(crate) fn show(
    ui: &mut Ui,
    id: &str,
    workspace: &Workspace,
    edits: &mut Vec<ViewEdit>,
    out: &mut Out<'_>,
) {
    let Some(view) = workspace.get(id) else {
        return;
    };
    proposal(ui, &view.spec, workspace, out);
    let p = colors(ui);
    if let Some(action) = workspace.sent_actions.get(id) {
        let text = format!("Sent “{action}” to the Project Agent.");
        ui.label(Text::Caption.color(text, p.text_tertiary));
    }
    if let Some(refusal) = workspace.refusals.get(id) {
        common::refusal(ui, refusal);
    }
    body(ui, view, edits, out);
}

/// The banner of a proposed panel, with Keep it and Remove.
fn proposal(ui: &mut Ui, spec: &ViewSpec, workspace: &Workspace, out: &mut Out<'_>) {
    if spec.accepted {
        return;
    }
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.warning_subtle)
        .corner_radius(radius::CARD)
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                icons::show(ui, Icon::Sparkle, 16.0, p.warning);
                ui.label(Text::Body.color(PROPOSED_NOTE, p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if workspace.pending.contains(&spec.id) {
                        ui.label(Text::Callout.color("Saving…", p.text_secondary));
                        return;
                    }
                    if Button::ghost("Remove").size(Size::Small).show(ui).clicked() {
                        out.outbox.push(Command::RemoveView(spec.id.clone()));
                    }
                    if Button::primary("Keep it")
                        .size(Size::Small)
                        .show(ui)
                        .clicked()
                    {
                        out.outbox.push(Command::AcceptView(spec.id.clone()));
                    }
                });
            });
        });
    ui.add_space(space::S16);
}

/// The panel's tree, or honestly why it cannot be drawn.
fn body(ui: &mut Ui, view: &GeneratedView, edits: &mut Vec<ViewEdit>, out: &mut Out<'_>) {
    let p = colors(ui);
    let drawn = match &view.drawn {
        Ok(drawn) => drawn,
        Err(message) => {
            egui::Frame::NONE
                .fill(p.danger_subtle)
                .corner_radius(radius::CARD)
                .inner_margin(Margin::same(space::S16 as i8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(Text::BodyStrong.color("This panel couldn’t be shown.", p.text));
                    ui.label(Text::Callout.color(
                        "Ask the Project Agent to fix it, or remove it.",
                        p.text_secondary,
                    ));
                    disclosure(ui, "Details", |ui| {
                        ui.add(egui::Label::new(Text::Mono.color(message, p.text_tertiary)).wrap());
                    });
                });
            return;
        }
    };
    if let Some(message) = &drawn.edit_error {
        let text = format!("That change couldn’t be saved: {message}");
        ui.label(Text::Callout.color(text, p.danger));
    }
    egui::ScrollArea::vertical()
        .id_salt("polywright-generated")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut tree = TreeCtx {
                view: &view.spec.id,
                edits,
                out,
            };
            node(ui, &drawn.tree, &mut tree);
        });
}

/// Where a tree's controls send what they do.
pub(crate) struct TreeCtx<'a, 'b> {
    /// The view the tree belongs to.
    pub(crate) view: &'a str,
    /// Edits to the view's data, applied after the frame.
    pub(crate) edits: &'a mut Vec<ViewEdit>,
    /// Commands.
    pub(crate) out: &'a mut Out<'b>,
}

/// Draw one node and everything under it.
pub(crate) fn node(ui: &mut Ui, tree: &Node, ctx: &mut TreeCtx<'_, '_>) {
    match tree {
        Node::Text { text, variant } => {
            let color = match variant {
                TextVariant::Caption => colors(ui).text_secondary,
                _ => colors(ui).text,
            };
            ui.add(egui::Label::new(text_style(text, *variant).color(color)).wrap());
        }
        Node::Button {
            id,
            label,
            primary,
            action,
        } => button(ui, id, label, *primary, action.as_ref(), ctx),
        Node::Row(children) => {
            ui.horizontal_wrapped(|ui| children_of(ui, children, ctx));
        }
        Node::Column(children) => {
            ui.vertical(|ui| children_of(ui, children, ctx));
        }
        Node::List(children) => {
            ui.vertical(|ui| {
                for (index, child) in children.iter().enumerate() {
                    if index > 0 {
                        divider(ui);
                    }
                    node(ui, child, ctx);
                }
            });
        }
        Node::Card(child) => common::card(ui, &mut |ui| node(ui, child, ctx)),
        Node::Divider => divider(ui),
        Node::CheckBox {
            id,
            label,
            checked,
            path,
        } => {
            let mut value = *checked;
            ui.push_id(id, |ui| {
                ui.add_enabled_ui(path.is_some(), |ui| {
                    checkbox(ui, &mut value, label);
                });
            });
            let changed = value != *checked;
            edit(ctx, path.as_deref(), changed, EditValue::Bool(value));
        }
        Node::TextField {
            id,
            label,
            value,
            path,
        } => {
            let mut text = value.clone();
            ui.push_id(id, |ui| {
                ui.label(Text::Callout.color(label, colors(ui).text_secondary));
                ui.add_enabled_ui(path.is_some(), |ui| {
                    text_field(ui, &mut text, label, "");
                });
            });
            let changed = text != *value;
            edit(ctx, path.as_deref(), changed, EditValue::Text(text));
        }
    }
}

fn children_of(ui: &mut Ui, children: &[Node], ctx: &mut TreeCtx<'_, '_>) {
    for child in children {
        node(ui, child, ctx);
    }
}

/// How a Text node of `variant` looks.
pub(crate) fn text_style(text: &str, variant: TextVariant) -> egui::RichText {
    match variant {
        TextVariant::H1 => Text::Title.rich(text),
        TextVariant::H2 => Text::Headline.rich(text),
        TextVariant::Body => Text::Body.rich(text),
        TextVariant::Caption => Text::Callout.rich(text),
    }
}

fn button(
    ui: &mut Ui,
    id: &str,
    label: &str,
    primary: bool,
    action: Option<&polywright_a2ui::ResolvedAction>,
    ctx: &mut TreeCtx<'_, '_>,
) {
    let clicked = ui
        .push_id(id, |ui| {
            let button = if primary {
                Button::primary(label)
            } else {
                Button::secondary(label)
            };
            button.enabled(action.is_some()).show(ui)
        })
        .inner
        .clicked();
    if let Some(action) = action.filter(|_| clicked) {
        ctx.out.outbox.push(Command::ViewAction {
            view: ctx.view.to_string(),
            action: action.name.clone(),
            context: action.context.clone(),
        });
    }
}

/// Queue an edit when the control `changed` and is bound to the view's
/// data. An unbound control is read-only, so it never changes.
fn edit(ctx: &mut TreeCtx<'_, '_>, path: Option<&str>, changed: bool, value: EditValue) {
    if let Some(path) = path.filter(|_| changed) {
        ctx.edits.push(ViewEdit {
            view: ctx.view.to_string(),
            path: path.to_string(),
            value,
        });
    }
}

#[cfg(test)]
mod tests;
