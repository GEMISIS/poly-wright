//! A generated view: its header (with Accept and Remove while it is only
//! proposed) and its A2UI tree, drawn natively. Buttons send their action to
//! the Project Agent; checkboxes and text fields edit the view's local data.

use eframe::egui::{self, RichText, Ui};
use polywright_a2ui::{Node, TextVariant};
use polywright_core::Command;
use polywright_core::workspace::ViewSpec;

use super::common::{self, badge};
use super::{Out, ViewEdit};
use crate::a2ui_bridge::EditValue;
use crate::model::workspace::{GeneratedView, Workspace};
use crate::theme;
use crate::widgets;

/// What a proposed view says about itself.
pub(crate) const PROPOSED_NOTE: &str = "The Project Agent proposed this view. Accept it to keep \
    it in your workspace, or remove it.";

/// Draw the generated view `id`.
pub(crate) fn show(
    ui: &mut Ui,
    id: &str,
    workspace: &Workspace,
    edits: &mut Vec<ViewEdit>,
    out: &mut Out<'_>,
) {
    let Some(view) = workspace.get(id) else {
        ui.label(RichText::new("This view is no longer in the workspace.").weak());
        return;
    };
    header(ui, &view.spec, workspace, out);
    if let Some(action) = workspace.sent_actions.get(id) {
        let text = format!("Sent \"{action}\" to the Project Agent.");
        ui.label(RichText::new(text).small().weak());
    }
    if let Some(refusal) = workspace.refusals.get(id) {
        common::refusal(ui, refusal);
    }
    ui.add_space(6.0);
    body(ui, view, edits, out);
}

fn header(ui: &mut Ui, spec: &ViewSpec, workspace: &Workspace, out: &mut Out<'_>) {
    ui.horizontal(|ui| {
        ui.heading(&spec.title);
        if !spec.accepted {
            badge(ui, "Proposed", theme::palette(ui.visuals()).warn);
        }
    });
    if !spec.description.is_empty() {
        ui.label(RichText::new(&spec.description).weak());
    }
    if workspace.pending.contains(&spec.id) {
        ui.label(RichText::new("Saving...").weak());
        return;
    }
    if spec.accepted {
        if widgets::button(ui, out.feedback, "Remove view").clicked() {
            out.outbox.push(Command::RemoveView(spec.id.clone()));
        }
        return;
    }
    ui.label(RichText::new(PROPOSED_NOTE).small());
    ui.horizontal(|ui| {
        let accept = polywright_audio::Cue::Confirm;
        if widgets::primary_button(ui, out.feedback, "Accept", accept).clicked() {
            out.outbox.push(Command::AcceptView(spec.id.clone()));
        }
        if widgets::button(ui, out.feedback, "Remove").clicked() {
            out.outbox.push(Command::RemoveView(spec.id.clone()));
        }
    });
}

/// The view's tree, or honestly why it cannot be drawn.
fn body(ui: &mut Ui, view: &GeneratedView, edits: &mut Vec<ViewEdit>, out: &mut Out<'_>) {
    let bad = theme::palette(ui.visuals()).bad;
    let drawn = match &view.drawn {
        Ok(drawn) => drawn,
        Err(message) => {
            let text = format!("This view could not be drawn: {message}");
            ui.label(RichText::new(text).color(bad));
            return;
        }
    };
    if let Some(message) = &drawn.edit_error {
        let text = format!("That change could not be saved: {message}");
        ui.label(RichText::new(text).color(bad));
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
    /// Cues and commands.
    pub(crate) out: &'a mut Out<'b>,
}

/// Draw one node and everything under it.
pub(crate) fn node(ui: &mut Ui, tree: &Node, ctx: &mut TreeCtx<'_, '_>) {
    match tree {
        Node::Text { text, variant } => {
            ui.label(text_style(text, *variant));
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
                        ui.separator();
                    }
                    node(ui, child, ctx);
                }
            });
        }
        Node::Card(child) => common::card(ui, &mut |ui| node(ui, child, ctx)),
        Node::Divider => {
            ui.separator();
        }
        Node::CheckBox {
            id,
            label,
            checked,
            path,
        } => {
            let mut value = *checked;
            ui.push_id(id, |ui| {
                ui.add_enabled_ui(path.is_some(), |ui| {
                    widgets::checkbox(ui, ctx.out.feedback, &mut value, label);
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
                ui.label(RichText::new(label).small().weak());
                ui.add_enabled_ui(path.is_some(), |ui| {
                    widgets::text_input(ui, &mut text, label, "");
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
pub(crate) fn text_style(text: &str, variant: TextVariant) -> RichText {
    let text = RichText::new(text);
    match variant {
        TextVariant::H1 => text.size(22.0).strong(),
        TextVariant::H2 => text.size(17.0).strong(),
        TextVariant::Body => text,
        TextVariant::Caption => text.small().weak(),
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
            ui.add_enabled_ui(action.is_some(), |ui| {
                if primary {
                    let cue = polywright_audio::Cue::Click;
                    widgets::primary_button(ui, ctx.out.feedback, label, cue)
                } else {
                    widgets::button(ui, ctx.out.feedback, label)
                }
            })
            .inner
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
