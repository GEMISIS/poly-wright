//! What a generated panel shows around its content, and where its file is
//! kept.
//!
//! - A proposed panel has a banner: Keep it, or Remove.
//! - A running task whose workspace changes the panel's files shows a
//!   quiet pill, "Being changed by “Add auth” · Open task", and several
//!   tasks one pill, "Being changed by 2 tasks · Open tasks"; the pill goes
//!   when the task ends, and its ✕ hides it until a task changes the panel
//!   again.
//! - A panel whose file cannot be read shows a calm error state with "Ask
//!   the Project Agent to fix it", which sends the error to the agent.
//! - The panel's "…" menu keeps it on this Mac only, or commits it with the
//!   project; when it shows files that can move with it, a dialog asks
//!   whether they should.

use eframe::egui::{self, Align, Id, Layout, Margin, Stroke, Ui};
use polywright_core::Command;
use polywright_core::panel::PanelStorage;
use polywright_core::workspace::{LOCAL_FILES, ViewSpec, moved_file, panel_file};

use super::{DrawerTab, UiState, Unsent};
use crate::icons::{self, Icon};
use crate::model::workspace::{TaskVersion, Workspace};
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{
    Button, CardOpts, IconButton, Size, card, dialog_close, empty_state, link, menu_item, spinner,
};

/// What the error state says first.
pub(crate) const ERROR_TITLE: &str = "This panel has an error";

/// The error state's button.
pub(crate) const FIX: &str = "Ask the Project Agent to fix it";

/// What a proposed panel says about itself.
pub(crate) const PROPOSED_NOTE: &str = "The Project Agent proposed this panel.";

/// What a proposed panel says to do about it.
pub(crate) const PROPOSED_HINT: &str = "Keep it to add it to your workspace, or remove it.";

/// The pill of several tasks' way to them, in the drawer's Tasks tab.
pub(crate) const OPEN_TASKS: &str = "Open tasks";

/// The pill's quiet ✕, which hides it until a task changes the panel
/// again.
pub(crate) const DISMISS: &str = "Hide until a task changes it again";

/// The pill's way to the task itself, in the drawer's Tasks tab.
pub(crate) const OPEN_TASK: &str = "Open task";

/// The "…" menu's item for a committed panel.
pub(crate) const KEEP_LOCAL: &str = "Keep on this Mac only";

/// The "…" menu's item for a panel kept on this Mac.
pub(crate) const COMMIT: &str = "Commit with the project";

/// The move dialog's button that moves the files too.
pub(crate) const MOVE_FILES: &str = "Move them too";

/// The move dialog's button that moves the panel alone.
pub(crate) const PANEL_ONLY: &str = "Move the panel only";

/// The move dialog's way out.
pub(crate) const CANCEL: &str = "Cancel";

/// The move dialog's close control.
pub(crate) const CLOSE: &str = "Close without moving";

/// The longest error the error state shows; the agent gets all of it.
const SHOWN_ERROR_CHARS: usize = 400;

/// The move dialog's width, in points.
const DIALOG_WIDTH: f32 = 480.0;

/// A move of a panel waiting for the user to say whether its files go
/// with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PanelMove {
    /// The panel.
    pub(crate) view: String,
    /// Its title.
    pub(crate) title: String,
    /// Where it goes.
    pub(crate) storage: PanelStorage,
    /// The files it shows that can go with it.
    pub(crate) files: Vec<String>,
}

/// What the pill says of a running task's version.
pub(crate) fn changed_by(title: &str) -> String {
    format!("Being changed by “{title}”")
}

/// What the pill says of several running tasks' versions.
pub(crate) fn changed_by_tasks(count: usize) -> String {
    format!("Being changed by {count} tasks")
}

/// Above a panel: the banner of a proposal, the refusal of the last
/// command about it, and the pill of the tasks that change it.
pub(crate) fn notes(
    ui: &mut Ui,
    id: &str,
    accepted: bool,
    workspace: &Workspace,
    ui_state: &mut UiState,
    outbox: &mut Vec<Command>,
) {
    if !accepted {
        proposal(ui, id, workspace.pending.contains(id), outbox);
        ui.add_space(space::S12);
    }
    if let Some(refusal) = workspace.refusals.get(id) {
        super::common::refusal(ui, refusal);
        ui.add_space(space::S8);
    }
    let versions = workspace.pills(id);
    if !versions.is_empty() {
        pill(ui, id, &versions, ui_state);
        ui.add_space(space::S12);
    }
}

/// The banner of the proposed panel `id`, with Keep it and Remove, or
/// "Saving…" while one of them is `pending`.
fn proposal(ui: &mut Ui, id: &str, pending: bool, outbox: &mut Vec<Command>) {
    card(ui, CardOpts::default(), |ui| {
        let p = colors(ui);
        ui.horizontal(|ui| {
            let (circle, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
            ui.painter()
                .circle_filled(circle.center(), 18.0, p.accent_subtle);
            icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(circle.center(), egui::vec2(18.0, 18.0)),
                Icon::Sparkle,
                p.accent_text,
            );
            ui.add_space(space::S4);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if pending {
                    ui.label(Text::Callout.color("Saving…", p.text_secondary));
                    spinner(ui, 14.0);
                } else {
                    let keep = Button::primary("Keep it").size(Size::Small);
                    if keep.show(ui).clicked() {
                        outbox.push(Command::AcceptView(id.to_owned()));
                    }
                    if Button::ghost("Remove").size(Size::Small).show(ui).clicked() {
                        outbox.push(Command::RemoveView(id.to_owned()));
                    }
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = space::S2;
                    ui.label(Text::BodyStrong.color(PROPOSED_NOTE, p.text));
                    let hint = Text::Callout.color(PROPOSED_HINT, p.text_secondary);
                    ui.add(egui::Label::new(hint).wrap());
                });
            });
        });
    });
}

/// The one pill of the tasks whose `versions` change the panel `id`: what
/// is changing it, Open task, and Dismiss.
fn pill(ui: &mut Ui, id: &str, versions: &[&TaskVersion], ui_state: &mut UiState) {
    let p = colors(ui);
    let one = match versions {
        [version] => Some(*version),
        _ => None,
    };
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::PILL)
        .inner_margin(Margin {
            left: space::S12 as i8,
            right: space::S4 as i8,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                icons::show(ui, Icon::Diff, 14.0, p.accent_text);
                let said = match one {
                    Some(version) => changed_by(&version.title),
                    None => changed_by_tasks(versions.len()),
                };
                ui.label(Text::Callout.color(said, p.text));
                ui.label(Text::Callout.color("·", p.text_tertiary));
                let open = link(ui, if one.is_some() { OPEN_TASK } else { OPEN_TASKS });
                if open.clicked() {
                    ui_state.drawer_open = true;
                    ui_state.drawer_tab = DrawerTab::Tasks;
                    ui_state.chat.task = one.map(|version| version.task.clone());
                }
                let dismiss = IconButton::new(Icon::Close, DISMISS).color(p.text_tertiary);
                if dismiss.show(ui).clicked() {
                    ui_state.dismissed_pills.push(id.to_string());
                }
            });
        });
}

/// The calm state of a panel that cannot be drawn: what is wrong, the file
/// to fix, and a button that sends the error to the Project Agent.
pub(crate) fn error(ui: &mut Ui, spec: &ViewSpec, message: &str, ui_state: &mut UiState) {
    let p = colors(ui);
    ui.add_space(space::S32);
    let shown = crate::format::truncate_end(message, SHOWN_ERROR_CHARS);
    empty_state(ui, Icon::Warning, ERROR_TITLE, &shown, None);
    let asked = ui.vertical_centered(|ui| {
        ui.label(Text::MonoSmall.color(file_of(spec), p.text_tertiary));
        ui.add_space(space::S16);
        let fix = Button::secondary(FIX).icon(Icon::Sparkle);
        fix.show(ui).clicked()
    });
    if asked.inner {
        let text = format!(
            "The “{}” panel has an error. Its file, {}, says: {message}\nPlease fix it.",
            spec.title,
            file_of(spec)
        );
        ui_state.unsent.push(Unsent {
            text,
            panel: Some(spec.id.clone()),
            file: None,
            attachments: Vec::new(),
        });
        ui_state.ask_agent(None);
    }
}

/// The file of the panel `spec`, relative to the project root.
fn file_of(spec: &ViewSpec) -> String {
    match spec.storage {
        PanelStorage::Committed => panel_file(&spec.id),
        PanelStorage::Local => format!("{LOCAL_FILES}panels/{}.json", spec.id),
    }
}

/// The "…" menu's item that keeps the panel `id`, called `title`, on this
/// Mac only or commits it with the project: at once when none of the files
/// it shows can go with it, else after asking.
pub(crate) fn storage_item(
    ui: &mut Ui,
    workspace: &Workspace,
    id: &str,
    title: &str,
    ui_state: &mut UiState,
    outbox: &mut Vec<Command>,
) {
    let spec = workspace.get(id).map(|view| &view.spec);
    let (label, storage) = match spec.map_or(PanelStorage::Committed, |spec| spec.storage) {
        PanelStorage::Committed => (KEEP_LOCAL, PanelStorage::Local),
        PanelStorage::Local => (COMMIT, PanelStorage::Committed),
    };
    let broken = spec.is_some_and(|spec| spec.error.is_some());
    ui.add_enabled_ui(!broken, |ui| {
        if !menu_item(ui, None, label, false).clicked() {
            return;
        }
        let files: Vec<String> = workspace
            .files
            .get(id)
            .into_iter()
            .flat_map(|files| files.text.keys().chain(files.too_large.keys()))
            .filter(|path| moved_file(path, storage).is_some())
            .cloned()
            .collect();
        let view = id.to_string();
        if files.is_empty() {
            outbox.push(Command::MovePanel {
                view,
                storage,
                files,
            });
        } else {
            ui_state.panel_move = Some(PanelMove {
                view,
                title: title.to_string(),
                storage,
                files,
            });
        }
    });
}

/// What the move dialog asks.
pub(crate) fn move_title(change: &PanelMove) -> String {
    match change.storage {
        PanelStorage::Local => format!("Keep “{}” on this Mac only?", change.title),
        PanelStorage::Committed => format!("Commit “{}” with the project?", change.title),
    }
}

/// What the move dialog explains.
pub(crate) fn move_body(storage: PanelStorage) -> &'static str {
    match storage {
        PanelStorage::Local => {
            "It shows these files. Move them too, so they stay on this Mac with it, in \
             .polywright/local/, which git leaves out:"
        }
        PanelStorage::Committed => {
            "It shows these files. Move them too, so they are committed with the project:"
        }
    }
}

/// Ask whether a panel's files move with it, while a move waits: Move them
/// too, Move the panel only, or Cancel (also Escape, a click outside and
/// the close control).
pub(crate) fn move_dialog(ui: &Ui, ui_state: &mut UiState, outbox: &mut Vec<Command>) {
    let Some(change) = ui_state.panel_move.clone() else {
        return;
    };
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.overlay)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow)
        .inner_margin(Margin::same(space::S24 as i8));
    let mut choice = None;
    let response = egui::Modal::new(Id::unique("polywright-panel-move"))
        .frame(frame)
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            ui.set_width(DIALOG_WIDTH - 2.0 * space::S24);
            choice = dialog_contents(ui, &change);
            let dialog = ui.min_rect().expand(space::S24);
            if dialog_close(ui, dialog, CLOSE).clicked() {
                choice = Some(None);
            }
        });
    if response.should_close() && choice.is_none() {
        choice = Some(None);
    }
    let Some(moved) = choice else {
        return;
    };
    ui_state.panel_move = None;
    if let Some(with_files) = moved {
        outbox.push(Command::MovePanel {
            view: change.view,
            storage: change.storage,
            files: if with_files { change.files } else { Vec::new() },
        });
    }
}

/// The dialog's contents. Returns the choice made this frame: `Some(None)`
/// to cancel, `Some(Some(with_files))` to move.
fn dialog_contents(ui: &mut Ui, change: &PanelMove) -> Option<Option<bool>> {
    let p = colors(ui);
    let mut choice = None;
    // Below the close control, which sits in the corner on macOS.
    ui.add_space(space::S20);
    ui.label(Text::Headline.color(move_title(change), p.text));
    ui.add_space(space::S8);
    ui.add(
        egui::Label::new(Text::Callout.color(move_body(change.storage), p.text_secondary)).wrap(),
    );
    ui.add_space(space::S12);
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S8 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            for file in &change.files {
                ui.add(egui::Label::new(Text::MonoSmall.color(file, p.text)).truncate());
            }
        });
    ui.add_space(space::S20);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if Button::primary(MOVE_FILES).show(ui).clicked() {
            choice = Some(Some(true));
        }
        if Button::secondary(PANEL_ONLY).show(ui).clicked() {
            choice = Some(Some(false));
        }
        if Button::ghost(CANCEL).size(Size::Small).show(ui).clicked() {
            choice = Some(None);
        }
    });
    choice
}
