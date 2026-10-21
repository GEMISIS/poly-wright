//! A panel's versions, from its "…" menu: the last versions PolyWright kept
//! of it, whoever changed it, newest first. Choosing one shows what putting
//! it back would change; Restore asks once more, then puts it back. The
//! panel as it is is kept as a version too, so a restore can be undone the
//! same way.
//!
//! ```text
//! ┌ Versions of “Todos” ─────────────────────────────────── ✕ ┐
//! │ PolyWright keeps the last 20 versions of this panel.       │
//! │ ◉ 2 min ago · Project Agent       2 files changed · 3 KB   │
//! │ ○ 1 hr ago · Task “Add charts”    1 file changed · 2 KB    │
//! │ ┌ diff of what restoring it would change ────────────────┐ │
//! │ └────────────────────────────────────────────────────────┘ │
//! │                                   [Close] [Restore this…]  │
//! └────────────────────────────────────────────────────────────┘
//! ```

use std::time::SystemTime;

use eframe::egui::{self, Align, Align2, Id, Layout, Margin, Stroke, Ui, vec2};
use polywright_core::Command;
use polywright_core::panel_versions::PanelVersion;

use super::{UiState, diff_view, history};
use crate::format;
use crate::model::panel_versions::{PanelVersions, Preview};
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{Button, Size, dialog_close, option_row, skeleton};

/// The "…" menu's item.
pub(crate) const VERSIONS: &str = "Versions…";

/// What the dialog says under its title.
pub(crate) const ABOUT: &str =
    "PolyWright keeps the last 20 versions of this panel, whoever changed it.";

/// What a panel with no versions says.
pub(crate) const NO_VERSIONS: &str =
    "No versions yet. PolyWright keeps one each time this panel changes.";

/// What the dialog says before a version is chosen.
pub(crate) const CHOOSE: &str = "Choose a version to see what restoring it would change.";

/// What a version that is the panel as it is says.
pub(crate) const SAME: &str = "This version is the panel as it is now.";

/// What a version no longer kept says.
pub(crate) const GONE: &str = "This version is no longer kept.";

/// The button that asks to restore the chosen version.
pub(crate) const RESTORE: &str = "Restore this version";

/// What the confirm step asks.
pub(crate) const CONFIRM: &str =
    "Restore this version? The current one is kept as a version, so you can undo this.";

/// The confirm step's button.
pub(crate) const RESTORE_NOW: &str = "Restore";

/// The confirm step's way back.
pub(crate) const BACK: &str = "Not now";

/// The dialog's way out.
pub(crate) const DONE: &str = "Close";

/// The dialog's close control.
pub(crate) const CLOSE: &str = "Close versions";

/// How wide the dialog is.
const WIDTH: f32 = 560.0;

/// How far below the window's top the dialog sits.
const TOP: f32 = 72.0;

/// How tall the list and the preview grow at most.
const LIST_HEIGHT: f32 = 200.0;
/// How tall the preview grows at most.
const PREVIEW_HEIGHT: f32 = 220.0;

/// The dialog of one panel's versions, while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VersionsDialog {
    /// The panel.
    pub(crate) panel: String,
    /// Its title.
    pub(crate) title: String,
    /// The version chosen, by its number.
    pub(crate) chosen: Option<u64>,
    /// Whether Restore was pressed and waits for the user to confirm.
    pub(crate) confirming: bool,
}

impl VersionsDialog {
    /// Open the dialog of the panel `panel`, titled `title`, asking for its
    /// versions.
    pub(crate) fn open(panel: &str, title: &str, outbox: &mut Vec<Command>) -> Self {
        outbox.push(Command::LoadPanelVersions(panel.to_string()));
        Self {
            panel: panel.to_string(),
            title: title.to_string(),
            chosen: None,
            confirming: false,
        }
    }
}

/// What the user did in the dialog this frame.
enum Choice {
    /// Close it.
    Close,
    /// Put the chosen version back.
    Restore(u64),
}

/// Draw the versions dialog, while one is open. Closing it (Close, the
/// close control, Escape or a click outside) forgets it; a confirmed
/// restore sends RestorePanelVersion and closes it.
pub(crate) fn dialog(
    ui: &Ui,
    versions: &mut PanelVersions,
    ui_state: &mut UiState,
    outbox: &mut Vec<Command>,
    wall: SystemTime,
) {
    let Some(mut open) = ui_state.versions.clone() else {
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
    let id = Id::unique("polywright-panel-versions");
    // Its top stays put as a preview or the confirm step makes it taller.
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, TOP));
    let response = egui::Modal::new(id)
        .area(area)
        .frame(frame)
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            ui.set_width(WIDTH - 2.0 * space::S24);
            choice = contents(ui, &mut open, versions, outbox, wall);
            let dialog = ui.min_rect().expand(space::S24);
            if dialog_close(ui, dialog, CLOSE).clicked() {
                choice = Some(Choice::Close);
            }
        });
    if response.should_close() && choice.is_none() {
        choice = Some(Choice::Close);
    }
    match choice {
        None => ui_state.versions = Some(open),
        Some(Choice::Close) => ui_state.versions = None,
        Some(Choice::Restore(seq)) => {
            outbox.push(Command::RestorePanelVersion {
                panel: open.panel,
                seq,
            });
            ui_state.versions = None;
        }
    }
}

/// The dialog's contents: its title, the versions, the chosen one's
/// preview and its buttons.
fn contents(
    ui: &mut Ui,
    open: &mut VersionsDialog,
    versions: &mut PanelVersions,
    outbox: &mut Vec<Command>,
    wall: SystemTime,
) -> Option<Choice> {
    let p = colors(ui);
    // Below the close control, which sits in the corner on macOS.
    ui.add_space(space::S20);
    let title = format!("Versions of “{}”", open.title);
    ui.label(Text::Headline.color(title, p.text));
    ui.add_space(space::S4);
    ui.label(Text::Callout.color(ABOUT, p.text_secondary));
    ui.add_space(space::S12);
    let list = versions.lists.get(&open.panel).cloned();
    match list.as_deref() {
        None => {
            for _ in 0..3 {
                skeleton(ui, vec2(ui.available_width(), 40.0));
                ui.add_space(space::S8);
            }
        }
        Some([]) => {
            ui.label(Text::Callout.color(NO_VERSIONS, p.text_tertiary));
        }
        Some(list) => {
            egui::ScrollArea::vertical()
                .id_salt("polywright-version-list")
                .max_height(LIST_HEIGHT)
                .show(ui, |ui| rows(ui, list, open, wall));
            ui.add_space(space::S12);
            preview(ui, open, versions, outbox);
        }
    }
    ui.add_space(space::S20);
    buttons(ui, open)
}

/// One row per version; clicking one chooses it.
fn rows(ui: &mut Ui, list: &[PanelVersion], open: &mut VersionsDialog, wall: SystemTime) {
    for version in list {
        let title = format!(
            "{} · {}",
            history::when(version.at, wall),
            version.by.words()
        );
        let body = format!("{} · {}", version.summary, format::bytes(version.bytes));
        let chosen = open.chosen == Some(version.seq);
        let name = format!("Version {}", version.seq);
        if option_row(ui, &title, &body, chosen, &name).clicked() {
            open.chosen = Some(version.seq);
            open.confirming = false;
        }
        ui.add_space(space::S4);
    }
}

/// What restoring the chosen version would change, asking for it the first
/// time it is shown.
fn preview(
    ui: &mut Ui,
    open: &VersionsDialog,
    versions: &mut PanelVersions,
    outbox: &mut Vec<Command>,
) {
    let p = colors(ui);
    let Some(seq) = open.chosen else {
        ui.label(Text::Callout.color(CHOOSE, p.text_tertiary));
        return;
    };
    let key = (open.panel.clone(), seq);
    let shown = versions.previews.entry(key).or_insert_with(|| {
        outbox.push(Command::LoadPanelVersion {
            panel: open.panel.clone(),
            seq,
        });
        Preview::Loading
    });
    match shown {
        Preview::Loading => {
            for _ in 0..4 {
                skeleton(ui, vec2(ui.available_width(), 14.0));
                ui.add_space(space::S8);
            }
        }
        Preview::Gone => {
            ui.label(Text::Callout.color(GONE, p.text_tertiary));
        }
        Preview::Lines(lines) if lines.is_empty() => {
            ui.label(Text::Callout.color(SAME, p.text_tertiary));
        }
        Preview::Lines(lines) => {
            diff_view::counts(ui, lines);
            ui.add_space(space::S8);
            diff_view::lines_view(ui, lines, "polywright-version-diff", PREVIEW_HEIGHT);
        }
    }
}

/// Close and Restore, or, once Restore was pressed, the confirm step.
fn buttons(ui: &mut Ui, open: &mut VersionsDialog) -> Option<Choice> {
    let p = colors(ui);
    let mut choice = None;
    if open.confirming {
        ui.add(egui::Label::new(Text::Callout.color(CONFIRM, p.text)).wrap());
        ui.add_space(space::S12);
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        match (open.confirming, open.chosen) {
            (true, Some(seq)) => {
                if Button::primary(RESTORE_NOW).show(ui).clicked() {
                    choice = Some(Choice::Restore(seq));
                }
                if Button::ghost(BACK).size(Size::Small).show(ui).clicked() {
                    open.confirming = false;
                }
            }
            (_, chosen) => {
                let restore = Button::primary(RESTORE).enabled(chosen.is_some());
                if restore.show(ui).clicked() {
                    open.confirming = true;
                }
                if Button::ghost(DONE).size(Size::Small).show(ui).clicked() {
                    choice = Some(Choice::Close);
                }
            }
        }
    });
    choice
}
