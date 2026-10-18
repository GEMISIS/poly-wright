//! The panel container: every page the nav opens is shown in it, built-in
//! or generated, so they all share one frame.
//!
//! ```text
//! ┌ header: title, description            [tag] [⋯] ┐
//! │ notices                                         │
//! │ body (scrolls; centered to its reading width)   │
//! └ ask bar: [RO] Ask the agent about Roadmap…  Ask ┘
//! ```
//!
//! [`show`] draws the frame for the current page; [`page_frame`] says what
//! a page's header holds and whether it has an ask bar; [`ask_bar`] sends
//! what is typed into the Project Agent's conversation and opens the
//! drawer on it.

use eframe::egui::{self, Align, Layout, Margin, Ui};
use polywright_core::{Command, Project};

use super::Ctx;
use crate::model::workspace::Workspace;
use crate::theme::{Text, Tone, colors, radius, shell, space};
use crate::views::{Out, Page, Unsent, changes, decisions, generated, notices, project_start};
use crate::widgets::indicator::initials;
use crate::widgets::{Button, Size, menu_item, monogram, more_menu, page_header, tag, text_field};

/// What a page's frame holds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PageFrame {
    /// The header's title, or `None` for a page that draws its own hero.
    pub(crate) title: Option<String>,
    /// The line under the title.
    pub(crate) description: Option<String>,
    /// A tag on the header's right, such as `proposed`.
    pub(crate) tag: Option<(&'static str, Tone)>,
    /// The panel the "…" menu acts on, for a generated panel.
    pub(crate) panel: Option<String>,
    /// The ask bar's subject, or `None` for a page without one.
    pub(crate) ask_about: Option<String>,
    /// How wide the body reads at most.
    pub(crate) max_width: f32,
}

/// What Changes says about itself.
pub(crate) const CHANGES_ABOUT: &str =
    "What specialists changed, waiting for you to apply or discard.";

/// What the container shows when the page's panel was removed.
pub(crate) const PANEL_GONE: &str = "This panel is no longer in the workspace.";

/// The frame of `page` in `project`'s workspace.
pub(crate) fn page_frame(page: &Page, project: &Project, workspace: &Workspace) -> PageFrame {
    let built_in = |title: &str, description: &str, max_width: f32| PageFrame {
        title: Some(title.to_string()),
        description: Some(description.to_string()),
        tag: None,
        panel: None,
        ask_about: None,
        max_width,
    };
    match page {
        Page::ProjectStart => PageFrame {
            title: None,
            description: None,
            tag: None,
            panel: None,
            ask_about: Some(project.name.clone()),
            max_width: shell::GRID_WIDTH,
        },
        Page::Changes => built_in("Changes", CHANGES_ABOUT, f32::INFINITY),
        Page::Decisions => built_in("Decisions", decisions::INTRO, shell::READING_WIDTH),
        Page::Panel(id) => match workspace.get(id) {
            Some(view) => PageFrame {
                title: Some(view.spec.title.clone()),
                description: Some(view.spec.description.clone()).filter(|d| !d.is_empty()),
                tag: (!view.spec.accepted).then_some(("proposed", Tone::Warning)),
                panel: Some(id.clone()),
                ask_about: Some(view.spec.title.clone()),
                max_width: shell::GRID_WIDTH,
            },
            None => PageFrame {
                title: Some("Panel".to_string()),
                description: Some(PANEL_GONE.to_string()),
                tag: None,
                panel: None,
                ask_about: None,
                max_width: shell::READING_WIDTH,
            },
        },
    }
}

/// Draw the current page in the container.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let frame = page_frame(&ctx.ui_state.page, ctx.project, &ctx.model.workspace);
    let content = egui::Frame::NONE.fill(p.base);
    egui::CentralPanel::default().frame(content).show(ui, |ui| {
        if let Some(about) = &frame.ask_about {
            let bar = egui::Frame::NONE.fill(p.base).inner_margin(Margin {
                left: space::S24 as i8,
                right: space::S24 as i8,
                top: space::S8 as i8,
                bottom: space::S16 as i8,
            });
            egui::Panel::bottom("polywright-ask-bar")
                .frame(bar)
                .show_separator_line(false)
                .show(ui, |ui| ask_bar(ui, ctx, about, frame.panel.as_deref()));
        }
        let margin = Margin {
            left: space::S32 as i8,
            right: space::S32 as i8,
            top: space::S24 as i8,
            bottom: 0,
        };
        egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
            centered(ui, frame.max_width, |ui| {
                header(ui, ctx, &frame);
                notices::show(ui, &mut ctx.model.notices, ctx.model.worker_stopped);
                body(ui, ctx);
            });
        });
    });
}

/// Lay `add` out no wider than `max_width`, centered in the space there is.
fn centered(ui: &mut Ui, max_width: f32, add: impl FnOnce(&mut Ui)) {
    let width = ui.available_width().min(max_width);
    let margin = ((ui.available_width() - width) / 2.0).max(0.0);
    ui.horizontal_top(|ui| {
        ui.add_space(margin);
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui);
        });
    });
}

/// The header: title and description, a tag and the panel's "…" menu.
fn header(ui: &mut Ui, ctx: &mut Ctx<'_>, frame: &PageFrame) {
    let Some(title) = &frame.title else {
        return;
    };
    let mut actions = |ui: &mut Ui| {
        if let Some(panel) = &frame.panel {
            more_menu(ui, &format!("{title} actions"), |ui| {
                panel_menu(ui, ctx, panel, title);
            });
        }
        if let Some((text, tone)) = frame.tag {
            tag(ui, text, tone);
        }
    };
    page_header(
        ui,
        crate::widgets::Header {
            title,
            subtitle: frame.description.as_deref(),
            actions: Some(&mut actions),
            ..Default::default()
        },
    );
    ui.add_space(space::S16);
}

/// What a generated panel's "…" menu offers.
fn panel_menu(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &str, title: &str) {
    if menu_item(ui, None, "Ask the agent to change this panel", false).clicked() {
        let prompt = format!("Change the {title} panel: ");
        ctx.ui_state.ask_agent(Some(&prompt));
    }
    if menu_item(ui, None, "Remove panel", true).clicked() {
        ctx.outbox.push(Command::RemoveView(panel.to_string()));
    }
}

/// The page itself.
fn body(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let mut out = Out { outbox: ctx.outbox };
    match ctx.ui_state.page.clone() {
        Page::ProjectStart => {
            project_start::show(ui, ctx.project, ctx.model, ctx.ui_state, &mut out)
        }
        Page::Changes => changes::show(ui, &ctx.model.tasks, ctx.ui_state, &mut out),
        Page::Decisions => decisions::show(ui, &ctx.model.ledger),
        Page::Panel(id) => generated::show(
            ui,
            &id,
            &ctx.model.workspace,
            &mut ctx.ui_state.edits,
            &mut out,
        ),
    }
}

/// The ask bar: a single-line card that sends a question about `about`
/// (the panel `panel`, when it is one) into the Project Agent's
/// conversation, and opens the drawer on it.
fn ask_bar(ui: &mut Ui, ctx: &mut Ctx<'_>, about: &str, panel: Option<&str>) {
    let p = colors(ui);
    let key = panel.unwrap_or("").to_string();
    let card = egui::Frame::NONE
        .fill(p.raised)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S8 as i8));
    card.show(ui, |ui| {
        ui.horizontal(|ui| {
            monogram(ui, &initials(about), about, 26.0);
            let mut send = false;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                send |= Button::primary("Ask")
                    .size(Size::Small)
                    .name(format!("Ask about {about}"))
                    .show(ui)
                    .clicked();
                ui.label(Text::MonoSmall.color("Project Agent", p.text_tertiary));
                let draft = ctx.ui_state.asks.entry(key.clone()).or_default();
                let placeholder = format!("Ask the agent about {about}…");
                let field = text_field(ui, draft, &format!("Ask about {about}"), &placeholder);
                send |= field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            });
            if send {
                ask(ctx, &key);
            }
        });
    });
}

/// Send the ask bar's text for `key` to the Project Agent and open the
/// drawer on the conversation.
fn ask(ctx: &mut Ctx<'_>, key: &str) {
    let text = ctx
        .ui_state
        .asks
        .remove(key)
        .unwrap_or_default()
        .trim()
        .to_string();
    if text.is_empty() {
        return;
    }
    ctx.ui_state.ask_agent(None);
    let panel = (!key.is_empty()).then(|| key.to_string());
    match &ctx.model.conversation.id {
        Some(conversation) => ctx.outbox.push(Command::SendMessage {
            conversation: conversation.clone(),
            text,
            panel,
        }),
        None => ctx.ui_state.unsent.push(Unsent { text, panel }),
    }
}
