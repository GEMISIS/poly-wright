//! The panel container: every page the nav opens is shown in it, built-in
//! or generated, so they all share one frame.
//!
//! ```text
//! ┌ header: title, description     [Updated just now] [proposed] [⋯] ┐
//! │ notices                                                          │
//! │ body (scrolls; centered to its reading width)                    │
//! └ ask bar: [RO] Ask the agent about Roadmap…   Project Agent  [Ask] ┘
//! ```
//!
//! [`show`] draws the frame for the current page; [`page_frame`] says what
//! a page's header holds and whether it has an ask bar; the ask bar sends
//! what is typed into the Project Agent's conversation and opens the
//! drawer on it. When agent work changes a panel's content, its header
//! says "Updated just now" for [`UPDATED_SECS`], fading at the end.

use eframe::egui::{self, Align, Id, Layout, Margin, Stroke, Ui};
use polywright_core::worker::PipePanel;
use polywright_core::{Command, Project};

use super::{Ctx, nav};
use crate::icons::Icon;
use crate::model::workspace::Workspace;
use crate::theme::{Text, Tone, colors, radius, shell, space};
use crate::views::diagram::DiagramAction;
use crate::views::{
    Out, Page, Unsent, agents, decisions, editor, generated, history, notices, panel_frame,
    project_start,
};
use crate::widgets::indicator::initials;
use crate::widgets::{
    Button, IconButton, Size, TextArea, menu_item, monogram, more_menu, page_header, tag,
};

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
    /// Why the panel's web views are web views, for its "Web panel" tag:
    /// empty when it has none.
    pub(crate) web_notes: Vec<String>,
}

/// What History says about itself.
pub(crate) const HISTORY_ABOUT: &str =
    "What tasks changed in your project, newest first. Undo any of it.";

/// What the container shows when the page's panel was removed.
pub(crate) const PANEL_GONE: &str = "This panel is no longer in the workspace.";

/// What the header says after agent work changed the panel.
pub(crate) const UPDATED: &str = "Updated just now";

/// How long the header says so, in seconds; it fades over the last two.
pub(crate) const UPDATED_SECS: f64 = 8.0;

/// How a file page's ask bar draft is kept apart from the panels': its
/// key starts with this, which no panel id can.
const FILE_KEY: &str = "file:";

/// The frame of `page` in `project`'s workspace.
pub(crate) fn page_frame(page: &Page, project: &Project, workspace: &Workspace) -> PageFrame {
    let built_in = |title: &str, description: &str, max_width: f32| PageFrame {
        title: Some(title.to_string()),
        description: Some(description.to_string()),
        tag: None,
        panel: None,
        ask_about: None,
        max_width,
        web_notes: Vec::new(),
    };
    match page {
        Page::ProjectStart => PageFrame {
            title: None,
            description: None,
            tag: None,
            panel: None,
            ask_about: Some(project.name.clone()),
            max_width: shell::GRID_WIDTH,
            web_notes: Vec::new(),
        },
        Page::History => built_in("History", HISTORY_ABOUT, f32::INFINITY),
        Page::Decisions => built_in("Decisions", decisions::INTRO, shell::READING_WIDTH),
        Page::Agents => built_in("Agents", agents::INTRO, shell::READING_WIDTH),
        Page::File(path) => PageFrame {
            title: Some(editor::file_name(path).to_owned()),
            description: Some(path.clone()),
            tag: None,
            panel: None,
            ask_about: Some(editor::file_name(path).to_owned()),
            max_width: f32::INFINITY,
            web_notes: Vec::new(),
        },
        Page::Panel(id) => match workspace.get(id) {
            Some(view) => PageFrame {
                title: Some(view.spec.title.clone()),
                description: Some(view.spec.description.clone()).filter(|d| !d.is_empty()),
                tag: (!view.spec.accepted).then_some(("proposed", Tone::Warning)),
                panel: Some(id.clone()),
                ask_about: Some(view.spec.title.clone()),
                max_width: shell::GRID_WIDTH,
                web_notes: view
                    .drawn
                    .as_ref()
                    .map(|drawn| generated::web::notes(&drawn.tree))
                    .unwrap_or_default(),
            },
            None if workspace.loading => PageFrame {
                title: None,
                description: None,
                tag: None,
                panel: None,
                ask_about: None,
                max_width: shell::GRID_WIDTH,
                web_notes: Vec::new(),
            },
            None => PageFrame {
                title: Some("Panel".to_string()),
                description: Some(PANEL_GONE.to_string()),
                tag: None,
                panel: None,
                ask_about: None,
                max_width: shell::READING_WIDTH,
                web_notes: Vec::new(),
            },
        },
    }
}

/// The frame of the pipeui panel `panel`: its title and description, a
/// `proposed` tag until it is accepted, its "…" menu and ask bar.
pub(crate) fn pipe_frame(panel: &PipePanel) -> PageFrame {
    PageFrame {
        title: Some(panel.title.clone()),
        description: Some(panel.description.clone()).filter(|d| !d.is_empty()),
        tag: (!panel.accepted).then_some(("proposed", Tone::Warning)),
        panel: Some(panel.id.clone()),
        ask_about: Some(panel.title.clone()),
        max_width: shell::GRID_WIDTH,
        web_notes: Vec::new(),
    }
}

/// The pipeui panel the current page shows, if it shows one.
fn pipe_panel(ctx: &Ctx<'_>) -> Option<PipePanel> {
    match &ctx.ui_state.page {
        Page::Panel(id) => ctx.model.pipes.get(id).cloned(),
        _ => None,
    }
}

/// How visible the "Updated just now" tag is `age` seconds after the user
/// saw the change: whole at first, fading out over the last two seconds,
/// then gone.
pub(crate) fn updated_opacity(age: f64) -> f32 {
    ((UPDATED_SECS - age) / 2.0).clamp(0.0, 1.0) as f32
}

/// Draw the current page in the container.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let frame = match pipe_panel(ctx) {
        Some(panel) => pipe_frame(&panel),
        None => page_frame(&ctx.ui_state.page, ctx.project, &ctx.model.workspace),
    };
    if let Page::Panel(id) = &ctx.ui_state.page {
        // Seen: new no more.
        ctx.model.workspace.fresh.remove(id);
        if ctx.model.workspace.changed.remove(id) {
            ui.data_mut(|data| data.insert_temp(updated_key(id), ctx.now));
        }
    }
    let content = egui::Frame::NONE.fill(p.base);
    egui::CentralPanel::default().frame(content).show(ui, |ui| {
        if let Some(about) = &frame.ask_about {
            let bar = egui::Frame::NONE.fill(p.base).inner_margin(Margin {
                left: space::S32 as i8,
                right: space::S32 as i8,
                top: space::S12 as i8,
                bottom: space::S16 as i8,
            });
            egui::Panel::bottom("polywright-ask-bar")
                .frame(bar)
                .show_separator_line(false)
                .show(ui, |ui| {
                    centered(ui, frame.max_width, |ui| {
                        ask_bar(ui, ctx, about, frame.panel.as_deref());
                    });
                });
        }
        let margin = Margin {
            left: space::S32 as i8,
            right: space::S32 as i8,
            top: space::S24 as i8,
            bottom: 0,
        };
        let area = ui.available_rect_before_wrap();
        egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
            centered(ui, frame.max_width, |ui| {
                header(ui, ctx, &frame);
                notices::show(ui, &mut ctx.model.notices, ctx.model.worker_stopped);
                body(ui, ctx);
            });
        });
        let file = matches!(ctx.ui_state.page, Page::File(_));
        if frame.ask_about.is_some() && !file {
            fade(ui, area);
        }
    });
    panel_frame::move_dialog(ui, ctx.ui_state, ctx.outbox);
}

/// Fade the bottom of `area` into the page, so content scrolling under
/// the ask bar softens away instead of being cut off.
fn fade(ui: &Ui, area: egui::Rect) {
    let base = colors(ui).base;
    let rect = egui::Rect::from_x_y_ranges(area.x_range(), (area.bottom() - FADE)..=area.bottom());
    let mut mesh = egui::Mesh::default();
    let clear = egui::Color32::TRANSPARENT;
    mesh.colored_vertex(rect.left_top(), clear);
    mesh.colored_vertex(rect.right_top(), clear);
    mesh.colored_vertex(rect.right_bottom(), base);
    mesh.colored_vertex(rect.left_bottom(), base);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
}

/// How tall the fade above the ask bar is.
const FADE: f32 = 24.0;

/// Where the time the user saw a panel's new content is kept.
fn updated_key(panel: &str) -> Id {
    Id::unique(("polywright-updated", panel))
}

/// Lay `add` out no wider than `max_width`, centered in the space there
/// is, and as tall as the space there is.
fn centered(ui: &mut Ui, max_width: f32, add: impl FnOnce(&mut Ui)) {
    let width = ui.available_width().min(max_width);
    let margin = ((ui.available_width() - width) / 2.0).max(0.0);
    let mut rect = ui.available_rect_before_wrap();
    rect.min.x += margin;
    rect.set_width(width);
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
        add,
    );
}

/// The header: title and description, the updated and proposed tags, and
/// the panel's "…" menu.
fn header(ui: &mut Ui, ctx: &mut Ctx<'_>, frame: &PageFrame) {
    let Some(title) = &frame.title else {
        return;
    };
    let now = ctx.now;
    let updated_by = frame
        .panel
        .as_ref()
        .and_then(|panel| ctx.model.workspace.updated_by.get(panel).cloned());
    let mut actions = |ui: &mut Ui| {
        if let Some(panel) = &frame.panel {
            let confirm = Id::unique(("polywright-remove-from-header", panel));
            let menu = more_menu(ui, &format!("{title} actions"), |ui| {
                panel_menu(ui, ctx, panel, title, confirm);
            });
            nav::confirm_removal(ui, &menu, confirm, panel, title, ctx.outbox);
        }
        if let Page::File(path) = ctx.ui_state.page.clone() {
            editor::header_actions(ui, ctx, &path);
        }
        if let Some((text, tone)) = frame.tag {
            tag(ui, text, tone);
        }
        if !frame.web_notes.is_empty() {
            web_tag(ui, &frame.web_notes);
        }
        if let Some(panel) = &frame.panel {
            updated_tag(ui, panel, updated_by.as_ref(), now);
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
    ui.add_space(space::S20);
}

/// What the tag on a panel with web views says.
pub(crate) const WEB_PANEL: &str = "Web panel";

/// The quiet "Web panel" tag, and an info button whose popover says why
/// each web view is one: the agent's note, which asks for a native
/// component.
fn web_tag(ui: &mut Ui, notes: &[String]) {
    let info = IconButton::new(Icon::Info, "Why this is a web panel")
        .size(Size::Small)
        .show(ui);
    egui::Popup::menu(&info).width(300.0).show(|ui| {
        let p = colors(ui);
        ui.label(Text::BodyStrong.color("Why this is a web panel", p.text));
        ui.add_space(space::S4);
        for note in notes {
            ui.add(egui::Label::new(Text::Callout.color(note, p.text_secondary)).wrap());
        }
        ui.add_space(space::S4);
        let later = "Until PolyWright draws this natively, it shows as a web page.";
        ui.add(egui::Label::new(Text::Caption.color(later, p.text_tertiary)).wrap());
    });
    tag(ui, WEB_PANEL, Tone::Secondary);
}

/// The fading "Updated just now" tag, while the change is fresh, or
/// "Updated by “Add auth”" while a preview that task's end returned to
/// the panel's own version is.
fn updated_tag(ui: &mut Ui, panel: &str, by: Option<&(String, f64)>, now: f64) {
    let seen = ui.data(|data| data.get_temp::<f64>(updated_key(panel)));
    let (text, at) = match (by, seen) {
        (Some((title, at)), _) if updated_opacity(now - at) > 0.0 => {
            (editor::updated_by(title), *at)
        }
        (_, Some(seen)) => (UPDATED.to_string(), seen),
        _ => return,
    };
    let opacity = updated_opacity(now - at);
    if opacity <= 0.0 {
        return;
    }
    ui.scope(|ui| {
        ui.multiply_opacity(opacity);
        tag(ui, &text, Tone::Secondary);
    });
    ui.ctx()
        .request_repaint_after_secs(crate::widgets::indicator::FRAME_SECS);
}

/// What a generated panel's "…" menu offers: rename it in the nav, move
/// it, ask the Project Agent to change it, or remove it.
fn panel_menu(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &str, title: &str, confirm: Id) {
    ui.set_max_width(nav::MENU_WIDTH + 40.0);
    let workspace = &ctx.model.workspace;
    let index = workspace
        .views
        .iter()
        .position(|view| view.spec.id == panel)
        .unwrap_or_default();
    let count = workspace.views.len();
    if menu_item(ui, None, "Ask the agent to change this panel", false).clicked() {
        let prompt = format!("Change the {title} panel: ");
        ctx.ui_state.ask_agent(Some(&prompt));
    }
    if menu_item(ui, None, "Rename…", false).clicked() {
        ctx.ui_state.renaming = Some(nav::Renaming::of(panel, title));
    }
    let workspace = &ctx.model.workspace;
    panel_frame::storage_item(ui, workspace, panel, title, ctx.ui_state, ctx.outbox);
    ui.add_enabled_ui(index > 0, |ui| {
        if menu_item(ui, None, "Move up", false).clicked() {
            ctx.outbox.push(Command::MoveView {
                view: panel.to_string(),
                index: index - 1,
            });
        }
    });
    ui.add_enabled_ui(index + 1 < count, |ui| {
        if menu_item(ui, None, "Move down", false).clicked() {
            ctx.outbox.push(Command::MoveView {
                view: panel.to_string(),
                index: index + 1,
            });
        }
    });
    if menu_item(ui, None, "Remove panel", true).clicked() {
        nav::ask_removal(ui, confirm);
    }
}

/// The page itself.
fn body(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let mut out = Out { outbox: ctx.outbox };
    match ctx.ui_state.page.clone() {
        Page::ProjectStart => {
            project_start::show(ui, ctx.project, ctx.model, ctx.ui_state, &mut out, ctx.wall)
        }
        Page::History => history::show(ui, &ctx.model.tasks, ctx.ui_state, &mut out, ctx.wall),
        Page::Decisions => decisions::show(ui, &ctx.model.ledger, ctx.ui_state, ctx.wall),
        Page::Agents => agents::show(ui, &ctx.model.agents, ctx.ui_state, &mut out),
        Page::Panel(id) => {
            match ctx.model.pipes.get(&id).cloned() {
                Some(panel) => super::pipe::scrolled(ui, ctx, &panel),
                None => generated::show(ui, &id, &ctx.model.workspace, ctx.ui_state, &mut out),
            }
            diagram_requests(ctx, &id);
        }
        Page::File(path) => editor::show(ui, ctx, &path),
    }
}

/// Carry out what the user asked of panel `panel`'s diagrams: open a
/// project file in the editor, show another panel, or ask the Project
/// Agent as the ask bar does.
fn diagram_requests(ctx: &mut Ctx<'_>, panel: &str) {
    for request in std::mem::take(&mut ctx.ui_state.diagram_requests) {
        match request {
            DiagramAction::OpenFile(path) => ctx.ui_state.open_file(&path),
            DiagramAction::OpenPanel(id) => ctx.ui_state.page = Page::Panel(id),
            DiagramAction::Ask(text) => {
                ctx.ui_state.asks.insert(panel.to_string(), text);
                ask(ctx, panel);
            }
        }
    }
}

/// The ask bar: a single-line card that sends a question about `about`
/// (the panel `panel`, when it is one) into the Project Agent's
/// conversation, and opens the drawer on it.
fn ask_bar(ui: &mut Ui, ctx: &mut Ctx<'_>, about: &str, panel: Option<&str>) {
    let p = colors(ui);
    let key = match (&ctx.ui_state.page, panel) {
        (Page::File(path), _) => format!("{FILE_KEY}{path}"),
        (_, panel) => panel.unwrap_or("").to_string(),
    };
    // A file's ask bar names what it asks about: the selection, if any.
    let subject = match &ctx.ui_state.page {
        Page::File(path) => editor::context(ctx, path).label(),
        _ => about.to_string(),
    };
    let placeholder = format!("Ask the agent about {subject}…");
    let mut card = egui::Frame::NONE
        .fill(p.raised)
        .corner_radius(radius::CARD)
        .inner_margin(Margin {
            left: space::S8 as i8,
            right: space::S8 as i8,
            top: space::S8 as i8,
            bottom: space::S8 as i8,
        })
        .begin(ui);
    let mut send = false;
    let field = card
        .content_ui
        .horizontal(|ui| {
            monogram(ui, &initials(about), about, 28.0);
            ui.add_space(space::S4);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                send |= Button::primary("Ask")
                    .size(Size::Small)
                    .name(format!("Ask about {about}"))
                    .show(ui)
                    .clicked();
                ui.add_space(space::S4);
                ui.label(Text::MonoSmall.color("Project Agent", p.text_tertiary));
                ui.add_space(space::S8);
                let draft = ctx.ui_state.asks.entry(key.clone()).or_default();
                let name = format!("Question about {about}");
                let out = ui
                    .with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.add_space(4.0);
                        TextArea::new(draft, &name)
                            .placeholder(&placeholder)
                            .rows(1, 4)
                            .submit_on_enter()
                            .frameless()
                            .show(ui)
                    })
                    .inner;
                send |= out.submitted;
                out.response
            })
            .inner
        })
        .inner;
    let border = if field.has_focus() {
        p.accent
    } else if field.hovered() {
        p.border_strong
    } else {
        p.border
    };
    card.frame.stroke = Stroke::new(1.0, border);
    card.end(ui);
    if send {
        ask(ctx, &key);
    }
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
    if let Some(path) = key.strip_prefix(FILE_KEY) {
        let file = editor::context(ctx, path);
        return editor::send(ctx, text, file);
    }
    ctx.ui_state.ask_agent(None);
    let panel = (!key.is_empty()).then(|| key.to_string());
    match &ctx.model.conversation.id {
        Some(conversation) => ctx.outbox.push(Command::SendMessage {
            conversation: conversation.clone(),
            text,
            panel,
        }),
        None => ctx.ui_state.unsent.push(Unsent {
            text,
            panel,
            file: None,
        }),
    }
}
