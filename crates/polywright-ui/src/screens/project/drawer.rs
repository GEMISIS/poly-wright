//! The Project Agent drawer: the conversation and the project's tasks,
//! beside whatever page is open.
//!
//! In a window at least [`shell::DOCK_DRAWER_FROM`] wide the drawer docks
//! on the right ([`docked`]) and is resizable; in a narrower one it floats
//! over the content as a sheet ([`overlay`]) that Escape closes. Either way
//! it slides open and closed over [`motion::DRAWER`], and whether it is
//! open and how wide it is are remembered per project.

pub(crate) mod agents;
pub(crate) mod report;
pub(crate) mod tasks;

use eframe::egui::{
    self, Align, Id, Layout, Margin, Order, Rect, Shadow, Ui, UiBuilder, emath::easing, pos2, vec2,
};
use polywright_core::Command;
use polywright_core::plan::Side;

use super::Ctx;
use crate::icons::Icon;
use crate::model::tasks::Tasks;
use crate::theme::{Text, Tone, colors, motion, shell, space};
use crate::views::messages::agent_name;
use crate::views::{DrawerTab, Out, common, conversation};
use crate::widgets::{
    IconButton, Segment, SegmentNote, link, menu_item, more_menu, segmented, segmented_with,
};

/// What the drawer's close button is called.
pub(crate) const CLOSE: &str = "Close the Project Agent";

/// How far open the drawer is, from 0 to 1, easing out.
fn openness(ui: &Ui, id: Id, open: bool) -> f32 {
    ui.ctx().animate_bool_with_time_and_easing(
        id.with("open"),
        open,
        motion::DRAWER,
        easing::cubic_out,
    )
}

/// The drawer docked on the right, resizable.
pub(crate) fn docked(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let key = ctx.project_key();
    let id = Id::unique(("polywright-drawer", &key));
    let t = openness(ui, id, ctx.ui_state.drawer_open);
    if t == 0.0 {
        return;
    }
    let width = ctx.prefs.project(&key).drawer_width;
    let frame = egui::Frame::NONE
        .fill(p.sidebar)
        .inner_margin(Margin::same(space::S16 as i8));
    if t < 1.0 {
        egui::Panel::right(id.with("sliding"))
            .frame(egui::Frame::NONE.fill(p.sidebar))
            .resizable(false)
            .exact_size(width * t)
            .show(ui, |ui| {
                let full =
                    Rect::from_min_size(ui.max_rect().min, vec2(width, ui.max_rect().height()));
                ui.scope_builder(UiBuilder::new().max_rect(full), |ui| {
                    frame.show(ui, |ui| contents(ui, ctx));
                });
            });
        return;
    }
    let response = egui::Panel::right(id)
        .frame(frame)
        .resizable(true)
        .default_size(width)
        .size_range(shell::DRAWER_MIN..=shell::DRAWER_MAX)
        .show(ui, |ui| contents(ui, ctx));
    ctx.prefs.project(&key).drawer_width = response.response.rect.width().round();
}

/// The drawer floating over the content, for a narrow window: a sheet
/// down the right side of `within`, what the window's frame leaves (under
/// the toolbar and whatever shows with it, above the status bar).
pub(crate) fn overlay(ui: &mut Ui, ctx: &mut Ctx<'_>, within: Rect) {
    let p = colors(ui);
    let key = ctx.project_key();
    let id = Id::unique(("polywright-drawer-sheet", &key));
    // Escape belongs to the permission dialog while it is up.
    let dialog = ctx.ui_state.permission.open;
    if ctx.ui_state.drawer_open && !dialog && ui.input(|input| input.key_pressed(egui::Key::Escape))
    {
        ctx.ui_state.drawer_open = false;
    }
    let t = openness(ui, id, ctx.ui_state.drawer_open);
    if t == 0.0 {
        return;
    }
    let top = within.top();
    let height = within.height();
    let width = ctx
        .prefs
        .project(&key)
        .drawer_width
        .min(within.width() - space::S48)
        .max(0.0);
    let left = within.right() - width * t;
    let shadow = Shadow {
        offset: [-8, 0],
        blur: 28,
        spread: 0,
        color: p.shadow,
    };
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(pos2(left, top))
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(p.sidebar)
                .stroke(egui::Stroke::new(1.0, p.border))
                .shadow(shadow)
                .inner_margin(Margin::same(space::S16 as i8))
                .show(ui, |ui| {
                    let inner = vec2(
                        (width - 2.0 * space::S16).max(0.0),
                        (height - 2.0 * space::S16).max(0.0),
                    );
                    ui.set_min_size(inner);
                    ui.set_max_size(inner);
                    contents(ui, ctx);
                });
        });
}

/// The drawer's header, tabs and the open tab.
fn contents(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    header(ui, ctx);
    ui.add_space(space::S12);
    let note = tasks_note(&ctx.model.tasks);
    let segments = [
        Segment {
            label: CHAT,
            note: None,
        },
        Segment {
            label: TASKS,
            note: note.as_ref().map(TasksNote::segment),
        },
    ];
    let mut tab = match ctx.ui_state.drawer_tab {
        DrawerTab::Chat => 0,
        DrawerTab::Tasks => 1,
    };
    ui.vertical_centered(|ui| {
        segmented_with(ui, &mut tab, &segments, "Drawer tab");
    });
    ctx.ui_state.drawer_tab = if tab == 0 {
        DrawerTab::Chat
    } else {
        DrawerTab::Tasks
    };
    ui.add_space(space::S12);
    full_bleed(ui);
    ui.add_space(space::S4);
    match ctx.ui_state.drawer_tab {
        DrawerTab::Chat => {
            sides(ui, ctx);
            filed(ui, ctx);
            crate::screens::creator::generation::show(ui, ctx);
            let mut out = Out { outbox: ctx.outbox };
            conversation::show(
                ui,
                crate::theme::colors(ui).sidebar,
                ctx.model,
                ctx.ui_state,
                &mut out,
                ctx.wall,
            );
            // The panels its cards show, drawn where the cards left room.
            super::panels::look::fill(ui, ctx);
        }
        DrawerTab::Tasks => tasks::show(ui, ctx),
    }
}

/// The two conversations of a project being planned, by name.
pub(crate) const SIDES: [&str; 2] = ["Project", "Planning"];

/// While the project is planned beside the Project Agent's conversation:
/// which of the two the chat shows, and the way to the other. The
/// interview goes on while the Project Agent's conversation shows.
fn sides(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    if !ctx.model.planning {
        return;
    }
    let shown = usize::from(ctx.model.conversation.kind.is_creator());
    let mut chosen = shown;
    ui.vertical_centered(|ui| {
        segmented(ui, &mut chosen, &SIDES, "Conversation");
    });
    ui.add_space(space::S8);
    if chosen != shown {
        let side = match chosen {
            0 => Side::Project,
            _ => Side::Planning,
        };
        ctx.outbox.push(Command::ShowConversation(side));
    }
}

/// What the card for a filed bug report says.
pub(crate) const FILED: &str = "Bug report filed";

/// What the card for a filed bug report adds.
pub(crate) const FILED_DETAIL: &str = "Thanks. It's on GitHub now, where you can follow it.";

/// The filed card's link to the issue.
pub(crate) const OPEN_ISSUE: &str = "Open on GitHub";

/// The filed card's dismiss button.
pub(crate) const DISMISS_FILED: &str = "Dismiss";

/// A calm card for the bug report just filed, with a link to its issue,
/// until the user dismisses it.
fn filed(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let Some(url) = ctx.model.bug_report.filed.clone() else {
        return;
    };
    let p = colors(ui);
    let mut dismissed = false;
    common::card(ui, &mut |ui| {
        ui.horizontal(|ui| {
            ui.label(Text::Headline.color(FILED, p.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                dismissed = IconButton::new(Icon::Close, DISMISS_FILED)
                    .show(ui)
                    .clicked();
            });
        });
        ui.label(Text::Callout.color(FILED_DETAIL, p.text_secondary));
        ui.add_space(space::S4);
        if link(ui, OPEN_ISSUE).on_hover_text(&url).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(&url));
        }
    });
    if dismissed {
        ctx.model.bug_report.filed = None;
    }
    ui.add_space(space::S12);
}

/// A hairline across the whole drawer, out to its edges past the margins.
fn full_bleed(ui: &mut Ui) {
    let p = colors(ui);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), egui::Sense::hover());
    let x = egui::Rangef::new(rect.left() - space::S16, rect.right() + space::S16);
    ui.ctx().layer_painter(ui.layer_id()).hline(
        x,
        rect.center().y,
        egui::Stroke::new(1.0, p.hairline),
    );
}

/// The title and the project, the conversation's menu, and close.
fn header(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let title = agent_name(ctx.model.conversation.kind);
            ui.label(Text::Headline.color(title, p.text));
            let spent = ctx
                .model
                .conversation
                .id
                .as_ref()
                .map_or_else(polywright_core::spend::CallSpend::default, |id| {
                    ctx.model.tasks.calls.conversation(id)
                });
            let caption = header_caption(&ctx.project.name, &spent);
            ui.label(Text::Caption.color(caption, p.text_tertiary));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if IconButton::new(Icon::Close, CLOSE).show(ui).clicked() {
                ctx.ui_state.drawer_open = false;
            }
            more_menu(ui, "Conversation actions", |ui| {
                let can_restart = ctx.model.conversation.id.is_some();
                ui.add_enabled_ui(can_restart, |ui| {
                    if menu_item(ui, Some(Icon::Plus), "New conversation", false).clicked() {
                        ctx.outbox.push(Command::NewConversation);
                    }
                });
                let showing = ctx.ui_state.chat.show_reasoning;
                let mark = if showing { Icon::Check } else { Icon::Sparkle };
                if menu_item(ui, Some(mark), SHOW_REASONING, false).clicked() {
                    ctx.ui_state.chat.show_reasoning = !showing;
                }
            });
        });
    });
}

/// What the header says under the agent's name: the project, then what
/// the open conversation's turns have cost once any of it was priced, such
/// as `Todo · $0.42`.
pub(crate) fn header_caption(project: &str, spent: &polywright_core::spend::CallSpend) -> String {
    match polywright_core::spend::spend_words(&spent.spend()) {
        Some(cost) => format!("{project} · {cost}"),
        None => project.to_string(),
    }
}

/// The menu item that keeps a turn's reasoning open.
pub(crate) const SHOW_REASONING: &str = "Show reasoning";

/// The Chat tab's label.
pub(crate) const CHAT: &str = "Chat";

/// The Tasks tab's label.
pub(crate) const TASKS: &str = "Tasks";

/// What the Tasks tab notes after its label while tasks are going.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TasksNote {
    /// The words, such as `1 running` or `1 needs you`.
    pub(crate) text: String,
    /// Warning while a task waits for the user; info while tasks run.
    pub(crate) tone: Tone,
    /// Whether its dot breathes: while tasks run, not while one waits.
    pub(crate) pulsing: bool,
}

impl TasksNote {
    /// The note, as the tab's segment draws it.
    fn segment(&self) -> SegmentNote<'_> {
        SegmentNote {
            text: &self.text,
            tone: self.tone,
            pulsing: self.pulsing,
        }
    }
}

/// What the Tasks tab notes: how many tasks wait for the user, in the
/// warning tone, when any do; otherwise how many are running, with a quiet
/// pulsing dot; nothing while every task has ended.
pub(crate) fn tasks_note(tasks: &Tasks) -> Option<TasksNote> {
    let (mut waiting, mut running) = (0, 0);
    for record in &tasks.records {
        match tasks::group(record, tasks) {
            0 => waiting += 1,
            1 => running += 1,
            _ => {}
        }
    }
    if waiting > 0 {
        let verb = if waiting == 1 { "needs" } else { "need" };
        return Some(TasksNote {
            text: format!("{waiting} {verb} you"),
            tone: Tone::Warning,
            pulsing: false,
        });
    }
    (running > 0).then(|| TasksNote {
        text: format!("{running} running"),
        tone: Tone::Info,
        pulsing: true,
    })
}
