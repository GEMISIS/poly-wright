//! The start page: what a window shows before it holds a project.
//!
//! A placeholder for now: the header, the title block, the two primary
//! cards and the empty Recent section, laid out as the spec describes. The
//! cards record what the user chose in [`StartScreen::intent`]; wiring them
//! to the launcher (the folder picker, recents, creating a project) comes
//! with the launcher link.

use eframe::egui::{self, Align, Layout, Ui};

use super::ShellCtx;
use super::settings::SettingsSection;
use crate::views::settings_view;
use crate::icons::{self, Icon};
use crate::theme::{Text, colors, shell, space};
use crate::widgets::{CardOpts, card, divider, section_label, tag};

/// The page's title.
pub(crate) const TITLE: &str = "What do you want to work on?";

/// The line under the title.
pub(crate) const SUBTITLE: &str = "Open one focused project window, or start with the Project \
    Creator and let it shape a new workspace around what you’re building.";

/// What the Recent section says before there are recent projects.
pub(crate) const NO_RECENTS: &str = "Your recent projects will appear here.";

/// A primary card the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartIntent {
    /// New project.
    NewProject,
    /// Open a folder.
    OpenFolder,
}

/// The start page's state.
#[derive(Debug, Default)]
pub(crate) struct StartScreen {
    /// The card chosen last, until the launcher acts on it.
    pub(crate) intent: Option<StartIntent>,
}

/// Draw the start page, and the Settings dialog's user sections when it is
/// open.
pub(crate) fn show(ui: &mut Ui, screen: &mut StartScreen, shell: &mut ShellCtx<'_>) {
    let prefs = &mut *shell.prefs;
    super::settings::show(ui, shell.settings, &SettingsSection::USER, |ui, section| {
        settings_view::user_section(ui, section, None, prefs);
    });
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.canvas)
        .inner_margin(egui::Margin::symmetric(space::S32 as i8, space::S24 as i8));
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("polywright-start")
            .auto_shrink([false, false])
            .show(ui, |ui| page(ui, screen));
    });
}

fn page(ui: &mut Ui, screen: &mut StartScreen) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        icons::logo(ui, 22.0);
        ui.label(Text::BodyStrong.color("PolyWright", p.text));
    });
    ui.add_space(space::S48);
    let width = ui.available_width().min(960.0);
    let margin = (ui.available_width() - width) / 2.0;
    ui.horizontal(|ui| {
        ui.add_space(margin);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.label(Text::Display.color(TITLE, p.text));
            ui.add_space(space::S8);
            ui.add(egui::Label::new(Text::Body.color(SUBTITLE, p.text_secondary)).wrap());
            ui.add_space(space::S24);
            divider(ui);
            ui.add_space(space::S24);
            cards(ui, screen, width);
            ui.add_space(space::S32);
            section_label(ui, "Recent");
            ui.add_space(space::S8);
            ui.label(Text::Callout.color(NO_RECENTS, p.text_tertiary));
        });
    });
}

/// The two primary cards, side by side, or stacked when narrow.
fn cards(ui: &mut Ui, screen: &mut StartScreen, width: f32) {
    let columns = if width >= shell::READING_WIDTH { 2 } else { 1 };
    let gap = space::S16;
    let card_width = (width - gap * (columns as f32 - 1.0)) / columns as f32;
    let layout = if columns == 2 {
        Layout::left_to_right(Align::Min)
    } else {
        Layout::top_down(Align::Min)
    };
    ui.with_layout(layout, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
        ui.allocate_ui(egui::vec2(card_width, 0.0), |ui| {
            let new = CardOpts {
                interactive: true,
                accent: true,
                padding: space::S20,
                name: "New project",
            };
            if card(ui, new, |ui| primary_card(ui, Icon::Plus, "New project", NEW_BODY, "create", true))
                .clicked()
            {
                screen.intent = Some(StartIntent::NewProject);
            }
        });
        ui.allocate_ui(egui::vec2(card_width, 0.0), |ui| {
            let open = CardOpts {
                interactive: true,
                padding: space::S20,
                name: "Open a folder",
                ..CardOpts::default()
            };
            if card(ui, open, |ui| {
                primary_card(ui, Icon::Folder, "Open a folder", OPEN_BODY, "choose folder", false);
            })
            .clicked()
            {
                screen.intent = Some(StartIntent::OpenFolder);
            }
        });
    });
}

/// What the New project card says.
const NEW_BODY: &str = "Describe the product in plain language. The creator asks about the \
    stack, risks, and integrations, then scaffolds a tailored project workspace.";

/// What the Open a folder card says.
const OPEN_BODY: &str = "Set up PolyWright in an existing codebase. Nothing in your project \
    changes until you say so.";

/// One primary card's contents: a tile, a tag, the title, a sentence and a
/// footer.
fn primary_card(ui: &mut Ui, icon: Icon, title: &str, body: &str, footer: &str, accent: bool) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        let (tile, _) = ui.allocate_exact_size(egui::Vec2::splat(32.0), egui::Sense::hover());
        let (fill, mark) = if accent {
            (p.accent, p.on_accent)
        } else {
            (p.raised_hover, p.text_secondary)
        };
        ui.painter().rect_filled(tile, 8, fill);
        icons::paint(ui.painter(), tile.shrink(8.0), icon, mark);
        if accent {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                tag(ui, "Project Creator", crate::theme::Tone::Accent);
            });
        }
    });
    ui.add_space(space::S12);
    ui.label(Text::Headline.color(title, p.text));
    ui.add_space(space::S4);
    ui.add(egui::Label::new(Text::Callout.color(body, p.text_secondary)).wrap());
    ui.add_space(space::S16);
    divider(ui);
    ui.add_space(space::S8);
    ui.horizontal(|ui| {
        let hint = if accent { "guided setup" } else { "existing code" };
        ui.label(Text::Mono.color(hint, p.text_tertiary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let color = if accent { p.accent_text } else { p.text_secondary };
            ui.label(Text::Mono.color(format!("{footer} →"), color));
        });
    });
}
