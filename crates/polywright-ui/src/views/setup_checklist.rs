//! The setup checklist: one calm surface for what a project needs before the
//! Project Agent and its specialists can work, replacing the stacked setup
//! banners.
//!
//! | Item | Ready | Not ready | Action |
//! |---|---|---|---|
//! | Model connection | the connected providers' names | The Project Agent needs a model… | Connect (Settings > Providers & model) |
//! | Task runner | Ready | Specialists need the task runner… | Learn how (leviath.dev) |
//! | Version control (optional) | Ready | Not used: optional, not needed… | Make it a repository (confirmed) |
//! | Project configuration | Saved with the project | PolyWright keeps panels and preferences… | Set up project |
//! | Specialists on a provider (one per connected provider Leviath's preference leaves out) | Not allowed yet | Specialists can't use it yet… | Let specialists use it (adds it last, in one click) |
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
use polywright_core::provider_commands::specialists_left_out;
use polywright_core::providers;
use polywright_core::setup::{BackendStatus, SetupReport};

use super::provider_words::{connected_names, connection_lines, preference_details};
use super::settings_view::agents::AGENTS;
use super::{Confirm, Out, UiState};
use crate::icons::{self, Icon};
use crate::model::setup::{NoteKind, ProviderPending, SetupState, git_detail};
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

/// The action of a specialists' row, which adds the provider to the end of
/// Leviath's provider order in one click.
pub(crate) const SPECIALISTS_ACTION: &str = "Let specialists use it";

/// Why the agents' row is listed.
pub(crate) const AGENTS_WHY: &str = "A newer version of one of PolyWright's agents is ready, or \
    a copy in Leviath was changed outside PolyWright. Nothing is replaced until you say so.";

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
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Item {
    /// A connected model provider.
    Model,
    /// The task runner specialists run on.
    TaskRunner,
    /// A git repository for reversible changes.
    VersionControl,
    /// The project's own configuration, kept with its code.
    ProjectConfig,
    /// Whether specialists can run on a connected provider: listed only
    /// while Leviath's provider preference leaves it out. Any provider
    /// Leviath has set up but a hidden one, PolyWright's own or not.
    Specialists {
        /// Leviath's id for it.
        id: String,
        /// Its name.
        name: String,
    },
    /// PolyWright's built-in agents in Leviath: listed only once they were
    /// checked and one waits on the user, an update or a copy changed
    /// outside PolyWright.
    Agents,
}

/// What a one-way door asks first, in words.
pub(crate) struct Ask {
    /// The question.
    pub(crate) title: String,
    /// What happens.
    pub(crate) body: String,
    /// The confirming button.
    pub(crate) confirm: String,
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
    pub(crate) fn title(&self) -> String {
        match self {
            Self::Model => "Model connection".to_string(),
            Self::TaskRunner => "Task runner".to_string(),
            Self::VersionControl => "Version control".to_string(),
            Self::ProjectConfig => "Project configuration".to_string(),
            Self::Specialists { name, .. } => format!("Specialists on {name}"),
            Self::Agents => AGENTS.to_string(),
        }
    }

    /// Why it matters, said when it is not ready.
    pub(crate) fn why(&self) -> String {
        let why = match self {
            Self::Model => {
                return format!(
                    "The Project Agent needs a model to talk with you. {}",
                    providers::connect_sentence()
                );
            }
            Self::TaskRunner => "Specialists need the task runner to make changes in your project.",
            Self::VersionControl => {
                "Optional. PolyWright doesn’t need it; the Project Creator asks about it when \
                 your project calls for it."
            }
            Self::ProjectConfig => {
                "PolyWright keeps panels and preferences with your code so they travel with it."
            }
            Self::Specialists { name, .. } => return specialists_left_out(name),
            Self::Agents => AGENTS_WHY,
        };
        why.to_string()
    }

    /// The action that fixes it.
    pub(crate) fn action(&self) -> String {
        match self {
            Self::Model => "Connect".to_string(),
            Self::TaskRunner => "Learn how".to_string(),
            Self::VersionControl => "Make it a repository".to_string(),
            Self::ProjectConfig => "Set up project".to_string(),
            Self::Specialists { .. } => SPECIALISTS_ACTION.to_string(),
            Self::Agents => "Review".to_string(),
        }
    }

    /// The summary's next step when this is the first item not ready.
    pub(crate) fn step(&self) -> String {
        let step = match self {
            Self::Model => "connect a model to start talking with the Project Agent.",
            Self::TaskRunner => "set up the task runner so specialists can make changes.",
            Self::VersionControl => "set up version control, if you want it.",
            Self::ProjectConfig => {
                "set up the project so its panels and preferences travel with it."
            }
            Self::Specialists { name, .. } => return format!("let specialists use {name}."),
            Self::Agents => "review PolyWright's agents in Leviath.",
        };
        step.to_string()
    }

    /// What its action asks first, for a one-way door: the confirmation it
    /// waits on, and the words of the question.
    fn confirmation(&self) -> Option<(Confirm, Ask)> {
        match self {
            Self::VersionControl => Some((
                Confirm::InitGit,
                Ask {
                    title: "Make this folder a repository?".to_string(),
                    body: GIT_CONFIRM.to_string(),
                    confirm: "Make it a repository".to_string(),
                },
            )),
            Self::Model
            | Self::TaskRunner
            | Self::ProjectConfig
            | Self::Specialists { .. }
            | Self::Agents => None,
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
    /// Its status in a word or two, such as `OpenRouter` or `Not used`.
    pub(crate) value: String,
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
                value: String::new(),
                details: String::new(),
            })
            .collect();
    };
    let connecting = setup.providers.values().any(|pending| {
        matches!(
            pending,
            ProviderPending::SavingKey | ProviderPending::SigningIn
        )
    });
    let mut rows = vec![model_row(report, connecting), runner_row(&report.backend)];
    rows.extend(git_row(report, setup.initializing_git));
    rows.push(config_row(report.project_state, setup.initializing_state));
    rows.extend(specialists_rows(report, setup));
    rows.extend(agents_row(setup));
    rows
}

/// The agents' row, while one of PolyWright's agents in Leviath waits on
/// the user: optional, since a task asks about its own agent when it runs.
fn agents_row(setup: &SetupState) -> Option<Row> {
    let waiting = setup.agents.attention();
    if waiting.is_empty() {
        return None;
    }
    let lines: Vec<String> = waiting
        .iter()
        .map(|agent| format!("{}: {}.", agent.agent, agent.status()))
        .collect();
    Some(Row {
        item: Item::Agents,
        state: RowState::Optional,
        value: format!("{} to review", waiting.len()),
        details: lines.join(" "),
    })
}

/// One specialists' row for each connected provider Leviath's provider
/// preference leaves out.
fn specialists_rows(report: &SetupReport, setup: &SetupState) -> Vec<Row> {
    report
        .specialists
        .iter()
        .filter_map(|standing| {
            let preference = standing.standing.left_out()?;
            // A hidden provider is never named; one outside the catalog is
            // the user's own, connected in Leviath themselves.
            let hidden = providers::entry(&standing.provider).is_some()
                && providers::display_name(&standing.provider).is_none();
            if hidden {
                return None;
            }
            let preferring = setup.pending(&standing.provider) == Some(ProviderPending::Preferring);
            let (state, value) = match preferring {
                true => (RowState::Working, "Adding…"),
                false => (RowState::NotReady, "Not allowed yet"),
            };
            Some(Row {
                item: Item::Specialists {
                    id: standing.provider.clone(),
                    name: standing.name.clone(),
                },
                state,
                value: value.to_string(),
                details: preference_details(preference, &standing.name),
            })
        })
        .collect()
}

/// The model connection's row: the connected providers by name, or
/// "Connected" when the only connection is one the UI does not name.
fn model_row(report: &SetupReport, connecting: bool) -> Row {
    let details = connection_lines(report.connected, &report.providers);
    let names = connected_names(&report.providers).join(", ");
    // A connection made while another already works leaves the row ready.
    let (state, value) = match (report.connected, connecting) {
        (true, _) if names.is_empty() => (RowState::Ready, "Connected".to_string()),
        (true, _) => (RowState::Ready, names),
        (false, true) => (RowState::Working, "Connecting…".to_string()),
        (false, false) => (RowState::NotReady, "Not connected".to_string()),
    };
    Row {
        item: Item::Model,
        state,
        value,
        details: details.join(" "),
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
        BackendStatus::NeedsProvider { problem, remedy } => (
            RowState::NotReady,
            "Needs a provider",
            format!("{problem} {remedy}"),
        ),
    };
    Row {
        item: Item::TaskRunner,
        state,
        value: value.to_string(),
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
        value: value.to_string(),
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
        value: value.to_string(),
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
        .map(|row| row.item.clone());
    let mut chosen = None;
    let check = match variant {
        Variant::Compact => {
            compact(ui, &rows, ui_state, &mut chosen);
            false
        }
        Variant::Full => full(ui, setup, &rows, primary, ui_state, &mut chosen),
    };
    if check {
        out.outbox.push(Command::CheckSetup);
    }
    match chosen {
        Some(Item::Model) => ui_state.open_settings = Some(SettingsSection::Model),
        Some(Item::TaskRunner) => ui.ctx().open_url(OpenUrl::new_tab(RUNNER_URL)),
        Some(Item::VersionControl) => out.outbox.push(Command::InitGit),
        Some(Item::ProjectConfig) => out.outbox.push(Command::InitProjectState),
        Some(Item::Specialists { id, .. }) => out.outbox.push(Command::LetSpecialistsUse(id)),
        Some(Item::Agents) => ui_state.open_settings = Some(SettingsSection::Advanced),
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
            let action = link(ui, &row.item.action());
            act(&action, row.item.clone(), ui_state, chosen);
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
    key_value(ui, &row.item.title(), &row.value, tone);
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
    // A provider command refused from here, such as letting specialists
    // use one, says why above the rows too.
    let refused = setup
        .notes
        .values()
        .filter(|said| said.kind == NoteKind::Refused);
    for said in refused {
        super::settings_view::refusal(ui, &said.text);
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
            full_row(
                ui,
                row,
                primary.as_ref() == Some(&row.item),
                ui_state,
                chosen,
            );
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
    ui.horizontal_wrapped(|ui| {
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
            ui.label(Text::Callout.color(&row.value, tone));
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
    act(&response, row.item.clone(), ui_state, chosen);
}

/// Take `item`'s action when `response` was clicked: a one-way door
/// (making the folder a repository) asks first, in a popover under the
/// control.
fn act(response: &Response, item: Item, ui_state: &mut UiState, chosen: &mut Option<Item>) {
    let Some((step, words)) = item.confirmation() else {
        if response.clicked() {
            *chosen = Some(item);
        }
        return;
    };
    // Only the control that asked shows the question, though Project start
    // and Settings can both offer it at once.
    let anchor = egui::Id::unique(words.body.as_str());
    let ask = widgets::Confirm {
        title: &words.title,
        body: &words.body,
        confirm: &words.confirm,
        destructive: false,
    };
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
