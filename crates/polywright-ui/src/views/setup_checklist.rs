//! The setup checklist: one calm surface for what a project needs before the
//! Project Agent and its specialists can work, replacing the stacked setup
//! banners.
//!
//! | Item | Ready | Not ready | Action |
//! |---|---|---|---|
//! | Model connection | Connected | The Project Agent needs an API key… | Connect (Settings > Model) |
//! | Task runner | Ready | Specialists need the task runner… | Learn how (leviath.dev) |
//! | Version control (optional) | Ready | Not used: optional, not needed… | Make it a repository (confirmed) |
//! | Project configuration | Saved with the project | PolyWright keeps panels and preferences… | Set up project |
//! | Specialist models (only while Leviath's preference leaves Meta out) | — | Specialists can't use your Meta key yet… | Let specialists use Meta (confirmed) |
//!
//! A one-line summary leads ("2 of 3 ready — connect a model to start
//! talking with the Project Agent."). Only the first row that is not ready
//! offers its action as the primary button; the others are secondary. The
//! technical words (where a key was looked for, install hints, paths) wait
//! in each row's collapsed Details. Rows still being checked show a
//! skeleton, never "Unknown".
//!
//! Version control is never required, nor recommended out of habit: a
//! folder without it is not "not ready". Its row says it is optional and
//! offers to set git up, as a secondary action; the Project Creator asks
//! about it when a project's evidence calls for it. It is listed only for a
//! project it suits (`SetupReport::show_version_control`): one already in a
//! repository, or whose work is code. A film edit or a manuscript never
//! sees it.
//!
//! Two variants, one entry point, [`show`] (or [`Variant::fitting`] to
//! choose by the space there is):
//!
//! - [`Variant::Compact`]: the summary and key/value rows with a small link
//!   for each action, for a status card such as Project start's (the host
//!   draws the card and its label);
//! - [`Variant::Full`]: the summary and a card of rows with buttons and
//!   Details, for Settings > Setup and inline in the set-up flows.

use eframe::egui::{self, Align, Layout, Margin, OpenUrl, Rect, Response, Ui, Vec2, vec2};
use polywright_core::Command;
use polywright_core::setup::{BackendStatus, SetupReport};

use super::settings_view::model::origin_text;
use super::{Confirm, Out, UiState};
use crate::icons::{self, Icon};
use crate::model::setup::{SetupState, git_detail};
use crate::screens::settings::SettingsSection;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{
    self, Button, CardOpts, Size, card, disclosure, key_value, link, skeleton, spinner,
};

/// Where "Learn how" goes for the task runner.
pub(crate) const RUNNER_URL: &str = "https://leviath.dev";

/// What the summary says while nothing has been checked yet.
pub(crate) const CHECKING: &str = "Checking what this project needs…";

/// What the summary says when everything is ready.
pub(crate) const ALL_SET: &str = "All set — everything this project needs is ready.";

/// What making the folder a repository asks first.
pub(crate) const GIT_CONFIRM: &str = "This turns the folder into a git repository and records \
    everything in it as the first commit. It can’t be undone from PolyWright.";

/// What letting specialists use Meta asks first.
pub(crate) const META_CONFIRM: &str = "This adds Meta to the end of your Leviath provider \
    preference, so the providers you already put first still come first wherever they serve a \
    model. It changes your Leviath setup, which PolyWright can’t undo for you.";

/// The action that lets specialists use Meta, and its confirmation.
pub(crate) const LET_SPECIALISTS_USE_META: &str = "Let specialists use Meta";

/// Which checklist to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Variant {
    /// Key/value rows with small links, for a status card.
    Compact,
    /// A card of rows with buttons and Details, for Settings and the set-up
    /// flows.
    Full,
}

/// The narrowest space the full checklist's rows fit in: a row's words and
/// its button side by side.
pub(crate) const FULL_FROM: f32 = 440.0;

impl Variant {
    /// The checklist that fits in `width` points: the full one where its
    /// rows fit, the compact one where they would crowd.
    pub(crate) fn fitting(width: f32) -> Self {
        if width >= FULL_FROM {
            Self::Full
        } else {
            Self::Compact
        }
    }
}

/// One thing the project needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Item {
    /// The model's API key.
    Model,
    /// The task runner specialists run on.
    TaskRunner,
    /// A git repository for reversible changes.
    VersionControl,
    /// The project's own configuration, kept with its code.
    ProjectConfig,
    /// Whether specialists can run on the user's Meta key: listed only while
    /// Leviath's provider preference leaves Meta out.
    Specialists,
}

impl Item {
    /// Every item always listed, in the order to fix them.
    pub(crate) const ALL: [Self; 4] = [
        Self::Model,
        Self::TaskRunner,
        Self::VersionControl,
        Self::ProjectConfig,
    ];

    /// What the row is called.
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Model => "Model connection",
            Self::TaskRunner => "Task runner",
            Self::VersionControl => "Version control",
            Self::ProjectConfig => "Project configuration",
            Self::Specialists => "Specialist models",
        }
    }

    /// Why it matters, said when it is not ready.
    pub(crate) fn why(self) -> &'static str {
        match self {
            Self::Model => "The Project Agent needs an API key to talk with you.",
            Self::TaskRunner => "Specialists need the task runner to make changes in your project.",
            Self::VersionControl => {
                "Optional. PolyWright doesn’t need it; the Project Creator asks about it when \
                 your project calls for it."
            }
            Self::ProjectConfig => {
                "PolyWright keeps panels and preferences with your code so they travel with it."
            }
            Self::Specialists => {
                "Specialists can’t use your Meta key yet: Leviath only runs them on the \
                 providers it prefers, and Meta isn’t one of them."
            }
        }
    }

    /// The action that fixes it.
    pub(crate) fn action(self) -> &'static str {
        match self {
            Self::Model => "Connect",
            Self::TaskRunner => "Learn how",
            Self::VersionControl => "Make it a repository",
            Self::ProjectConfig => "Set up project",
            Self::Specialists => LET_SPECIALISTS_USE_META,
        }
    }

    /// The summary's next step when this is the first item not ready.
    pub(crate) fn step(self) -> &'static str {
        match self {
            Self::Model => "connect a model to start talking with the Project Agent.",
            Self::TaskRunner => "set up the task runner so specialists can make changes.",
            Self::VersionControl => "set up version control, if you want it.",
            Self::ProjectConfig => {
                "set up the project so its panels and preferences travel with it."
            }
            Self::Specialists => "let specialists use your Meta key.",
        }
    }

    /// What its action asks first, for a one-way door: the confirmation it
    /// waits on, and the words of the question.
    fn confirmation(self) -> Option<(Confirm, widgets::Confirm<'static>)> {
        match self {
            Self::VersionControl => Some((
                Confirm::InitGit,
                widgets::Confirm {
                    title: "Make this folder a repository?",
                    body: GIT_CONFIRM,
                    confirm: "Make it a repository",
                    destructive: false,
                },
            )),
            Self::Specialists => Some((
                Confirm::PreferMeta,
                widgets::Confirm {
                    title: "Let specialists use Meta?",
                    body: META_CONFIRM,
                    confirm: LET_SPECIALISTS_USE_META,
                    destructive: false,
                },
            )),
            Self::Model | Self::TaskRunner | Self::ProjectConfig => None,
        }
    }
}

/// Where a row stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowState {
    /// Not checked yet.
    Loading,
    /// Ready.
    Ready,
    /// Not ready; the row offers its action.
    NotReady,
    /// Not set up, and not needed: the row offers its action, quietly.
    Optional,
    /// Its action is under way.
    Working,
}

/// One row of the checklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    /// What it is about.
    pub(crate) item: Item,
    /// Where it stands.
    pub(crate) state: RowState,
    /// Its status in a word or two, such as `Connected` or `Not a repository`.
    pub(crate) value: &'static str,
    /// The technical details, for the row's Details; empty while it is
    /// being checked.
    pub(crate) details: String,
}

/// The checklist's rows for `setup`, in order.
pub(crate) fn rows(setup: &SetupState) -> Vec<Row> {
    let Some(report) = &setup.report else {
        return Item::ALL
            .into_iter()
            .map(|item| Row {
                item,
                state: RowState::Loading,
                value: "",
                details: String::new(),
            })
            .collect();
    };
    let mut rows = vec![
        model_row(report, setup.saving_key),
        runner_row(&report.backend),
    ];
    rows.extend(git_row(report, setup.initializing_git));
    rows.push(config_row(report.project_state, setup.initializing_state));
    rows.extend(specialists_row(report, setup.preferring_meta));
    rows
}

/// The specialists' row, while Leviath's provider preference leaves Meta
/// out.
fn specialists_row(report: &SetupReport, preferring: bool) -> Option<Row> {
    let preference = report.meta_preference.left_out()?;
    let (state, value) = match preferring {
        true => (RowState::Working, "Adding Meta…"),
        false => (RowState::NotReady, "Can’t use Meta yet"),
    };
    Some(Row {
        item: Item::Specialists,
        state,
        value,
        details: preference_details(preference),
    })
}

/// What Leviath's provider preference is, for the specialists' row: the
/// providers it names, or a sentence naming none when every one it prefers
/// is one PolyWright does not show.
pub(crate) fn preference_details(preference: &[String]) -> String {
    match preference {
        [] => "Specialists use providers PolyWright does not offer. Meta goes at the end, so \
               your own order still comes first."
            .to_string(),
        names => format!(
            "Leviath runs a specialist’s model on the first of these providers that serves it: \
             {}. Meta goes at the end, so your own order still comes first.",
            names.join(", ")
        ),
    }
}

/// The model connection's row.
fn model_row(report: &SetupReport, saving: bool) -> Row {
    let found = report.credentials.found.as_ref();
    let mut details = origin_text(found);
    if !report.credentials.detail.is_empty() {
        details = format!("{details}. {}", report.credentials.detail);
    }
    let (state, value) = match (found, saving) {
        (_, true) => (RowState::Working, "Connecting…"),
        (Some(_), false) => (RowState::Ready, "Connected"),
        (None, false) => (RowState::NotReady, "Not connected"),
    };
    Row {
        item: Item::Model,
        state,
        value,
        details,
    }
}

/// The task runner's row.
fn runner_row(backend: &BackendStatus) -> Row {
    let (state, value, details) = match backend {
        BackendStatus::Unknown => (RowState::Loading, "", String::new()),
        BackendStatus::Ready { version } => (
            RowState::Ready,
            "Ready",
            format!("Specialists run on Leviath ({version})."),
        ),
        BackendStatus::NotInstalled { hint } => (
            RowState::NotReady,
            "Not installed",
            format!("Specialists run on Leviath, which isn’t installed. {hint}"),
        ),
        BackendStatus::NeedsAttention { problem, remedy } => (
            RowState::NotReady,
            "Needs attention",
            format!("{problem} {remedy}"),
        ),
    };
    Row {
        item: Item::TaskRunner,
        state,
        value,
        details,
    }
}

/// Version control's row, for a project it suits: one already in a
/// repository, or whose work is code. A film edit or a manuscript with no
/// repository has none.
fn git_row(report: &SetupReport, initializing: bool) -> Option<Row> {
    let (state, value) = match (report.git_repo, initializing) {
        (_, true) => (RowState::Working, "Making it a repository…"),
        (true, false) => (RowState::Ready, "Ready"),
        (false, false) if report.show_version_control => (RowState::Optional, "Not used"),
        (false, false) => return None,
    };
    Some(Row {
        item: Item::VersionControl,
        state,
        value,
        details: git_detail(report),
    })
}

/// The project configuration's row.
fn config_row(present: bool, initializing: bool) -> Row {
    let (state, value) = match (present, initializing) {
        (_, true) => (RowState::Working, "Setting up…"),
        (true, false) => (RowState::Ready, "Saved with the project"),
        (false, false) => (RowState::NotReady, "Not set up"),
    };
    Row {
        item: Item::ProjectConfig,
        state,
        value,
        details: "Kept in the project’s .polywright folder: project.toml and workspace.yaml."
            .to_string(),
    }
}

/// The one-line summary of `rows`, such as `2 of 3 ready — connect a model
/// to start talking with the Project Agent.` Optional rows count neither
/// way.
pub(crate) fn summary(rows: &[Row]) -> String {
    let needed = rows
        .iter()
        .filter(|row| row.state != RowState::Optional)
        .count();
    let ready = rows
        .iter()
        .filter(|row| row.state == RowState::Ready)
        .count();
    let first = rows.iter().find(|row| row.state == RowState::NotReady);
    let checking = rows.iter().any(|row| row.state == RowState::Loading);
    match (first, checking) {
        (Some(row), _) => format!("{ready} of {needed} ready — {}", row.item.step()),
        (None, true) if ready == 0 => CHECKING.to_string(),
        (None, true) => format!("{ready} of {needed} ready — checking the rest…"),
        (None, false) if ready == needed => ALL_SET.to_string(),
        (None, false) => format!("{ready} of {needed} ready — finishing setup…"),
    }
}

/// Whether a row offers its action: it is not ready, or it is optional.
fn offers(state: RowState) -> bool {
    matches!(state, RowState::NotReady | RowState::Optional)
}

/// Draw the checklist for `setup` as `variant`. Its actions open Settings
/// (through `ui_state.open_settings`), open the task runner's site, ask to
/// confirm making the folder a repository (through `ui_state.confirm`), or
/// send the command (through `out`).
pub(crate) fn show(
    ui: &mut Ui,
    variant: Variant,
    setup: &SetupState,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let rows = rows(setup);
    let primary = rows
        .iter()
        .find(|row| row.state == RowState::NotReady)
        .map(|row| row.item);
    let mut chosen = None;
    let check = match variant {
        Variant::Compact => {
            compact(ui, &rows, ui_state, &mut chosen);
            false
        }
        Variant::Full => full(ui, setup, &rows, primary, ui_state, &mut chosen),
    };
    if check {
        out.outbox.push(Command::LoadSetup);
    }
    match chosen {
        Some(Item::Model) => ui_state.open_settings = Some(SettingsSection::Model),
        Some(Item::TaskRunner) => ui.ctx().open_url(OpenUrl::new_tab(RUNNER_URL)),
        Some(Item::VersionControl) => out.outbox.push(Command::InitGit),
        Some(Item::ProjectConfig) => out.outbox.push(Command::InitProjectState),
        Some(Item::Specialists) => out.outbox.push(Command::LetSpecialistsUseMeta),
        None => {}
    }
}

/// The compact checklist: the summary, then key/value rows.
fn compact(ui: &mut Ui, rows: &[Row], ui_state: &mut UiState, chosen: &mut Option<Item>) {
    let p = colors(ui);
    let text = Text::Caption.color(summary(rows), p.text_tertiary);
    ui.add(egui::Label::new(text).wrap());
    ui.add_space(space::S4);
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            hairline(ui, 0.0);
        }
        compact_row(ui, row);
        if offers(row.state) {
            let action = link(ui, row.item.action());
            act(&action, row.item, ui_state, chosen);
            ui.add_space(space::S4);
        }
    }
}

/// A compact row: what it is, and its status in its tone; a skeleton while
/// it is checked.
fn compact_row(ui: &mut Ui, row: &Row) {
    let p = colors(ui);
    let tone = match row.state {
        RowState::Loading => {
            ui.horizontal(|ui| {
                ui.set_min_height(32.0);
                ui.label(Text::Callout.color(row.item.title(), p.text_secondary));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    skeleton(ui, vec2(96.0, 12.0));
                });
            });
            return;
        }
        RowState::Ready => Tone::Success,
        RowState::Working => Tone::Info,
        RowState::NotReady => Tone::Warning,
        RowState::Optional => Tone::Neutral,
    };
    key_value(ui, row.item.title(), row.value, tone);
}

/// The full checklist: the summary, a card of rows, and Check again, which
/// it returns.
fn full(
    ui: &mut Ui,
    setup: &SetupState,
    rows: &[Row],
    primary: Option<Item>,
    ui_state: &mut UiState,
    chosen: &mut Option<Item>,
) -> bool {
    let p = colors(ui);
    ui.add(egui::Label::new(Text::Body.color(summary(rows), p.text_secondary)).wrap());
    ui.add_space(space::S12);
    if let Some(why) = &setup.refusal {
        super::settings_view::refusal(ui, why);
    }
    let opts = CardOpts {
        padding: 0.0,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (index, row) in rows.iter().enumerate() {
            if index > 0 {
                hairline(ui, space::S16 + 28.0 + space::S12);
            }
            full_row(ui, row, primary == Some(row.item), ui_state, chosen);
        }
    });
    ui.add_space(space::S8);
    Button::ghost("Check again")
        .size(Size::Small)
        .loading(setup.loading)
        .show(ui)
        .clicked()
}

/// One row of the full checklist.
fn full_row(
    ui: &mut Ui,
    row: &Row,
    primary: bool,
    ui_state: &mut UiState,
    chosen: &mut Option<Item>,
) {
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                glyph(ui, row.state);
                ui.add_space(space::S12 - ui.spacing().item_spacing.x);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    row_action(ui, row, primary, ui_state, chosen);
                    ui.add_space(space::S12);
                    ui.with_layout(Layout::top_down(Align::Min), |ui| row_text(ui, row));
                });
            });
        });
}

/// A row's words: its title and status, why it matters when it is not
/// ready, and its Details.
fn row_text(ui: &mut Ui, row: &Row) {
    let p = colors(ui);
    ui.spacing_mut().item_spacing.y = space::S2;
    ui.horizontal(|ui| {
        ui.label(Text::BodyStrong.color(row.item.title(), p.text));
        let tone = match row.state {
            RowState::Ready => p.success,
            RowState::NotReady => p.warning,
            RowState::Working => p.info,
            RowState::Loading | RowState::Optional => p.text_tertiary,
        };
        if row.state == RowState::Loading {
            skeleton(ui, vec2(72.0, 12.0));
        } else {
            ui.label(Text::Callout.color(row.value, tone));
        }
    });
    if offers(row.state) {
        ui.add(egui::Label::new(Text::Callout.color(row.item.why(), p.text_secondary)).wrap());
        disclosure(ui, "Details", |ui| {
            let text = Text::Caption.color(&row.details, p.text_tertiary);
            ui.add(egui::Label::new(text).wrap());
        });
    }
}

/// A row's action button: primary for the first row that is not ready,
/// secondary for the rest, busy while it works.
fn row_action(
    ui: &mut Ui,
    row: &Row,
    primary: bool,
    ui_state: &mut UiState,
    chosen: &mut Option<Item>,
) {
    let label = row.item.action();
    let button = match (row.state, primary) {
        (RowState::Working, _) => Button::secondary(label).loading(true),
        (RowState::NotReady, true) => Button::primary(label),
        (RowState::NotReady | RowState::Optional, _) => Button::secondary(label),
        (RowState::Ready | RowState::Loading, _) => return,
    };
    let button = if row.item == Item::TaskRunner {
        button.trailing_icon(Icon::External)
    } else {
        button
    };
    let response = button.size(Size::Small).show(ui);
    act(&response, row.item, ui_state, chosen);
}

/// Take `item`'s action when `response` was clicked: a one-way door
/// (making the folder a repository, letting specialists use Meta) asks
/// first, in a popover under the control.
fn act(response: &Response, item: Item, ui_state: &mut UiState, chosen: &mut Option<Item>) {
    let Some((step, ask)) = item.confirmation() else {
        if response.clicked() {
            *chosen = Some(item);
        }
        return;
    };
    // Only the control that asked shows the question, though Project start
    // and Settings can both offer it at once.
    let anchor = egui::Id::unique(ask.body);
    if response.clicked() {
        ui_state.confirm = Some(step.clone());
        response
            .ctx
            .data_mut(|data| data.insert_temp(anchor, response.id));
    }
    let asker = response.ctx.data(|data| data.get_temp::<egui::Id>(anchor));
    let mut open = ui_state.confirm == Some(step) && asker == Some(response.id);
    let was_open = open;
    if widgets::confirm_popover(response, &mut open, ask) == Some(true) {
        *chosen = Some(item);
    }
    if was_open && !open {
        ui_state.confirm = None;
    }
}

/// A row's status mark: a check, a warning, a spinner, or a skeleton.
fn glyph(ui: &mut Ui, state: RowState) {
    let p = colors(ui);
    let size = 28.0;
    if state == RowState::Loading {
        skeleton(ui, Vec2::splat(size));
        return;
    }
    if state == RowState::Working {
        let layout = Layout::centered_and_justified(egui::Direction::TopDown);
        ui.allocate_ui_with_layout(Vec2::splat(size), layout, |ui| spinner(ui, 16.0));
        return;
    }
    let (fill, icon, color) = match state {
        RowState::Ready => (p.success_subtle, Icon::Check, p.success),
        RowState::Optional => (p.raised_hover, Icon::Minus, p.text_tertiary),
        _ => (p.warning_subtle, Icon::Warning, p.warning),
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    ui.painter().rect_filled(rect, radius::CONTROL, fill);
    icons::paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(15.0)),
        icon,
        color,
    );
}

/// A hairline across the checklist, starting `inset` from its left.
fn hairline(ui: &mut Ui, inset: f32) {
    let p = colors(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(
        (rect.left() + inset)..=rect.right(),
        rect.center().y,
        egui::Stroke::new(1.0, p.hairline),
    );
}

#[cfg(test)]
mod tests;
