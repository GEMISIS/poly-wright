//! What a generated panel shows around its content, and where its file is
//! kept.
//!
//! - A proposed panel has a banner: Keep it, or Remove.
//! - A panel whose file cannot be read shows a calm error state with "Ask
//!   the Project Agent to fix it", which sends the error to the agent.
//! - The panel's "…" menu keeps it on this Mac only, or commits it with the
//!   project.

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::Command;
use polywright_core::panel::{PANEL_EXTENSION, PanelStorage};
use polywright_core::workspace::{LOCAL_FILES, ViewSpec, panel_file};

use super::{UiState, Unsent};
use crate::icons::{self, Icon};
use crate::model::workspace::Workspace;
use crate::theme::{Text, colors, space};
use crate::widgets::{Button, CardOpts, Size, card, empty_state, menu_item, spinner};

/// What the error state says first.
pub(crate) const ERROR_TITLE: &str = "This panel has an error";

/// The error state's button.
pub(crate) const FIX: &str = "Ask the Project Agent to fix it";

/// What a proposed panel says about itself.
pub(crate) const PROPOSED_NOTE: &str = "The Project Agent proposed this panel.";

/// What a proposed panel says to do about it.
pub(crate) const PROPOSED_HINT: &str = "Keep it to add it to your workspace, or remove it.";

/// The "…" menu's item for a committed panel.
pub(crate) const KEEP_LOCAL: &str = "Keep on this Mac only";

/// The "…" menu's item for a panel kept on this Mac.
pub(crate) const COMMIT: &str = "Commit with the project";

/// The longest error the error state shows; the agent gets all of it.
const SHOWN_ERROR_CHARS: usize = 400;

/// Above a panel: the banner of a proposal, and the refusal of the last
/// command about it.
pub(crate) fn notes(
    ui: &mut Ui,
    id: &str,
    accepted: bool,
    workspace: &Workspace,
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
        PanelStorage::Local => format!("{LOCAL_FILES}panels/{}.{PANEL_EXTENSION}", spec.id),
    }
}

/// The "…" menu's item that keeps the panel `id` on this Mac only or
/// commits it with the project.
pub(crate) fn storage_item(
    ui: &mut Ui,
    workspace: &Workspace,
    id: &str,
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
        outbox.push(Command::MovePanel {
            view: id.to_string(),
            storage,
        });
    });
}

