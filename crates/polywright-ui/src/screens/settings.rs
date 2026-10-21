//! The Settings dialog: a modal over the window with a list of sections on
//! the left and the chosen section on the right. It opens from the menu bar
//! (PolyWright > Settings…, Cmd+, on macOS; File > Settings…, Ctrl+,
//! elsewhere) and from contextual links such as "Connect", at the right
//! section. It closes the way the platform's windows do, with the close
//! control of [`dialog_close`] (the traffic lights at the top left on macOS,
//! over the list of sections), and with Escape or a click outside. Changes
//! apply at once.
//!
//! The shell draws it over whichever screen the window shows: on the start
//! page only the sections that are the user's own are offered. Each section
//! is drawn by [`crate::views::settings_view`].

use eframe::egui::{self, Id, Margin, Ui, vec2};

use crate::icons::Icon;
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{CloseStyle, NavItem, dialog_close, nav_row};

/// The dialog's size, in points.
pub(crate) const SIZE: egui::Vec2 = vec2(780.0, 560.0);

/// The width of the list of sections.
pub(crate) const LIST_WIDTH: f32 = 228.0;

/// What the close button is called.
pub(crate) const CLOSE: &str = "Close Settings";

/// A section of Settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SettingsSection {
    /// Appearance, sound and the projects folder.
    #[default]
    General,
    /// Desktop notifications while PolyWright is in the background.
    Notifications,
    /// The model and its key.
    Model,
    /// Which models read and make each kind of content, for every project:
    /// the user's own routing table.
    Media,
    /// This project's own configuration: name, description, kind, tools.
    Project,
    /// Which models read and make each kind of content in this project:
    /// its routing table, with the automatic choices made for it.
    ProjectMedia,
    /// Where generated panels' files are kept.
    Workspace,
    /// The user's default autonomy.
    Decisions,
    /// What the project needs: the setup checklist.
    Setup,
    /// The debug window, frame timing, cues, the task runner's details and
    /// where things are stored.
    Advanced,
}

impl SettingsSection {
    /// Every section, in the order the list shows them.
    pub const ALL: [Self; 10] = [
        Self::General,
        Self::Notifications,
        Self::Model,
        Self::Media,
        Self::Project,
        Self::ProjectMedia,
        Self::Workspace,
        Self::Decisions,
        Self::Setup,
        Self::Advanced,
    ];

    /// The sections that are the user's own, offered on the start page and
    /// over first-run setup.
    pub const USER: [Self; 4] = [
        Self::General,
        Self::Notifications,
        Self::Decisions,
        Self::Advanced,
    ];

    /// What the list calls it.
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Notifications => "Notifications",
            Self::Model => "Model",
            Self::Media => "Models & media",
            Self::Project => "This project",
            Self::ProjectMedia => "Project models",
            Self::Workspace => "Workspace",
            Self::Decisions => "Decisions & autonomy",
            Self::Setup => "Setup",
            Self::Advanced => "Advanced",
        }
    }

    /// What a panel's `open` request calls it, one of
    /// [`polywright_core::pipe_catalog::SETTINGS_SECTIONS`].
    pub(crate) fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Notifications => "notifications",
            Self::Model => "model",
            Self::Media => "media",
            Self::Project => "project",
            Self::ProjectMedia => "project-media",
            Self::Workspace => "workspace",
            Self::Decisions => "decisions",
            Self::Setup => "setup",
            Self::Advanced => "advanced",
        }
    }

    /// The section a panel's `open` request calls `slug`.
    pub(crate) fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.slug() == slug)
    }

    /// The section's icon in the list.
    fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Gear,
            Self::Notifications => Icon::Bell,
            Self::Model => Icon::Chat,
            Self::Media => Icon::Picture,
            Self::Project => Icon::Folder,
            Self::ProjectMedia => Icon::Cube,
            Self::Workspace => Icon::Panel,
            Self::Decisions => Icon::Book,
            Self::Setup => Icon::Check,
            Self::Advanced => Icon::Bug,
        }
    }
}

/// Show the dialog while `open` holds a section, offering `sections`, with
/// `body` drawing the chosen one. Closing it clears `open`.
pub(crate) fn show(
    ui: &Ui,
    open: &mut Option<SettingsSection>,
    sections: &[SettingsSection],
    body: &mut dyn FnMut(&mut Ui, SettingsSection),
) {
    let Some(mut current) = *open else {
        return;
    };
    if !sections.contains(&current) {
        current = sections[0];
    }
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.overlay)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow);
    let mut close = false;
    let response = egui::Modal::new(Id::unique("polywright-settings"))
        .frame(frame)
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            let room = ui.ctx().content_rect().size() - vec2(space::S24, space::S24);
            let size = SIZE.min(room);
            ui.set_min_size(size);
            ui.set_max_size(size);
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal_top(|ui| {
                list(ui, sections, &mut current);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    header(ui, current);
                    egui::ScrollArea::vertical()
                        .id_salt(("polywright-settings-section", current))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::NONE
                                .inner_margin(Margin {
                                    left: space::S32 as i8,
                                    right: space::S32 as i8,
                                    top: space::S4 as i8,
                                    bottom: space::S24 as i8,
                                })
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    body(ui, current);
                                });
                        });
                });
            });
            close = dialog_close(ui, ui.min_rect(), CLOSE).clicked();
        });
    *open = (!close && !response.should_close()).then_some(current);
}

/// The section's title. The close control floats over the dialog's corner,
/// so the title keeps the same place on every platform.
fn header(ui: &mut Ui, current: SettingsSection) {
    let p = colors(ui);
    egui::Frame::NONE
        .inner_margin(Margin {
            left: space::S32 as i8,
            right: space::S16 as i8,
            top: space::S20 as i8,
            bottom: space::S16 as i8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(Text::Title.color(current.label(), p.text));
        });
}

/// The list of sections on the dialog's left.
fn list(ui: &mut Ui, sections: &[SettingsSection], current: &mut SettingsSection) {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.sidebar)
        .corner_radius(egui::CornerRadius {
            nw: radius::DIALOG,
            sw: radius::DIALOG,
            ne: 0,
            se: 0,
        })
        .inner_margin(Margin::same(space::S12 as i8));
    let response = frame.show(ui, |ui| {
        ui.set_width(LIST_WIDTH - 2.0 * space::S12);
        ui.set_min_height(ui.available_height());
        ui.vertical(|ui| sections_list(ui, sections, current));
    });
    let edge = response.response.rect;
    ui.painter().vline(
        edge.right(),
        edge.y_range(),
        egui::Stroke::new(1.0, p.hairline),
    );
}

/// The section rows, top to bottom.
fn sections_list(ui: &mut Ui, sections: &[SettingsSection], current: &mut SettingsSection) {
    let p = colors(ui);
    ui.spacing_mut().item_spacing.y = space::S2;
    // On macOS the traffic lights sit over the list's top, as in System
    // Settings, so the list starts below them.
    let style = CloseStyle::for_os(ui.ctx().os());
    let top = if style.leading() {
        style.reach() + space::S8
    } else {
        space::S12
    };
    ui.add_space(top);
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S8 as i8, 0))
        .show(ui, |ui| {
            ui.label(Text::Label.color("Settings", p.text_tertiary))
        });
    ui.add_space(space::S8);
    for &section in sections {
        let item = NavItem {
            label: section.label(),
            selected: *current == section,
            icon: Some(section.icon()),
            ..NavItem::default()
        };
        if nav_row(ui, item).clicked() {
            *current = section;
        }
    }
}
