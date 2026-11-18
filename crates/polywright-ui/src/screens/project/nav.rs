//! The nav: the project's own panels, then its tools.
//!
//! "NORTHSTAR PANELS" (the project's name), Project start, the panels in
//! workspace order, and "New panel"; then a quieter group with History,
//! Inbox, Decisions and Agents, each with its count. Settings is not here: it is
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
//! │ ────────────────── │
//! │ History … Agents   │  always whole
//! │ FILES (open ones)  │  scrolling
//! ├──── drag ──────────┤
//! │ ▾ FILES      ⌕  +  │  the file browser, scrolling
//! │ …                  │
//! └────────────────────┘
//! ```
//!
//! How the height is shared is [`room`]'s: whatever the window, the
//! panels and the open files scroll in their own room and the four tabs
//! between them stay whole. When a page is shown its row scrolls into
//! view.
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
    Confirm, NavItem, NavState, confirm_popover, context_menu, divider, edge_fade, menu_item,
    nav_row, section_label, splitter, submenu, text_field,
};

pub(crate) mod room;

pub(crate) use room::files_height;
use room::{Lists, SPLIT_GAP, held_share};

/// What the divider between the pages and the files is called.
pub(crate) const RESIZE_FILES: &str = "Resize Files";

/// How wide a panel's menus are.
pub(crate) const MENU_WIDTH: f32 = 220.0;

/// The proposals that wait for the user, each with what its row says:
/// those being discussed whose window is not open.
fn waiting(ctx: &Ctx<'_>) -> Vec<(polywright_core::panel_proposal::ProposalId, String)> {
    ctx.model
        .proposals
        .waiting()
        .map(|proposal| {
            let said = format!("{}: {}", super::proposal::WAITING, proposal.title());
            (proposal.id.clone(), said)
        })
        .collect()
}

/// Open the proposal `id`'s window: the worker answers with its
/// conversation and its draft, and starts nothing.
fn open_proposal(ctx: &mut Ctx<'_>, id: polywright_core::panel_proposal::ProposalId) {
    let open = polywright_core::worker::ProposalCommand::Open(id);
    ctx.outbox.push(Command::Proposal(open));
}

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
    let open = crate::views::editor::nav_listed(ctx);
    let lists = Lists {
        label: label_height(ui, &list_label(ctx), full.width()),
        open_label: label_height(ui, crate::views::editor::FILES, full.width()),
        panels: ctx.model.workspace.views.len(),
        open: open.len(),
    };
    let files = files_height(full.height(), ctx.prefs.files, lists.need(), lists.least());
    let split = full.bottom() - files - SPLIT_GAP;
    let top = Rect::from_min_max(
        full.min,
        pos2(full.right(), (split - SPLIT_GAP).max(full.top())),
    );
    let bottom = Rect::from_min_max(pos2(full.left(), split + SPLIT_GAP), full.max);
    let heights = lists.share(top.height());
    let list = Rect::from_min_size(top.min, vec2(top.width(), heights.list));
    let tabs = Rect::from_min_size(list.left_bottom(), vec2(top.width(), room::TABS));
    let rest = Rect::from_min_size(tabs.left_bottom(), vec2(top.width(), heights.open));
    ui.scope_builder(UiBuilder::new().max_rect(list), |ui| panel_list(ui, ctx));
    ui.scope_builder(UiBuilder::new().max_rect(tabs), |ui| {
        ui.set_clip_rect(ui.clip_rect().intersect(top));
        built_in_tabs(ui, ctx);
    });
    if heights.open > 0.0 {
        ui.scope_builder(UiBuilder::new().max_rect(rest), |ui| {
            let output = egui::ScrollArea::vertical()
                .id_salt("polywright-nav-open-files")
                .min_scrolled_height(0.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = room::GAP;
                    ui.add_space(room::GAP);
                    crate::views::editor::nav_group(ui, ctx, open);
                });
            edge_fade(ui, &output, colors(ui).sidebar);
        });
    }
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
                ctx.prefs.files.share = held_share(share, full.height(), lists.least());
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
        (Page::Inbox, Icon::Bell),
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
    for (id, said) in waiting(ctx) {
        let item = NavItem {
            label: "",
            icon: Some(Icon::Sparkle),
            subtle: true,
            ..NavItem::default()
        };
        if nav_row(ui, item).on_hover_text(&said).clicked() {
            open_proposal(ctx, id);
        }
    }
    let add = NavItem {
        label: "",
        icon: Some(Icon::Plus),
        subtle: true,
        ..NavItem::default()
    };
    if nav_row(ui, add).on_hover_text("New panel").clicked() {
        ctx.ui_state.proposal.ask();
    }
}

/// Whether the nav owes the page shown a scroll to its row: owed from the
/// frame the page changes until its row is first drawn, however late that
/// is (the nav compact or hidden, the panel not there yet, its row being
/// renamed), and then paid once, so the user can scroll away after.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NavReveal {
    /// The page last noted.
    seen: Option<Page>,
    /// Whether its row is still to be brought into view.
    owed: bool,
}

impl NavReveal {
    /// Note the page shown this frame: a page other than the last one is
    /// owed a scroll to its row.
    pub(crate) fn note(&mut self, page: &Page) {
        if self.seen.as_ref() != Some(page) {
            self.seen = Some(page.clone());
            self.owed = true;
        }
    }

    /// Bring `row`, the row of the page shown, into its list's view if
    /// that is still owed.
    pub(crate) fn reveal(&mut self, row: &Response) {
        if std::mem::take(&mut self.owed) {
            row.scroll_to_me(None);
        }
    }
}

/// The project's name, Project start, the panels and New panel, scrolling
/// in their room.
fn panel_list(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let label = list_label(ctx);
    let output = egui::ScrollArea::vertical()
        .id_salt("polywright-nav-list")
        .min_scrolled_height(0.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = room::GAP;
            ui.add_space(space::S4);
            section_label(ui, &label);
            ui.add_space(space::S8);
            page_row(ui, ctx, Page::ProjectStart, Icon::Home, None);
            let count = ctx.model.workspace.views.len();
            for index in 0..count {
                panel_row(ui, ctx, index, count);
            }
            // A proposal being discussed waits here until it is built,
            // set aside or thrown away.
            for (id, said) in waiting(ctx) {
                let item = NavItem {
                    label: &said,
                    icon: Some(Icon::Sparkle),
                    subtle: true,
                    ..NavItem::default()
                };
                if nav_row(ui, item).clicked() {
                    open_proposal(ctx, id);
                }
            }
            let new_panel = NavItem {
                label: "New panel",
                icon: Some(Icon::Plus),
                subtle: true,
                ..NavItem::default()
            };
            if nav_row(ui, new_panel).clicked() {
                ctx.ui_state.proposal.ask();
            }
        });
    edge_fade(ui, &output, colors(ui).sidebar);
}

/// The panel list's label: the project's name.
fn list_label(ctx: &Ctx<'_>) -> String {
    format!("{} panels", ctx.project.name)
}

/// How tall a section label saying `text` is in a nav `width` wide,
/// wrapped as [`section_label`] wraps it.
fn label_height(ui: &Ui, text: &str, width: f32) -> f32 {
    let label = egui::WidgetText::from(Text::Label.color(text, colors(ui).text_tertiary));
    label
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Wrap),
            width,
            egui::FontSelection::Default,
        )
        .size()
        .y
}

/// History, Inbox, Decisions and Agents under a hairline, each with its
/// count: always whole, in a room of their own.
fn built_in_tabs(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    ui.spacing_mut().item_spacing.y = room::GAP;
    ui.add_space(room::GAP + space::S12);
    divider(ui);
    ui.add_space(space::S12);
    let waiting = needing_you(ctx);
    let waiting = (waiting > 0).then(|| waiting.to_string());
    page_row(ui, ctx, Page::History, Icon::Diff, waiting.as_deref());
    let inbox = ctx.model.panels.inbox.as_ref().map_or(0, Vec::len);
    let inbox = (inbox > 0).then(|| inbox.to_string());
    page_row(ui, ctx, Page::Inbox, Icon::Bell, inbox.as_deref());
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
    let row = nav_row(ui, item);
    // The four tabs sit in nothing that scrolls; Project start does.
    if item.selected && page == Page::ProjectStart {
        ctx.ui_state.nav_reveal.reveal(&row);
    }
    if row.clicked() {
        match page {
            // The Agents page reads the list fresh each time it opens,
            // History what has landed and changed, and the Inbox what
            // waits.
            Page::Agents => ctx.outbox.push(Command::LoadAgents),
            Page::History => {
                ctx.outbox.push(Command::LoadHistory);
                ctx.outbox.push(Command::LoadTimeline);
            }
            Page::Inbox => ctx.outbox.push(Command::LoadInbox),
            _ => {}
        }
        ctx.ui_state.page = page;
    }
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
    // A panel that shows despite its check's problems is flagged, not
    // failed: only one that can't be drawn at all failed.
    let hosted = ctx.model.panels.get(&id);
    let failed = hosted.is_some_and(|panel| panel.spec.is_none() && panel.failed());
    let problems = hosted.is_some_and(|panel| panel.spec.is_some() && panel.failed());
    let state = match panel_state(view, &ctx.model.workspace, failed, selected) {
        NavState::Idle | NavState::New | NavState::Updated if problems => NavState::Problems,
        state => state,
    };
    let item = NavItem {
        label: &title,
        selected,
        state,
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
    if selected {
        ctx.ui_state.nav_reveal.reveal(&response);
    }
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
