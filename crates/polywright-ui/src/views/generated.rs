//! A generated panel's body: the banner while it is only proposed (Keep it
//! or Remove), and its A2UI tree, drawn natively with the shell's own
//! widgets so a panel the agent made looks like it belongs.
//!
//! Buttons send their action to the Project Agent; checkboxes and text
//! fields edit the panel's local data. A list is a grouped card of rows, a
//! card is a raised card, headings use the type scale. Documents, tables,
//! charts, progress, badges and tabs draw natively ([`content`], [`table`],
//! [`chart`]), and content waiting for its file says so. A panel still
//! loading shows skeleton rows, one with nothing in it an invitation to ask
//! for content, and one that cannot be drawn its error (see
//! [`super::panel_frame`], which also draws a pending task's pill and the
//! preview's outline). The panel container draws its header.

use eframe::egui::{self, Align, Layout, Margin, Stroke, Ui, vec2};
use polywright_a2ui::{Node, Target, TextVariant};
use polywright_core::Command;
use polywright_core::workspace::ViewSpec;

use super::diagram::DiagramAction;
use super::{Out, UiState, ViewEdit};
use super::{common, panel_frame};

mod chart;
mod content;
pub(crate) mod media;
pub(crate) mod playback;
pub(crate) mod table;
pub(crate) mod web;
use crate::a2ui_bridge::EditValue;
use crate::icons::{self, Icon};
use crate::model::workspace::{GeneratedView, Workspace};
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{
    Button, CardOpts, Size, card, checkbox, divider, empty_state, skeleton, spinner, text_field,
};

/// What a proposed panel says about itself.
pub(crate) const PROPOSED_NOTE: &str = "The Project Agent proposed this panel.";

/// What a proposed panel says to do about it.
pub(crate) const PROPOSED_HINT: &str = "Keep it to add it to your workspace, or remove it.";

/// What a panel with nothing in it says.
pub(crate) const EMPTY: &str = "This panel has nothing in it yet. Ask the Project Agent to fill \
    it in.";

/// What an empty list in a panel says.
pub(crate) const EMPTY_LIST: &str = "Nothing here yet.";

/// The widest a text field in a panel grows.
const FIELD_WIDTH: f32 = 440.0;

/// Draw the generated panel `id`'s body.
pub(crate) fn show(
    ui: &mut Ui,
    id: &str,
    workspace: &Workspace,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let Some(view) = workspace.shown(id) else {
        if workspace.loading {
            loading(ui);
        }
        return;
    };
    panel_frame::notes(ui, id, workspace, ui_state, out);
    proposal(ui, &view.spec, workspace, out);
    let p = colors(ui);
    if let Some(action) = workspace.sent_actions.get(id) {
        let text = format!("Sent “{action}” to the Project Agent.");
        ui.horizontal(|ui| {
            icons::show(ui, Icon::Sparkle, 14.0, p.accent_text);
            ui.label(Text::Caption.color(text, p.text_secondary));
        });
        ui.add_space(space::S8);
    }
    if let Some(refusal) = workspace.refusals.get(id) {
        common::refusal(ui, refusal);
        ui.add_space(space::S8);
    }
    let previewing = workspace.previews.contains_key(id);
    panel_frame::outlined(ui, previewing, |ui| body(ui, view, ui_state, out));
}

/// Skeleton rows while the workspace is on its way.
fn loading(ui: &mut Ui) {
    skeleton(ui, vec2(220.0, 26.0));
    ui.add_space(space::S8);
    skeleton(ui, vec2(ui.available_width().min(420.0), 14.0));
    ui.add_space(space::S24);
    for _ in 0..4 {
        skeleton(ui, vec2(ui.available_width(), 40.0));
        ui.add_space(space::S8);
    }
}

/// The banner of a proposed panel, with Keep it and Remove.
fn proposal(ui: &mut Ui, spec: &ViewSpec, workspace: &Workspace, out: &mut Out<'_>) {
    if spec.accepted {
        return;
    }
    card(ui, CardOpts::default(), |ui| {
        let p = colors(ui);
        ui.horizontal(|ui| {
            let (circle, _) = ui.allocate_exact_size(vec2(36.0, 36.0), egui::Sense::hover());
            ui.painter()
                .circle_filled(circle.center(), 18.0, p.accent_subtle);
            icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(circle.center(), vec2(18.0, 18.0)),
                Icon::Sparkle,
                p.accent_text,
            );
            ui.add_space(space::S4);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if workspace.pending.contains(&spec.id) {
                    ui.label(Text::Callout.color("Saving…", p.text_secondary));
                    spinner(ui, 14.0);
                } else {
                    if Button::primary("Keep it")
                        .size(Size::Small)
                        .show(ui)
                        .clicked()
                    {
                        out.outbox.push(Command::AcceptView(spec.id.clone()));
                    }
                    if Button::ghost("Remove").size(Size::Small).show(ui).clicked() {
                        out.outbox.push(Command::RemoveView(spec.id.clone()));
                    }
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = space::S2;
                    ui.label(Text::BodyStrong.color(PROPOSED_NOTE, p.text));
                    ui.add(
                        egui::Label::new(Text::Callout.color(PROPOSED_HINT, p.text_secondary))
                            .wrap(),
                    );
                });
            });
        });
    });
    ui.add_space(space::S20);
}

/// Whether `tree` shows nothing: no text, no controls, only empty
/// containers and dividers.
pub(crate) fn is_empty(tree: &Node) -> bool {
    match tree {
        Node::Text { text, .. } => text.trim().is_empty(),
        Node::Row(children) | Node::Column(children) | Node::List(children) => {
            children.iter().all(is_empty)
        }
        Node::Card(child) => is_empty(child),
        Node::Divider => true,
        Node::Markdown { text, .. } | Node::Badge { text, .. } => text.trim().is_empty(),
        Node::Diagram { source, .. } => source.trim().is_empty(),
        Node::Tabs { tabs, .. } => tabs.iter().all(|(_, child)| is_empty(child)),
        Node::Button { .. }
        | Node::Slider { .. }
        | Node::CheckBox { .. }
        | Node::TextField { .. }
        | Node::Table { .. }
        | Node::Chart { .. }
        | Node::Progress { .. }
        | Node::Waiting { .. }
        | Node::Image { .. }
        | Node::WebView { .. }
        | Node::Model3D { .. }
        | Node::Video { .. } => false,
    }
}

/// The panel's tree, or honestly why it cannot be drawn.
fn body(ui: &mut Ui, view: &GeneratedView, ui_state: &mut UiState, out: &mut Out<'_>) {
    let p = colors(ui);
    let drawn = match &view.drawn {
        Ok(drawn) => drawn,
        Err(message) => {
            panel_frame::error(ui, &view.spec, message, ui_state);
            return;
        }
    };
    if let Some(message) = &drawn.edit_error {
        let text = format!("That change couldn’t be saved: {message}");
        ui.horizontal(|ui| {
            icons::show(ui, Icon::Close, 14.0, p.danger);
            ui.label(Text::Callout.color(text, p.danger));
        });
        ui.add_space(space::S8);
    }
    if is_empty(&drawn.tree) {
        ui.add_space(space::S32);
        let ask = Button::secondary("Ask the agent").icon(Icon::Sparkle);
        if empty_state(ui, Icon::Panel, "Nothing here yet", EMPTY, Some(ask))
            .is_some_and(|response| response.clicked())
        {
            let prompt = format!("Fill in the {} panel: ", view.spec.title);
            ui_state.ask_agent(Some(&prompt));
        }
        return;
    }
    let requests = egui::ScrollArea::vertical()
        .id_salt("polywright-generated")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut tree = TreeCtx::new(&view.spec.id, &mut ui_state.edits, out);
            node(ui, &drawn.tree, &mut tree);
            ui.add_space(space::S24);
            tree.requests
        })
        .inner;
    ui_state.diagram_requests.extend(requests);
}

/// Where a tree's controls send what they do.
pub(crate) struct TreeCtx<'a, 'b> {
    /// The view the tree belongs to.
    pub(crate) view: &'a str,
    /// Edits to the view's data, applied after the frame.
    pub(crate) edits: &'a mut Vec<ViewEdit>,
    /// Commands.
    pub(crate) out: &'a mut Out<'b>,
    /// Whether the node is inside a card, so a list in it needs no card of
    /// its own.
    pub(crate) in_card: bool,
    /// Whether the node sits in a row of things sized to their contents, so
    /// an image with a height is a tile.
    pub(crate) in_row: bool,
    /// The height a card placed straight in a row of blocks fills, so the
    /// row's cards line up.
    fill: Option<f32>,
    /// How tall the last card's contents were, before any filling.
    took: f32,
    /// What the tree's diagrams were asked to do, for the panel container.
    pub(crate) requests: Vec<DiagramAction>,
}

impl<'a, 'b> TreeCtx<'a, 'b> {
    /// What the tree of `view` reads and writes: its `edits` and the `out`
    /// of its commands.
    pub(crate) fn new(view: &'a str, edits: &'a mut Vec<ViewEdit>, out: &'a mut Out<'b>) -> Self {
        Self {
            view,
            edits,
            out,
            in_card: false,
            in_row: false,
            fill: None,
            took: 0.0,
            requests: Vec::new(),
        }
    }
}

/// Draw one node and everything under it.
pub(crate) fn node(ui: &mut Ui, tree: &Node, ctx: &mut TreeCtx<'_, '_>) {
    match tree {
        Node::Text { text, variant } => text_node(ui, text, *variant),
        Node::Button {
            id,
            label,
            primary,
            action,
            local,
        } => button(
            ui,
            id,
            label,
            *primary,
            action.as_ref(),
            local.as_ref(),
            ctx,
        ),
        Node::Slider {
            id,
            label,
            value,
            min,
            max,
            step,
            target,
        } => {
            let node = SliderNode {
                id,
                label: label.as_deref(),
                value: *value,
                min: *min,
                max: *max,
                step: *step,
                target: target.as_ref(),
            };
            slider(ui, &node, ctx);
        }
        Node::Row(children) if children.iter().any(is_block) => columns(ui, children, ctx),
        Node::Row(children) => {
            let outer = ctx.in_row;
            ctx.in_row = true;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(space::S8, space::S8);
                children_of(ui, children, ctx);
            });
            ctx.in_row = outer;
        }
        Node::Column(children) if ctx.in_row => {
            // A column in a row starts its own layout.
            ctx.in_row = false;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S12;
                children_of(ui, children, ctx);
            });
            ctx.in_row = true;
        }
        Node::Column(children) => {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S12;
                children_of(ui, children, ctx);
            });
        }
        Node::List(children) => list(ui, children, ctx),
        Node::Card(child) => {
            let outer = ctx.in_card;
            ctx.in_card = true;
            let fill = ctx.fill.take();
            card(ui, CardOpts::default(), |ui| {
                // Reserved from the top, before the contents are drawn.
                if let Some(fill) = fill {
                    ui.set_min_height(fill);
                }
                let took = ui.scope(|ui| node(ui, child, ctx)).response.rect.height();
                ctx.took = took;
            });
            ctx.in_card = outer;
        }
        Node::Divider => {
            ui.add_space(space::S4);
            divider(ui);
            ui.add_space(space::S4);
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
                    checkbox(ui, &mut value, label);
                });
            });
            let changed = value != *checked;
            if changed {
                write(ctx, path.as_deref().map(data), EditValue::Bool(value));
            }
        }
        Node::TextField {
            id,
            label,
            value,
            path,
        } => {
            let mut text = value.clone();
            ui.push_id(id, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S4;
                    ui.set_max_width(FIELD_WIDTH);
                    ui.label(Text::Callout.color(label, colors(ui).text_secondary));
                    ui.add_enabled_ui(path.is_some(), |ui| {
                        text_field(ui, &mut text, label, "");
                    });
                });
            });
            let changed = text != *value;
            if changed {
                write(ctx, path.as_deref().map(data), EditValue::Text(text));
            }
        }
        Node::Markdown { id, text } => content::markdown(ui, id, text, ctx),
        Node::Diagram {
            id,
            source,
            details,
        } => content::diagram(ui, id, source, details, ctx),
        Node::Table { id, columns, rows } => {
            let key = egui::Id::unique(("polywright-table", ctx.view, id));
            table::show(ui, key, columns, rows);
        }
        Node::Chart {
            kind,
            labels,
            series,
            ..
        } => chart::show(ui, *kind, labels, series),
        Node::Progress { value, label } => content::progress(ui, *value, label.as_deref()),
        Node::Badge { text, tone } => content::badge(ui, text, *tone),
        Node::Tabs { id, tabs } => content::tabs(ui, id, tabs, ctx),
        Node::Waiting { file, problem, .. } => content::waiting(ui, file, problem.as_deref()),
        Node::WebView {
            id,
            src,
            note,
            capabilities,
            size,
        } => web::web_view(ui, id, src, note, capabilities, *size, ctx),
        Node::Model3D {
            id,
            file,
            size,
            toolbar,
            details,
        } => web::model_3d(ui, id, file, *size, *toolbar, details, ctx),
        Node::Image {
            id,
            src,
            alt,
            caption,
            fit,
            height,
        } => {
            let image = media::ImageNode {
                id,
                src: src.as_deref(),
                alt,
                caption: caption.as_deref(),
                fit: *fit,
                height: *height,
            };
            media::image(ui, &image, ctx);
        }
        Node::Video {
            id,
            file,
            poster,
            controls,
            muted,
            size,
            trim,
            bind,
        } => {
            let video = web::VideoNode {
                id,
                player: polywright_webview::Player {
                    file,
                    poster: poster.as_deref(),
                    controls: *controls,
                    muted: *muted,
                    trim: *trim,
                },
                size: *size,
                bind,
            };
            web::video(ui, &video, ctx);
        }
    }
}

/// A Text node: headings in the type scale, captions secondary.
fn text_node(ui: &mut Ui, text: &str, variant: TextVariant) {
    let p = colors(ui);
    let heading = matches!(variant, TextVariant::H1 | TextVariant::H2);
    if heading && ui.cursor().top() > ui.min_rect().top() {
        // A heading after other content starts a new section.
        ui.add_space(space::S8);
    }
    let color = match variant {
        TextVariant::Caption => p.text_secondary,
        _ => p.text,
    };
    ui.add(egui::Label::new(text_style(text, variant).color(color)).wrap());
}

/// A list: its rows split by hairlines, inside a grouped card unless it is
/// already in one; an empty list says so.
fn list(ui: &mut Ui, children: &[Node], ctx: &mut TreeCtx<'_, '_>) {
    let p = colors(ui);
    if children.is_empty() {
        ui.label(Text::Callout.color(EMPTY_LIST, p.text_tertiary));
        return;
    }
    let rows = |ui: &mut Ui, ctx: &mut TreeCtx<'_, '_>| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (index, child) in children.iter().enumerate() {
            if index > 0 {
                divider(ui);
            }
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(0, space::S8 as i8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    node(ui, child, ctx);
                });
        }
    };
    if ctx.in_card {
        ui.vertical(|ui| rows(ui, ctx));
        return;
    }
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S4 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ctx.in_card = true;
            rows(ui, ctx);
            ctx.in_card = false;
        });
}

/// Whether `node` fills the width it is given, as a card, a column, a list,
/// a text field or any content but a badge (or an image with a height) does,
/// rather than sizing to its contents.
pub(crate) fn is_block(node: &Node) -> bool {
    matches!(
        node,
        Node::Image { height: None, .. }
            | Node::Video { .. }
            | Node::Card(_)
            | Node::Column(_)
            | Node::List(_)
            | Node::TextField { .. }
            | Node::Slider { .. }
            | Node::Markdown { .. }
            | Node::Diagram { .. }
            | Node::Table { .. }
            | Node::Chart { .. }
            | Node::Progress { .. }
            | Node::Tabs { .. }
            | Node::WebView { .. }
            | Node::Model3D { .. }
            | Node::Waiting { .. }
    )
}

/// The narrowest a column of a row gets before the row stacks instead.
const COLUMN_MIN: f32 = 200.0;

/// A row of blocks as equal columns side by side, or stacked when there is
/// no room for them. Cards side by side grow to the tallest one's height,
/// measured the frame before.
fn columns(ui: &mut Ui, children: &[Node], ctx: &mut TreeCtx<'_, '_>) {
    let gap = space::S16;
    let count = children.len() as f32;
    let width = (ui.available_width() - gap * (count - 1.0)) / count;
    if width < COLUMN_MIN {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S12;
            children_of(ui, children, ctx);
        });
        return;
    }
    let key = ui.make_persistent_id("polywright-row-fill");
    let fill = ui.data(|data| data.get_temp::<f32>(key));
    let mut tallest: f32 = 0.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for child in children {
            ui.allocate_ui(vec2(width, 0.0), |ui| {
                ui.set_width(width);
                ctx.fill = fill.filter(|_| matches!(child, Node::Card(_)));
                ctx.took = 0.0;
                node(ui, child, ctx);
                tallest = tallest.max(ctx.took);
            });
        }
    });
    if fill != Some(tallest) {
        ui.data_mut(|data| data.insert_temp(key, tallest));
        ui.ctx().request_discard("the cards of a row line up");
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
    local: Option<&polywright_a2ui::Bind>,
    ctx: &mut TreeCtx<'_, '_>,
) {
    let clicked = ui
        .push_id(id, |ui| {
            let button = if primary {
                Button::primary(label)
            } else {
                Button::secondary(label)
            };
            button.enabled(action.is_some() || local.is_some()).show(ui)
        })
        .inner
        .clicked();
    if let Some(local) = local.filter(|_| clicked) {
        let value = EditValue::Json(local.value.clone());
        write(ctx, Some(local.target.clone()), value);
        return;
    }
    if let Some(action) = action.filter(|_| clicked) {
        ctx.out.outbox.push(Command::ViewAction {
            view: ctx.view.to_string(),
            action: action.name.clone(),
            context: action.context.clone(),
        });
    }
}

/// The view's data at `path`, as a place to write.
fn data(path: &str) -> Target {
    Target::Data(path.to_owned())
}

/// Queue an edit of `target` to `value`, when the control is bound: an
/// unbound control is read-only, so it never changes.
pub(crate) fn write(ctx: &mut TreeCtx<'_, '_>, target: Option<Target>, value: EditValue) {
    let Some(target) = target else {
        return;
    };
    let (file, path) = match target {
        Target::Data(path) => (None, path),
        Target::File { file, pointer } => (Some(file), pointer),
    };
    ctx.edits.push(ViewEdit {
        view: ctx.view.to_string(),
        file,
        path,
        value,
    });
}

/// A Slider: its label, and a slider that writes where it is bound,
/// snapped to its step.
fn slider(ui: &mut Ui, slider: &SliderNode<'_>, ctx: &mut TreeCtx<'_, '_>) {
    let p = colors(ui);
    let mut value = slider.value as f32;
    let name = slider.label.unwrap_or("Value");
    ui.push_id(slider.id, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S4;
            if let Some(label) = slider.label {
                ui.label(Text::Callout.color(label, p.text_secondary));
            }
            ui.add_enabled_ui(slider.target.is_some(), |ui| {
                let range = slider.min as f32..=slider.max as f32;
                crate::widgets::slider(ui, &mut value, range, name);
            });
        });
    });
    let mut moved = f64::from(value);
    if let Some(step) = slider.step {
        moved = (slider.min + ((moved - slider.min) / step).round() * step).min(slider.max);
    }
    if (moved - slider.value).abs() > f64::EPSILON {
        write(ctx, slider.target.cloned(), EditValue::Json(moved.into()));
    }
}

/// One Slider.
struct SliderNode<'a> {
    /// Its id, stable across renders.
    id: &'a str,
    /// What it sets.
    label: Option<&'a str>,
    /// Its number.
    value: f64,
    /// The low end.
    min: f64,
    /// The high end.
    max: f64,
    /// The step it snaps to.
    step: Option<f64>,
    /// Where it writes.
    target: Option<&'a Target>,
}

/// The tone a panel's state reads in on Project start's cards.
pub(crate) fn state_tone(view: &GeneratedView) -> (&'static str, Tone) {
    if view.drawn.is_err() {
        ("failed", Tone::Danger)
    } else if view.spec.accepted {
        ("ready", Tone::Success)
    } else {
        ("proposed", Tone::Warning)
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod viz_tests;
