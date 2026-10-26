//! The nav: the project's own panels, then its tools.
//!
//! "NORTHSTAR PANELS" (the project's name), Project start, the panels in
//! workspace order (then any pipeui panel the workspace has not listed
//! yet), and "New panel"; then a quieter group with
//! History, Decisions and Agents, each with its count. Settings is not here: it is
//! a dialog the menu bar opens. The nav is resizable, and its width is
//! remembered.
//!
//! Under them, the project's files ([`super::files`]): a section of its
//! own, the two sharing the nav's height across a divider the user drags,
//! or folded down to its header. Both are remembered.
//!
//! ```text
//! ┌ nav ───────────────┐
//! │ NORTHSTAR PANELS   │  pages and panels, scrolling
//! │ …                  │
//! ├──── drag ──────────┤
//! │ ▾ FILES      ⌕  +  │  the file browser, scrolling
//! │ …                  │
//! └────────────────────┘
//! ```
//!
//! A panel's row shows its state (proposed, being saved, updated since the
//! user last looked, failed), and its context menu renames it in place,
//! moves it, or removes it after a confirmation. Rows can be dragged to
//! reorder them too.

use eframe::egui::{
    self, Id, LayerId, Margin, Order, Pos2, Rect, Response, Sense, Stroke, Ui, UiBuilder, pos2,
    vec2,
};
use polywright_core::Command;
use polywright_core::task::TaskDisposition;

use super::Ctx;
use crate::icons::Icon;
use crate::model::workspace::{GeneratedView, Workspace};
use crate::theme::{Text, colors, control, radius, shell, space};
use crate::views::Page;
use crate::widgets::{
    Confirm, FILE_ROW, NavItem, NavState, SECTION_HEADER, confirm_popover, context_menu, divider,
    menu_item, nav_row, section_label, splitter, submenu, text_field,
};

/// What the divider between the pages and the files is called.
pub(crate) const RESIZE_FILES: &str = "Resize Files";

/// The least room the pages keep above the files.
const PAGES_MIN: f32 = 120.0;

/// The space either side of the divider.
const SPLIT_GAP: f32 = 6.0;

/// How wide a panel's menus are.
pub(crate) const MENU_WIDTH: f32 = 220.0;

/// What "New panel" puts in the composer, for the user to finish: the
/// Project Agent has the panel designer build it, or proposes a small one
/// itself.
pub(crate) const NEW_PANEL_PROMPT: &str = "Make a panel that ";

/// A panel being renamed in place: which, and the name being written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Renaming {
    /// The panel's view id.
    pub(crate) view: String,
    /// The name as typed so far.
    pub(crate) draft: String,
    /// Whether the field has been given the keyboard yet.
    pub(crate) focused: bool,
}

impl Renaming {
    /// Start renaming `view`, whose name is `title`.
    pub(crate) fn of(view: &str, title: &str) -> Self {
        Self {
            view: view.to_string(),
            draft: title.to_string(),
            focused: false,
        }
    }
}

/// What a panel row being dragged carries: its place in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Dragged(pub(crate) usize);

/// The nav state of a generated panel, most urgent first: failed when its
/// file is broken or it does not compile (`failed`), a spinner while a
/// change to it is being saved, proposed until kept, new until the user
/// first looks at it, and updated while its new content is unseen.
pub(crate) fn panel_state(
    view: &GeneratedView,
    workspace: &Workspace,
    failed: bool,
    selected: bool,
) -> NavState {
    let id = &view.spec.id;
    if failed || view.broken() {
        NavState::Failed
    } else if workspace.pending.contains(id) {
        NavState::Generating
    } else if !view.spec.accepted {
        NavState::Proposed
    } else if !selected && workspace.fresh.contains(id) {
        NavState::New
    } else if !selected && workspace.changed.contains(id) {
        NavState::Updated
    } else {
        NavState::Idle
    }
}

/// How many tasks have a file waiting for the user to decide how it lands.
pub(crate) fn needing_you(ctx: &Ctx<'_>) -> usize {
    ctx.model
        .tasks
        .records
        .iter()
        .filter(|record| record.disposition == TaskDisposition::NeedsYou)
        .count()
}

/// Where a row dragged from `from` lands when dropped on the row at `on`,
/// in its upper half when `above`: the index to move it to once it has
/// left its old place, or `None` when it would not move.
pub(crate) fn drop_index(from: usize, on: usize, above: bool) -> Option<usize> {
    let before = if above { on } else { on + 1 };
    let to = if before > from { before - 1 } else { before };
    (to != from).then_some(to)
}

/// How the removal of a panel called `title` is confirmed.
pub(crate) fn remove_confirm(title: &str) -> (String, Confirm<'static>) {
    (
        format!("Remove “{title}”?"),
        Confirm {
            title: "",
            body: REMOVE_NOTE,
            confirm: "Remove panel",
            destructive: true,
        },
    )
}

/// What removing a panel does, as its confirmation says.
pub(crate) const REMOVE_NOTE: &str =
    "It leaves your workspace. You can ask the Project Agent to make it again.";

/// Ask, next to `anchor`, whether to remove the panel `view` called
/// `title`, while the confirmation kept under `key` is open; send the
/// removal once the user agrees.
pub(crate) fn confirm_removal(
    ui: &Ui,
    anchor: &Response,
    key: Id,
    view: &str,
    title: &str,
    outbox: &mut Vec<Command>,
) {
    let mut open = ui.data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
    if !open {
        return;
    }
    let (question, confirm) = remove_confirm(title);
    let confirm = Confirm {
        title: &question,
        ..confirm
    };
    if confirm_popover(anchor, &mut open, confirm) == Some(true) {
        outbox.push(Command::RemoveView(view.to_string()));
    }
    ui.data_mut(|data| data.insert_temp(key, open));
}

/// Open the removal confirmation kept under `key`.
pub(crate) fn ask_removal(ui: &Ui, key: Id) {
    ui.data_mut(|data| data.insert_temp(key, true));
}

/// Draw the nav.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.sidebar)
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S16 as i8));
    let compact = ctx.ui_state.nav_compact;
    let response = egui::Panel::left("polywright-nav")
        .frame(frame)
        .resizable(!compact)
        .default_size(if compact { 68.0 } else { ctx.prefs.nav_width })
        .size_range(if compact {
            68.0..=68.0
        } else {
            shell::NAV_MIN..=shell::NAV_MAX
        })
        .show(ui, |ui| contents(ui, ctx));
    if !compact {
        ctx.prefs.nav_width = response.response.rect.width().round();
    }
}

/// The nav's two sections, the pages over the files, sharing its height.
fn contents(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    if ctx.ui_state.nav_compact {
        compact_pages(ui, ctx);
        return;
    }
    let full = ui.available_rect_before_wrap();
    let files = files_height(full.height(), ctx.prefs.files);
    let split = full.bottom() - files - SPLIT_GAP;
    let top = Rect::from_min_max(full.min, pos2(full.right(), split - SPLIT_GAP));
    let bottom = Rect::from_min_max(pos2(full.left(), split + SPLIT_GAP), full.max);
    ui.scope_builder(UiBuilder::new().max_rect(top), |ui| pages(ui, ctx));
    ui.scope_builder(UiBuilder::new().max_rect(bottom), |ui| {
        super::files::show(ui, ctx);
    });
    let line = Rect::from_min_max(
        pos2(full.left(), split - SPLIT_GAP),
        pos2(full.right(), split + SPLIT_GAP),
    );
    let id = Id::unique("polywright-nav-files-split");
    match ctx.prefs.files.folded {
        true => {
            let hairline = Stroke::new(1.0, colors(ui).hairline);
            ui.painter()
                .hline(line.x_range(), split.round() + 0.5, hairline);
        }
        false => {
            let divider = splitter(ui, line, id, RESIZE_FILES);
            if divider.dragged()
                && let Some(pointer) = divider.interact_pointer_pos()
            {
                let share = (full.bottom() - pointer.y - SPLIT_GAP) / full.height();
                ctx.prefs.files.share = share.clamp(shell::FILES_SHARE_MIN, shell::FILES_SHARE_MAX);
            }
        }
    }
    ui.advance_cursor_after_rect(full);
}

/// The navigation's icon rail. Each symbol keeps its full name in a tooltip.
fn compact_pages(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    ui.spacing_mut().item_spacing.y = 3.0;
    let entries = [
        (Page::ProjectStart, Icon::Home),
        (Page::History, Icon::Diff),
        (Page::Decisions, Icon::Book),
        (Page::Agents, Icon::Sparkle),
    ];
    for (page, icon) in entries {
        let item = NavItem {
            label: "",
            selected: *ctx.ui_state.page.in_nav() == page,
            icon: Some(icon),
            ..NavItem::default()
        };
        if nav_row(ui, item).on_hover_text(page.label()).clicked() {
            ctx.ui_state.page = page;
        }
    }
    for view in &ctx.model.workspace.views {
        let page = Page::Panel(view.spec.id.clone());
        let item = NavItem {
            label: "",
            selected: ctx.ui_state.page == page,
            icon: Some(panel_icon(ctx, &view.spec.id)),
            ..NavItem::default()
        };
        if nav_row(ui, item).on_hover_text(&view.spec.title).clicked() {
            ctx.ui_state.page = page;
        }
    }
    for panel in &ctx.model.pipes.panels {
        if ctx.model.workspace.get(&panel.id).is_some() {
            continue;
        }
        let page = Page::Panel(panel.id.clone());
        let item = NavItem {
            label: "",
            selected: ctx.ui_state.page == page,
            icon: Some(Icon::Panel),
            ..NavItem::default()
        };
        if nav_row(ui, item).on_hover_text(&panel.title).clicked() {
            ctx.ui_state.page = page;
        }
    }
    let add = NavItem {
        label: "",
        icon: Some(Icon::Plus),
        subtle: true,
        ..NavItem::default()
    };
    if nav_row(ui, add).on_hover_text("New panel").clicked() {
        ctx.ui_state.ask_agent(Some(NEW_PANEL_PROMPT));
    }
}

/// How tall the files are in a nav `height` tall: their share of it,
/// keeping room for a few rows and for the pages above; just their header
/// while folded.
pub(crate) fn files_height(height: f32, files: crate::prefs::FilesPrefs) -> f32 {
    if files.folded {
        return SECTION_HEADER;
    }
    let least = SECTION_HEADER + 3.0 * FILE_ROW;
    let most = (height - PAGES_MIN - 2.0 * SPLIT_GAP).max(least);
    (height * files.share).clamp(least, most)
}

/// The project's pages and panels, scrolling in their room.
fn pages(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let label = format!("{} panels", ctx.project.name);
    egui::ScrollArea::vertical()
        .id_salt("polywright-nav-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(space::S4);
            section_label(ui, &label);
            ui.add_space(space::S8);
            page_row(ui, ctx, Page::ProjectStart, Icon::Home, None);
            let count = ctx.model.workspace.views.len();
            for index in 0..count {
                panel_row(ui, ctx, index, count);
            }
            for index in 0..ctx.model.pipes.panels.len() {
                let id = &ctx.model.pipes.panels[index].id;
                if ctx.model.workspace.get(id).is_none() {
                    pipe_row(ui, ctx, index);
                }
            }
            let new_panel = NavItem {
                label: "New panel",
                icon: Some(Icon::Plus),
                subtle: true,
                ..NavItem::default()
            };
            if nav_row(ui, new_panel).clicked() {
                ctx.ui_state.ask_agent(Some(NEW_PANEL_PROMPT));
            }
            ui.add_space(space::S12);
            divider(ui);
            ui.add_space(space::S12);
            let waiting = needing_you(ctx);
            let waiting = (waiting > 0).then(|| waiting.to_string());
            page_row(ui, ctx, Page::History, Icon::Diff, waiting.as_deref());
            let decisions = ctx.model.ledger.records.len();
            let counted = decisions > 0 && ctx.prefs.detail().every_badge();
            let decisions = counted.then(|| decisions.to_string());
            page_row(ui, ctx, Page::Decisions, Icon::Book, decisions.as_deref());
            let agents = ctx
                .model
                .agents
                .list
                .as_ref()
                .map(|list| list.len().to_string());
            page_row(ui, ctx, Page::Agents, Icon::Sparkle, agents.as_deref());
            crate::views::editor::nav_group(ui, ctx);
        });
}

/// A row for a built-in page.
fn page_row(ui: &mut Ui, ctx: &mut Ctx<'_>, page: Page, icon: Icon, badge: Option<&str>) {
    let item = NavItem {
        label: page.label(),
        badge,
        selected: *ctx.ui_state.page.in_nav() == page,
        icon: Some(icon),
        ..NavItem::default()
    };
    if nav_row(ui, item).clicked() {
        match page {
            // The Agents page reads the list fresh each time it opens, and
            // History what has landed.
            Page::Agents => ctx.outbox.push(Command::LoadAgents),
            Page::History => ctx.outbox.push(Command::LoadHistory),
            _ => {}
        }
        ctx.ui_state.page = page;
    }
}

/// The row of the pipeui panel at `index` the workspace has not listed
/// yet, with its context menu: it shows the panel, and removes it after a
/// confirmation.
fn pipe_row(ui: &mut Ui, ctx: &mut Ctx<'_>, index: usize) {
    let panel = &ctx.model.pipes.panels[index];
    let (id, title) = (panel.id.clone(), panel.title.clone());
    let state = match (panel.accepted, panel.compiled.is_some()) {
        (_, false) => NavState::Failed,
        (false, true) => NavState::Proposed,
        (true, true) => NavState::Idle,
    };
    let page = Page::Panel(id.clone());
    let item = NavItem {
        label: &title,
        selected: ctx.ui_state.page == page,
        state,
        icon: Some(panel_icon(ctx, &id)),
        ..NavItem::default()
    };
    let response = nav_row(ui, item);
    if response.clicked() {
        ctx.ui_state.page = page;
    }
    let confirm = Id::unique(("polywright-remove-pipe-from-nav", &id));
    context_menu(&response, |ui| {
        ui.set_max_width(MENU_WIDTH);
        if menu_item(ui, None, "Remove panel", true).clicked() {
            ask_removal(ui, confirm);
        }
    });
    confirm_removal(ui, &response, confirm, &id, &title, ctx.outbox);
}

/// The row of the panel at `index` of `count`: a field while it is being
/// renamed, otherwise a draggable row with its context menu.
fn panel_row(ui: &mut Ui, ctx: &mut Ctx<'_>, index: usize, count: usize) {
    let view = &ctx.model.workspace.views[index];
    let id = view.spec.id.clone();
    let title = view.spec.title.clone();
    if let Some(renaming) = ctx
        .ui_state
        .renaming
        .take_if(|renaming| renaming.view == id)
    {
        rename_field(ui, ctx, renaming, &title);
        return;
    }
    let page = Page::Panel(id.clone());
    let selected = ctx.ui_state.page == page;
    let failed = ctx.model.pipes.failed(&id);
    let item = NavItem {
        label: &title,
        selected,
        state: panel_state(view, &ctx.model.workspace, failed, selected),
        icon: Some(panel_icon(ctx, &id)),
        ..NavItem::default()
    };
    // The drag handle lies under the row, so the row still takes clicks
    // and the handle takes drags.
    let rect = Rect::from_min_size(
        ui.cursor().min,
        vec2(ui.available_width(), control::NAV_ROW),
    );
    let handle = ui.interact(
        rect,
        Id::unique(("polywright-nav-drag", &id)),
        Sense::drag(),
    );
    handle.dnd_set_drag_payload(Dragged(index));
    let response = nav_row(ui, item);
    if handle.dragged()
        && let Some(pointer) = handle.interact_pointer_pos()
    {
        ghost(ui, &title, pointer);
    }
    if response.clicked() {
        ctx.ui_state.page = page;
    }
    drop_target(ui, ctx, &response, index);
    let confirm = Id::unique(("polywright-remove-from-nav", &id));
    context_menu(&response, |ui| {
        ui.set_max_width(MENU_WIDTH);
        submenu(ui, "Panel icon", true, |ui| {
            for icon in [
                Icon::Panel,
                Icon::Home,
                Icon::Folder,
                Icon::Picture,
                Icon::Film,
                Icon::Sound,
                Icon::Cube,
                Icon::Book,
                Icon::Chat,
                Icon::Tasks,
                Icon::Sparkle,
                Icon::Bug,
                Icon::Gear,
                Icon::Diff,
                Icon::File,
                Icon::Info,
            ] {
                if menu_item(ui, Some(icon), &format!("{:?}", icon), false).clicked() {
                    ctx.prefs
                        .project(&ctx.project_key())
                        .panel_icons
                        .insert(id.clone(), format!("{:?}", icon));
                    ui.close();
                }
            }
        });
        if menu_item(ui, None, "Rename…", false).clicked() {
            ctx.ui_state.renaming = Some(Renaming::of(&id, &title));
        }
        ui.add_enabled_ui(index > 0, |ui| {
            if menu_item(ui, None, "Move up", false).clicked() {
                ctx.outbox.push(Command::MoveView {
                    view: id.clone(),
                    index: index - 1,
                });
            }
        });
        ui.add_enabled_ui(index + 1 < count, |ui| {
            if menu_item(ui, None, "Move down", false).clicked() {
                ctx.outbox.push(Command::MoveView {
                    view: id.clone(),
                    index: index + 1,
                });
            }
        });
        if menu_item(ui, None, "Remove panel", true).clicked() {
            ask_removal(ui, confirm);
        }
    });
    confirm_removal(ui, &response, confirm, &id, &title, ctx.outbox);
}

fn panel_icon(ctx: &Ctx<'_>, id: &str) -> Icon {
    let stored = ctx
        .prefs
        .projects
        .get(&ctx.project_key())
        .and_then(|project| project.panel_icons.get(id));
    stored
        .and_then(|name| {
            Icon::ALL
                .into_iter()
                .find(|icon| format!("{:?}", icon) == *name)
        })
        .unwrap_or(Icon::Panel)
}

/// The row being dragged, drawn small beside the pointer.
fn ghost(ui: &Ui, title: &str, pointer: Pos2) {
    let p = colors(ui);
    let painter = ui.ctx().layer_painter(LayerId::new(
        Order::Tooltip,
        Id::unique("polywright-nav-ghost"),
    ));
    let galley = painter.layout_no_wrap(title.to_string(), Text::Body.font(), p.text);
    let rect = Rect::from_min_size(
        pos2(pointer.x + space::S12, pointer.y - control::SMALL / 2.0),
        vec2(galley.size().x + space::S24, control::SMALL),
    );
    painter.rect(
        rect,
        radius::CONTROL,
        p.overlay,
        Stroke::new(1.0, p.border),
        egui::StrokeKind::Inside,
    );
    let at = pos2(
        rect.left() + space::S12,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(at, galley, p.text);
}

/// While a panel row is dragged over the row at `index`, mark where it
/// would land; when it is dropped there, move it.
fn drop_target(ui: &mut Ui, ctx: &mut Ctx<'_>, row: &Response, index: usize) {
    let Some(dragged) = row.dnd_hover_payload::<Dragged>() else {
        return;
    };
    let pointer = ui.ctx().pointer_interact_pos().unwrap_or(row.rect.center());
    let above = pointer.y < row.rect.center().y;
    let Some(to) = drop_index(dragged.0, index, above) else {
        return;
    };
    let y = if above {
        row.rect.top() - 1.0
    } else {
        row.rect.bottom() + 1.0
    };
    let accent = colors(ui).accent;
    ui.painter().line_segment(
        [
            pos2(row.rect.left() + 6.0, y),
            pos2(row.rect.right() - 6.0, y),
        ],
        Stroke::new(2.0, accent),
    );
    if row.dnd_release_payload::<Dragged>().is_some() {
        let view = ctx.model.workspace.views[dragged.0].spec.id.clone();
        ctx.outbox.push(Command::MoveView { view, index: to });
    }
}

/// The field a panel is renamed in: Enter or clicking away saves the new
/// name, Escape keeps the old one.
fn rename_field(ui: &mut Ui, ctx: &mut Ctx<'_>, mut renaming: Renaming, title: &str) {
    let name = format!("Rename {title}");
    let field = ui
        .allocate_ui(egui::vec2(ui.available_width(), control::NAV_ROW), |ui| {
            text_field(ui, &mut renaming.draft, &name, title)
        })
        .inner;
    if !renaming.focused || !field.lost_focus() {
        if !renaming.focused {
            renaming.focused = true;
            field.request_focus();
        }
        ctx.ui_state.renaming = Some(renaming);
        return;
    }
    let cancelled = ui.input(|input| input.key_pressed(egui::Key::Escape));
    let draft = renaming.draft.trim().to_string();
    let view = renaming.view;
    if !cancelled && !draft.is_empty() && draft != title {
        ctx.outbox.push(Command::RenameView { view, title: draft });
    }
}
