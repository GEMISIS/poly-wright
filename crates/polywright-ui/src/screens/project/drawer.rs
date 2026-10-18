//! The Project Agent drawer: the conversation and the project's tasks,
//! beside whatever page is open.
//!
//! In a window at least [`shell::DOCK_DRAWER_FROM`] wide the drawer docks
//! on the right ([`docked`]) and is resizable; in a narrower one it floats
//! over the content as a sheet ([`overlay`]) that Escape closes. Either way
//! it slides open and closed over [`motion::DRAWER`], and whether it is
//! open and how wide it is are remembered per project.

use eframe::egui::{
    self, Align, Id, Layout, Margin, Order, Rect, Shadow, Ui, UiBuilder, emath::easing,
    pos2, vec2,
};
use polywright_core::Command;

use super::Ctx;
use crate::icons::Icon;
use crate::theme::{Text, colors, motion, shell, space};
use crate::views::common::{status_text, status_tone};
use crate::views::{DrawerTab, Out, conversation};
use crate::widgets::{
    IconButton, NavItem, empty_state, menu_item, more_menu, nav_row, segmented,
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
                let full = Rect::from_min_size(ui.max_rect().min, vec2(width, ui.max_rect().height()));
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

/// The drawer floating over the content, for a narrow window.
pub(crate) fn overlay(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let key = ctx.project_key();
    let id = Id::unique(("polywright-drawer-sheet", &key));
    if ctx.ui_state.drawer_open && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        ctx.ui_state.drawer_open = false;
    }
    let t = openness(ui, id, ctx.ui_state.drawer_open);
    if t == 0.0 {
        return;
    }
    let screen = ui.ctx().content_rect();
    let top = screen.top() + shell::TOOLBAR;
    let height = screen.height() - shell::TOOLBAR - shell::STATUS_BAR;
    let width = ctx
        .prefs
        .project(&key)
        .drawer_width
        .min(screen.width() - space::S48);
    let left = screen.right() - width * t;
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
                    let inner = vec2(width - 2.0 * space::S16, height - 2.0 * space::S16);
                    ui.set_min_size(inner);
                    ui.set_max_size(inner);
                    contents(ui, ctx);
                });
        });
}

/// The drawer's header, tabs and the open tab.
fn contents(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let title = if ctx.model.conversation.creator {
                "Project Creator"
            } else {
                "Project Agent"
            };
            ui.label(Text::Headline.color(title, p.text));
            ui.label(Text::Mono.color(&ctx.project.name, p.text_tertiary));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if IconButton::new(Icon::Close, CLOSE).show(ui).clicked() {
                ctx.ui_state.drawer_open = false;
            }
            more_menu(ui, "Conversation actions", |ui| {
                let can_restart = ctx.model.conversation.id.is_some();
                ui.add_enabled_ui(can_restart, |ui| {
                    if menu_item(ui, None, "New conversation", false).clicked() {
                        ctx.outbox.push(Command::NewConversation);
                    }
                });
            });
        });
    });
    ui.add_space(space::S12);
    let tasks = ctx.model.tasks.records.len();
    let tasks_label = if tasks > 0 {
        format!("Tasks {tasks}")
    } else {
        "Tasks".to_string()
    };
    let mut tab = match ctx.ui_state.drawer_tab {
        DrawerTab::Chat => 0,
        DrawerTab::Tasks => 1,
    };
    let full = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(full, 30.0),
        Layout::centered_and_justified(egui::Direction::LeftToRight),
        |ui| {
            segmented(ui, &mut tab, &["Chat", &tasks_label], "Drawer tab");
        },
    );
    ctx.ui_state.drawer_tab = if tab == 0 {
        DrawerTab::Chat
    } else {
        DrawerTab::Tasks
    };
    ui.add_space(space::S12);
    match ctx.ui_state.drawer_tab {
        DrawerTab::Chat => {
            let mut out = Out {
                outbox: ctx.outbox,
            };
            conversation::show(ui, ctx.model, ctx.ui_state, &mut out, ctx.wall);
        }
        DrawerTab::Tasks => tasks_tab(ui, ctx),
    }
}

/// The project's tasks, newest first; choosing one shows its changes.
fn tasks_tab(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    if ctx.model.tasks.records.is_empty() {
        empty_state(
            ui,
            Icon::Tasks,
            "No tasks yet",
            "When the Project Agent hands work to a specialist, it shows up here.",
            None,
        );
        return;
    }
    let p = colors(ui);
    let mut records: Vec<_> = ctx.model.tasks.records.iter().collect();
    records.sort_by_key(|record| std::cmp::Reverse(record.created_at));
    let mut chosen = None;
    egui::ScrollArea::vertical()
        .id_salt("polywright-drawer-tasks")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for record in records {
                let status = status_text(&record.status);
                let item = NavItem {
                    label: &record.title,
                    badge: Some(&record.specialist),
                    ..NavItem::default()
                };
                if nav_row(ui, item).clicked() {
                    chosen = Some(record.id.clone());
                }
                let color = p.tone(status_tone(&record.status));
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(Text::Caption.color(status, color));
                });
                ui.add_space(space::S4);
            }
        });
    if let Some(task) = chosen {
        ctx.ui_state.open_changes(&task, ctx.outbox);
    }
}
