//! The Settings dialog's sections, laid out like a system settings pane:
//! groups of rows on raised cards, each row a label (and a sentence when it
//! needs one) with its control on the right. Changes apply at once; a
//! change the project's service saves shows "Saving…" beside its field and
//! then "Saved".
//!
//! | Section | What it holds |
//! |---|---|
//! | General | appearance, the background chime, the projects folder |
//! | Notifications | whether a desktop notification says when setup finishes or a task needs the user |
//! | Providers & model | each provider: connect it with a key or a sign-in, which one is the default; the model override |
//! | Models & media | find a model for some content: the provider scout looks, and what it finds is connected in Leviath |
//! | This project | name, description, kind, tools and the project's own autonomy |
//! | Workspace | where panel files are kept: in the project, or on this Mac only; in a project that uses git, whether each landed task is committed |
//! | Decisions & autonomy | the user's default autonomy level, explained, and whether agents run commands without asking |
//! | Setup | the full setup checklist |
//! | Advanced | the task runner and where things are stored; in a development build, the debug window, frame timing and sound cues first |
//!
//! The dialog's frame is [`crate::screens::settings`].

pub(crate) mod advanced;
pub(crate) mod agents;
pub(crate) mod autonomy;
pub(crate) mod general;
pub(crate) mod media;
pub(crate) mod model_override;
pub(crate) mod notifications;
pub(crate) mod project;
pub(crate) mod providers;
pub(crate) mod workspace;

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Margin, Ui, vec2};
use polywright_audio::Cue;
use polywright_core::launcher::{LauncherCommand, UserSetup};
use polywright_core::manifest::ProjectManifest;
use polywright_core::worker::split_details;

use super::{Out, UiState, setup_checklist};
use crate::frame_stats::FrameStats;
use crate::icons::{self, Icon};
use crate::model::setup::{NoteKind, SetupState};
use crate::prefs::Prefs;
use crate::screens::settings::SettingsSection;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Banner, CardOpts, banner, card, section_label, spinner};

/// What Settings says while the setup report is on its way.
pub(crate) const WAITING: &str = "Checking your setup…";

/// How long a field says "Saved" after its change was saved, in seconds.
pub(crate) const SAVED_FOR: f64 = 3.0;

/// A field whose change the project's service saves, which shows its own
/// pending and saved states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Field {
    /// The model.
    Model,
    /// The user's default autonomy level.
    DefaultAutonomy,
    /// Whether agents run commands without asking.
    RunWithoutAsking,
    /// This project's configuration.
    ProjectConfig,
    /// Where new panels' files are kept.
    PanelStorage,
    /// Whether each landed task is committed to git.
    CommitLanded,
}

/// What the Settings sections remember between frames in a project window.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct SettingsUi {
    /// The field whose change is being saved.
    pub(crate) pending: Option<Field>,
    /// The field saved last, and when.
    pub(crate) saved: Option<(Field, f64)>,
    /// The provider, by its id, whose form for a new API key is open.
    pub(crate) key_form: Option<String>,
    /// The provider whose key was just sent, whose form closes once it is
    /// stored and stays open when it is refused.
    pub(crate) key_sent: Option<String>,
    /// The key being pasted, by provider id: each form has its own, and it
    /// is forgotten when its form closes. Sent as a `Secret`.
    pub(crate) key_drafts: BTreeMap<String, String>,
}

impl SettingsUi {
    /// `field`'s change was sent: it is saving.
    pub(crate) fn sent(&mut self, field: Field) {
        self.pending = Some(field);
        self.saved = None;
    }

    /// Open `provider`'s key form, closing any other, whose draft is
    /// forgotten.
    pub(crate) fn open_key_form(&mut self, provider: &str) {
        self.close_key_form();
        self.key_form = Some(provider.to_string());
    }

    /// Close the open key form and forget its draft.
    pub(crate) fn close_key_form(&mut self) {
        if let Some(provider) = self.key_form.take() {
            self.key_drafts.remove(&provider);
        }
    }

    /// Settle a pending field once the service has answered: saved, unless
    /// it refused. A key form whose key was stored closes, a caution about
    /// it showing beside its row; one whose key was refused stays open,
    /// with the key, to try again.
    pub(crate) fn settle(&mut self, setup: &SetupState, now: f64) {
        if let Some(provider) = &self.key_sent
            && setup.pending(provider).is_none()
        {
            let refused = setup
                .note(provider)
                .is_some_and(|note| note.kind == NoteKind::Refused);
            if !refused {
                self.close_key_form();
            }
            self.key_sent = None;
        }
        if let Some(field) = self.pending.filter(|_| !setup.saving) {
            self.pending = None;
            if setup.refusal.is_none() {
                self.saved = Some((field, now));
            }
        }
    }

    /// Where `field` stands, at `now`.
    pub(crate) fn status(&self, field: Field, now: f64) -> FieldStatus {
        if self.pending == Some(field) {
            return FieldStatus::Saving;
        }
        match self.saved {
            Some((saved, at)) if saved == field && now - at < SAVED_FOR => FieldStatus::Saved,
            _ => FieldStatus::Idle,
        }
    }
}

/// Where a field's change stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldStatus {
    /// Nothing to say.
    Idle,
    /// Being saved.
    Saving,
    /// Saved a moment ago.
    Saved,
}

/// Where the user's projects folder stands: the folder, and a change of it
/// in flight.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct FolderState {
    /// The folder, once the launcher has said.
    pub(crate) path: Option<PathBuf>,
    /// Whether the folder picker is open for it.
    pub(crate) picking: bool,
    /// Whether a new folder is being saved.
    pub(crate) saving: bool,
    /// When the last change was saved.
    pub(crate) saved_at: Option<f64>,
    /// Why the last change could not be made.
    pub(crate) refusal: Option<String>,
}

impl FolderState {
    /// The launcher said where the folder is: a change in flight is saved.
    pub(crate) fn loaded(&mut self, path: PathBuf, now: f64) {
        self.path = Some(path);
        if self.saving {
            self.saving = false;
            self.saved_at = Some(now);
        }
    }

    /// The picker closed: with a folder chosen, the command that saves it.
    pub(crate) fn picked(&mut self, path: Option<PathBuf>) -> Option<LauncherCommand> {
        self.picking = false;
        let path = path?;
        self.saving = true;
        Some(LauncherCommand::SetProjectsFolder(path))
    }

    /// The change could not be made: say why, until the next try.
    pub(crate) fn refused(&mut self, message: String) {
        self.picking = false;
        self.saving = false;
        self.refusal = Some(message);
    }
}

/// Where PolyWright keeps things, for Advanced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Locations {
    /// The user's settings file.
    pub(crate) settings: Option<PathBuf>,
    /// The recent projects file.
    pub(crate) recents: Option<PathBuf>,
    /// Where the window's preferences are kept.
    pub(crate) window: Option<PathBuf>,
}

impl Locations {
    /// Where `profile` keeps them: the real places, as this system has them,
    /// or a sandbox's own.
    pub(crate) fn for_profile(profile: &polywright_core::profile::Profile) -> Self {
        let window = match profile.storage_file() {
            Some(file) => file.parent().map(std::path::Path::to_path_buf),
            None => eframe::storage_dir(crate::APP_ID),
        };
        Self {
            settings: profile.settings_path(),
            recents: profile.recents_path(),
            window,
        }
    }
}

/// What the sections that are the user's own read and change, with or
/// without a project.
pub(crate) struct UserCtx<'a> {
    /// The user's preferences.
    pub(crate) prefs: &'a mut Prefs,
    /// The projects folder.
    pub(crate) folder: &'a mut FolderState,
    /// Commands for the launcher, sent after the frame.
    pub(crate) launcher: &'a mut Vec<LauncherCommand>,
    /// Frame timing, for Advanced.
    pub(crate) stats: &'a FrameStats,
    /// Whether this is a development build, the only kind whose Advanced
    /// offers the debug window, frame timing and the sound cues.
    pub(crate) dev_build: bool,
    /// Cues to play now, auditioned in Advanced.
    pub(crate) auditioned: &'a mut Vec<Cue>,
    /// Where things are stored.
    pub(crate) locations: &'a Locations,
    /// egui's input time, in seconds.
    pub(crate) now: f64,
    /// Set when the user asks to run first-run setup again.
    pub(crate) setup_again: &'a mut bool,
    /// What the launcher last said the user set up, or `None` before it
    /// has; Decisions & autonomy reads it with no project open.
    pub(crate) setup: Option<&'a mut UserSetup>,
    /// Whether Settings is open over first-run setup, which leaves out
    /// running setup again.
    pub(crate) onboarding: bool,
}

/// What a project window's sections read and change.
pub(crate) struct ProjectCtx<'a, 'o> {
    /// What the project needs, and the setup commands in flight.
    pub(crate) setup: &'a SetupState,
    /// The project's own configuration, once read; `None` when it has none.
    pub(crate) config: Option<&'a ProjectManifest>,
    /// What the window remembers.
    pub(crate) ui_state: &'a mut UiState,
    /// Commands for the project's service.
    pub(crate) out: &'a mut Out<'o>,
}

/// Draw `section` with no project open (or over first-run setup):
/// General, Decisions & autonomy, or Advanced.
pub(crate) fn user_section(ui: &mut Ui, section: SettingsSection, user: &mut UserCtx<'_>) {
    match section {
        SettingsSection::Advanced => advanced::show(ui, user, None),
        SettingsSection::Decisions => autonomy::show_user(ui, user),
        SettingsSection::Notifications => notifications::show(ui, user),
        _ => general::show(ui, user),
    }
}

/// Draw `section` in a project window.
pub(crate) fn project_section(
    ui: &mut Ui,
    section: SettingsSection,
    user: &mut UserCtx<'_>,
    project: &mut ProjectCtx<'_, '_>,
) {
    let now = user.now;
    project.ui_state.settings.settle(project.setup, now);
    match section {
        SettingsSection::General => general::show(ui, user),
        SettingsSection::Notifications => notifications::show(ui, user),
        SettingsSection::Advanced => advanced::show(ui, user, Some(project)),
        SettingsSection::Model => providers::show(ui, project, now),
        SettingsSection::Media => media::show(ui, project),
        SettingsSection::Project => project::show(ui, project, now),
        SettingsSection::Workspace => workspace::show(ui, project, now),
        SettingsSection::Decisions => autonomy::show(ui, project, now),
        SettingsSection::Setup => {
            setup_checklist::show(
                ui,
                setup_checklist::Variant::fitting(ui.available_width()),
                project.setup,
                project.ui_state,
                project.out,
            );
        }
    }
}

/// A group of rows: an optional small heading, then a card holding `add`'s
/// rows, separated by [`row_divider`].
pub(crate) fn group(ui: &mut Ui, title: Option<&str>, add: impl FnOnce(&mut Ui)) {
    group_boxed(ui, title, Box::new(add));
}

/// [`group`], drawn once for every kind of contents.
fn group_boxed(ui: &mut Ui, title: Option<&str>, add: Box<dyn FnOnce(&mut Ui) + '_>) {
    if let Some(title) = title {
        ui.add_space(space::S4);
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(space::S4 as i8, 0))
            .show(ui, |ui| section_label(ui, title));
        ui.add_space(space::S8);
    }
    let opts = CardOpts {
        padding: 0.0,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
    ui.add_space(space::S20);
}

/// One row of a group: `label`, with `note` under it when there is one, and
/// `control` on the right.
pub(crate) fn row(ui: &mut Ui, label: &str, note: Option<&str>, control: impl FnOnce(&mut Ui)) {
    row_boxed(ui, label, note, Box::new(control));
}

/// [`row`], drawn once for every kind of contents.
fn row_boxed(ui: &mut Ui, label: &str, note: Option<&str>, control: Box<dyn FnOnce(&mut Ui) + '_>) {
    let p = colors(ui);
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // The control takes the room it needs on the right; the words
            // wrap in what is left.
            egui::containers::Sides::new()
                .shrink_left()
                .wrap()
                .height(28.0)
                .spacing(space::S16)
                .show(
                    ui,
                    |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = space::S2;
                            ui.label(Text::Body.color(label, p.text));
                            if let Some(note) = note {
                                let text = Text::Caption.color(note, p.text_tertiary);
                                ui.add(egui::Label::new(text).wrap());
                            }
                        });
                    },
                    control,
                );
        });
}

/// A row that holds a whole-width control under its label, such as a text
/// field.
pub(crate) fn wide_row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    wide_row_boxed(ui, label, Box::new(add));
}

/// [`wide_row`], drawn once for every kind of contents.
fn wide_row_boxed(ui: &mut Ui, label: &str, add: Box<dyn FnOnce(&mut Ui) + '_>) {
    let p = colors(ui);
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = space::S8;
            ui.label(Text::Callout.color(label, p.text_secondary));
            add(ui);
        });
}

/// The hairline between two rows of a group, inset from the card's left.
pub(crate) fn row_divider(ui: &mut Ui) {
    let p = colors(ui);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), egui::Sense::hover());
    ui.painter().hline(
        (rect.left() + space::S16)..=rect.right(),
        rect.center().y,
        egui::Stroke::new(1.0, p.hairline),
    );
}

/// A sentence above or below a group, in the tertiary color.
pub(crate) fn note(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S4 as i8, 0))
        .show(ui, |ui| {
            ui.add(egui::Label::new(Text::Callout.color(text, p.text_secondary)).wrap());
        });
}

/// "Saving…" with a spinner, or "Saved" with a check, beside a field; and
/// a frame later, when "Saved" should fade.
pub(crate) fn field_status(ui: &mut Ui, status: FieldStatus) {
    let p = colors(ui);
    match status {
        FieldStatus::Idle => {}
        FieldStatus::Saving => {
            ui.label(Text::Caption.color("Saving…", p.text_tertiary));
            spinner(ui, 12.0);
        }
        FieldStatus::Saved => {
            ui.label(Text::Caption.color("Saved", p.success));
            icons::show(ui, Icon::Check, 12.0, p.success);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(SAVED_FOR));
        }
    }
}

/// Why the last change was refused, in a calm red banner: the plain
/// sentence, and any technical detail behind Details.
pub(crate) fn refusal(ui: &mut Ui, text: &str) {
    let (text, details) = split_details(text);
    banner(ui, Banner::new(Tone::Danger, text).details(details));
    ui.add_space(space::S12);
}
