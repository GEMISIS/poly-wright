//! The start page: what a window shows before it holds a project.
//!
//! A functional placeholder, wired to the launcher: the header, the title
//! block, the two primary cards (New project opens a small name form; Open
//! a folder opens the system's folder picker), the recent projects, and the
//! launcher's refusals in plain words. The page queues [`LauncherCommand`]s
//! in [`StartScreen::outbox`]; the shell sends them, and applies what the
//! launcher answers with [`StartScreen::apply`].

use std::path::PathBuf;

use eframe::egui::{self, Align, Layout, Ui, vec2};
use polywright_core::launcher::{
    CardStatus, LauncherCommand, LauncherEvent, PickPurpose, ProjectCard,
};

use super::ShellCtx;
use super::settings::SettingsSection;
use crate::format::truncate_middle;
use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, colors, shell, space};
use crate::views::settings_view;
use crate::widgets::indicator::initials;
use crate::widgets::{
    Button, CardOpts, card, divider, monogram, section_label, skeleton, tag, text_field,
};

/// The page's title.
pub(crate) const TITLE: &str = "What do you want to work on?";

/// The line under the title.
pub(crate) const SUBTITLE: &str = "Open one focused project window, or start with the Project \
    Creator and let it shape a new workspace around what you’re building.";

/// What the Recent section says before there are recent projects.
pub(crate) const NO_RECENTS: &str = "Your recent projects will appear here.";

/// What the Recent section says while the recents load.
pub(crate) const LOADING: &str = "Loading your recent projects…";

/// The start page's state.
#[derive(Debug, Default)]
pub(crate) struct StartScreen {
    /// The recent projects, most recent first, or `None` while they load.
    pub(crate) recents: Option<Vec<ProjectCard>>,
    /// Where new projects are created.
    pub(crate) projects_folder: Option<PathBuf>,
    /// The New project form's name, while the form is open.
    pub(crate) new_name: Option<String>,
    /// The launcher's last refusal, in plain words.
    pub(crate) refusal: Option<String>,
    /// Whether a project is being opened or created.
    pub(crate) opening: bool,
    /// Commands for the launcher, sent after the frame.
    pub(crate) outbox: Vec<LauncherCommand>,
}

impl StartScreen {
    /// A fresh start page, asking for the recent projects; with the New
    /// project form open when `new_project` asks for it.
    pub(crate) fn new(new_project: bool) -> Self {
        Self {
            new_name: new_project.then(String::new),
            outbox: vec![LauncherCommand::LoadRecents],
            ..Self::default()
        }
    }

    /// Apply what the launcher answered. A chosen folder to open is asked
    /// for; an opened project is left to the shell.
    pub(crate) fn apply(&mut self, event: LauncherEvent) {
        match event {
            LauncherEvent::Recents(cards) => self.recents = Some(cards),
            LauncherEvent::Defaults { projects_folder } => {
                self.projects_folder = Some(projects_folder);
            }
            LauncherEvent::FolderPicked {
                purpose: PickPurpose::OpenProject,
                path: Some(path),
            } => self.open(path),
            LauncherEvent::FolderPicked { .. } | LauncherEvent::ProjectOpened { .. } => {}
            LauncherEvent::Refused { message, .. } => {
                self.opening = false;
                self.refusal = Some(message);
            }
        }
    }

    /// Ask the launcher to open the project at `path`.
    fn open(&mut self, path: PathBuf) {
        self.opening = true;
        self.refusal = None;
        self.outbox.push(LauncherCommand::OpenProject(path));
    }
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
            if let Some(refusal) = &screen.refusal {
                ui.add(egui::Label::new(Text::Callout.color(refusal, p.danger)).wrap());
                ui.add_space(space::S12);
            }
            cards(ui, screen, width);
            if screen.new_name.is_some() {
                ui.add_space(space::S16);
                new_project_form(ui, screen);
            }
            ui.add_space(space::S32);
            section_label(ui, "Recent");
            ui.add_space(space::S8);
            recents(ui, screen);
        });
    });
}

/// Lay `count` cards out in columns as wide as `width` allows, two at most.
fn columns(width: f32) -> usize {
    if width >= shell::READING_WIDTH { 2 } else { 1 }
}

/// The two primary cards, side by side, or stacked when narrow.
fn cards(ui: &mut Ui, screen: &mut StartScreen, width: f32) {
    let columns = columns(width);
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
            if card(ui, new, |ui| {
                primary_card(ui, Icon::Plus, "New project", NEW_BODY, "create", true)
            })
            .clicked()
            {
                screen.new_name = Some(String::new());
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
                primary_card(
                    ui,
                    Icon::Folder,
                    "Open a folder",
                    OPEN_BODY,
                    "choose folder",
                    false,
                );
            })
            .clicked()
            {
                screen.refusal = None;
                screen
                    .outbox
                    .push(LauncherCommand::PickFolder(PickPurpose::OpenProject));
            }
        });
    });
}

/// The New project form: a name, where it goes, and Create.
fn new_project_form(ui: &mut Ui, screen: &mut StartScreen) {
    let p = colors(ui);
    let folder = screen.projects_folder.clone();
    let mut create = None;
    let mut cancel = false;
    card(ui, CardOpts::default(), |ui| {
        ui.label(Text::Headline.color("Name your project", p.text));
        ui.add_space(space::S8);
        let name = screen.new_name.get_or_insert_with(String::new);
        text_field(ui, name, "Project name", "Northstar");
        ui.add_space(space::S4);
        let place = match &folder {
            Some(folder) => format!("In {}", truncate_middle(&folder.display().to_string(), 60)),
            None => "Finding your projects folder…".to_string(),
        };
        ui.label(Text::Mono.color(place, p.text_tertiary));
        ui.add_space(space::S12);
        let trimmed = name.trim().to_string();
        ui.horizontal(|ui| {
            let ready = !trimmed.is_empty() && folder.is_some() && !screen.opening;
            let button = Button::primary("Create project")
                .loading(screen.opening)
                .enabled(ready);
            if button.show(ui).clicked() {
                create = folder.clone().map(|parent| (parent, trimmed.clone()));
            }
            if Button::ghost("Cancel").show(ui).clicked() {
                cancel = true;
            }
        });
    });
    if let Some((parent, name)) = create {
        screen.opening = true;
        screen.refusal = None;
        screen
            .outbox
            .push(LauncherCommand::CreateProject { parent, name });
    }
    if cancel {
        screen.new_name = None;
    }
}

/// The recent projects: loading, none yet, or a card for each.
fn recents(ui: &mut Ui, screen: &mut StartScreen) {
    let p = colors(ui);
    let Some(cards) = &screen.recents else {
        ui.label(Text::Callout.color(LOADING, p.text_tertiary));
        for _ in 0..2 {
            skeleton(ui, vec2(ui.available_width(), 56.0));
            ui.add_space(space::S8);
        }
        return;
    };
    if cards.is_empty() {
        ui.label(Text::Callout.color(NO_RECENTS, p.text_tertiary));
        return;
    }
    let mut chosen = None;
    for recent in cards {
        if recent_card(ui, recent).clicked() {
            chosen = Some(recent.path.clone());
        }
        ui.add_space(space::S8);
    }
    if let Some(path) = chosen {
        screen.open(path);
    }
}

/// How a recent project stands, in words and tone.
pub(crate) fn card_status(status: &CardStatus) -> (&str, Tone) {
    match status {
        CardStatus::Ready => ("ready", Tone::Success),
        CardStatus::NotSetUp => ("not set up yet", Tone::Warning),
        CardStatus::Missing => ("folder missing", Tone::Danger),
        CardStatus::Unreadable(why) => (why.as_str(), Tone::Danger),
    }
}

/// One recent project's card.
fn recent_card(ui: &mut Ui, recent: &ProjectCard) -> egui::Response {
    let p = colors(ui);
    let name = format!("Open {}", recent.name);
    let opts = CardOpts {
        interactive: true,
        padding: space::S12,
        name: &name,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.horizontal(|ui| {
            monogram(ui, &initials(&recent.name), &recent.name, 32.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(Text::BodyStrong.color(&recent.name, p.text));
                let path = recent.path.display().to_string();
                ui.label(Text::Mono.color(truncate_middle(&path, 60), p.text_tertiary));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (words, tone) = card_status(&recent.status);
                tag(ui, words, tone);
                if let Some(kind) = &recent.kind {
                    tag(ui, kind, Tone::Neutral);
                }
            });
        });
    })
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
                tag(ui, "Project Creator", Tone::Accent);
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
        let hint = if accent {
            "guided setup"
        } else {
            "existing code"
        };
        ui.label(Text::Mono.color(hint, p.text_tertiary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let color = if accent {
                p.accent_text
            } else {
                p.text_secondary
            };
            ui.label(Text::Mono.color(format!("{footer} →"), color));
        });
    });
}
