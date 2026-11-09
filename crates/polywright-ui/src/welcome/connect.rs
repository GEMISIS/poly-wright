//! "Get connected": the two things PolyWright needs before the user goes
//! on, each as one calm card. First-run setup shows them as its last step,
//! and the start-up check shows the ones that are missing.
//!
//! - **Model connection.** A connection already on the computer is offered
//!   as is ("We found your OpenRouter key", "You're signed in to ChatGPT",
//!   Use it). Otherwise each provider PolyWright shows is a choice: a field
//!   to paste an OpenRouter key into (the default), with a link to get one,
//!   and "Sign in with ChatGPT", which opens the browser and waits there.
//!   A key goes to the launcher as a secret, which stores it and looks
//!   again: the card then says it is connected, or why not.
//! - **Task runner.** When it is missing: what it is for in one sentence,
//!   the command that installs it with a Copy button, Check again, and a
//!   quiet way to carry on without specialists.
//! - **Specialists.** One card for each connected provider Leviath's
//!   provider preference leaves out: "Specialists can't use OpenRouter
//!   yet", and "Let specialists use OpenRouter", confirmed first, which adds
//!   it at the end of that preference.
//!
//! A provider PolyWright does not show is never named: when it is the only
//! connection, the card just says "You're connected". Technical details
//! (where the key lives, the task runner's name and what its check said)
//! stay in a collapsed Details.

use std::collections::BTreeMap;

use eframe::egui::{self, Align, Key, Layout, Margin, OpenUrl, Rect, Ui, vec2};
use polywright_core::Secret;
use polywright_core::capability::ProviderAuth;
use polywright_core::launcher::{LauncherCommand, UserSetup};
use polywright_core::provider_commands::{let_specialists_use, let_specialists_use_confirm};
use polywright_core::providers::{self, ProviderEntry};
use polywright_core::setup::{BackendStatus, ProviderReport, SpecialistStanding};

use crate::icons::{self, Icon};
use crate::prefs::Prefs;
use crate::screens::creator::frame::problem;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::views::provider_words::{found_title, is_connected, preference_details, status_text};
use crate::widgets::{self, Button, CardOpts, Size, card, disclosure, link, secret_field, spinner};

/// The command that installs the task runner on macOS and Linux: Leviath's
/// own installer, which needs no Rust toolchain.
pub(crate) const INSTALL_COMMAND: &str = "curl -fsSL https://leviath.dev/install.sh | sh";

/// The same installer for Windows, run in PowerShell.
pub(crate) const INSTALL_COMMAND_WINDOWS: &str = "irm https://leviath.dev/install.ps1 | iex";

/// The install command for the system `os`.
pub(crate) fn install_command(os: egui::os::OperatingSystem) -> &'static str {
    match os {
        egui::os::OperatingSystem::Windows => INSTALL_COMMAND_WINDOWS,
        _ => INSTALL_COMMAND,
    }
}

/// What a provider's sign-in button says, such as "Sign in with ChatGPT".
pub(crate) fn sign_in_label(entry: &ProviderEntry) -> String {
    format!("Sign in with {}", entry.account_name)
}

/// What the card says while the user signs in, in the browser.
pub(crate) const WAITING_FOR_SIGN_IN: &str = "Waiting for you to finish signing in…";

/// How long "Copied" shows after the command is copied, in seconds.
const COPIED_FOR: f64 = 2.0;

/// What the connection cards remember between frames.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ConnectUi {
    /// The key being pasted for each API-key provider, by its id. Sent as
    /// a secret and cleared at once.
    pub(crate) keys: BTreeMap<String, String>,
    /// Whether the user asked to connect another way than the one found.
    pub(crate) replacing: bool,
    /// The provider whose key is being stored.
    pub(crate) saving: Option<String>,
    /// The provider the user is signing in to, in the browser.
    pub(crate) signing_in: Option<String>,
    /// Whether the user took the connection found, or made one here.
    pub(crate) connected: bool,
    /// Whether the connection was made here, rather than found.
    pub(crate) saved: bool,
    /// Why the last key was not taken.
    pub(crate) refusal: Option<String>,
    /// Why the last sign-in did not go through.
    pub(crate) sign_in_refusal: Option<String>,
    /// Whether the task runner is being checked again.
    pub(crate) checking: bool,
    /// When the install command was copied.
    pub(crate) copied: Option<f64>,
    /// Whether the task runner's card showed while it was not ready, so
    /// it stays to say when it is.
    pub(crate) show_runner: bool,
    /// The provider whose "Let specialists use" is asking to be confirmed.
    pub(crate) confirming: Option<String>,
    /// The provider being added to Leviath's provider preference.
    pub(crate) preferring: Option<String>,
    /// Why Leviath did not take that change, and for which provider.
    pub(crate) prefer_refusal: Option<(String, String)>,
}

/// Whether `setup` shows `provider` connected.
fn shows_connected(setup: &UserSetup, provider: &str) -> bool {
    setup
        .providers
        .iter()
        .any(|row| row.id == provider && is_connected(&row.state))
}

impl ConnectUi {
    /// A new report came: a key being stored, or a sign-in under way, is
    /// connected if the report shows it now, and a check in flight is done.
    /// A sign-in the report does not show yet keeps waiting, for its grant
    /// or a refusal.
    pub(crate) fn settle(&mut self, setup: &UserSetup) {
        if let Some(provider) = self.saving.take()
            && shows_connected(setup, &provider)
        {
            self.made_here();
            self.refusal = None;
        }
        if let Some(provider) = self.signing_in.take() {
            match shows_connected(setup, &provider) {
                true => {
                    self.made_here();
                    self.sign_in_refusal = None;
                }
                false => self.signing_in = Some(provider),
            }
        }
        self.checking = false;
        self.preferring = None;
    }

    /// A connection was made here.
    fn made_here(&mut self) {
        self.connected = true;
        self.saved = true;
        self.replacing = false;
    }

    /// The key was not taken, for `message`.
    pub(crate) fn refused(&mut self, message: String) {
        self.saving = None;
        self.refusal = Some(message);
    }

    /// The sign-in did not go through, for `message`.
    pub(crate) fn sign_in_refused(&mut self, message: String) {
        self.signing_in = None;
        self.sign_in_refusal = Some(message);
    }

    /// Leviath did not let specialists use `provider`, for `message`.
    pub(crate) fn prefer_refused(&mut self, provider: String, message: String) {
        self.preferring = None;
        self.prefer_refusal = Some((provider, message));
    }

    /// Whether the model is connected: some provider is, hidden ones
    /// included, and the user took it.
    pub(crate) fn key_ready(&self, setup: Option<&UserSetup>) -> bool {
        self.connected && setup.is_some_and(|setup| setup.connected)
    }
}

/// Whether specialists are taken care of: the task runner is ready, or the
/// user chose to carry on without it.
pub(crate) fn runner_ready(setup: Option<&UserSetup>, prefs: &Prefs) -> bool {
    runner_found(setup) || prefs.without_specialists
}

/// Whether the task runner was checked and is ready.
pub(crate) fn runner_found(setup: Option<&UserSetup>) -> bool {
    setup.is_some_and(|setup| match setup.task_runner {
        BackendStatus::Ready { .. } => true,
        BackendStatus::Unknown
        | BackendStatus::NotInstalled { .. }
        | BackendStatus::NeedsAttention { .. } => false,
    })
}

/// What the cards read and change.
pub(crate) struct ConnectCtx<'a> {
    /// What the launcher last said the user has set up.
    pub(crate) setup: Option<&'a UserSetup>,
    /// The cards' state.
    pub(crate) state: &'a mut ConnectUi,
    /// The user's preferences: carrying on without specialists.
    pub(crate) prefs: &'a mut Prefs,
    /// Commands for the launcher.
    pub(crate) launcher: &'a mut Vec<LauncherCommand>,
    /// egui's input time, in seconds.
    pub(crate) now: f64,
}

/// The mark at a card's left: what state its item is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// Still being checked.
    Checking,
    /// Ready.
    Done,
    /// Something to do here.
    Todo,
    /// Needs the user's attention.
    Attention,
    /// Set aside.
    Off,
}

/// One item's card: its mark, a title and a sentence, then `add`'s
/// controls under them.
fn item(ui: &mut Ui, mark: Mark, title: &str, body: &str, add: &mut dyn FnMut(&mut Ui)) {
    card_of(ui, mark, title, body, Some(add));
}

/// An item's card with nothing to do: its mark, a title and a sentence.
fn plain(ui: &mut Ui, mark: Mark, title: &str, body: &str) {
    card_of(ui, mark, title, body, None);
}

/// The card of [`item`] and [`plain`].
fn card_of(ui: &mut Ui, mark: Mark, title: &str, body: &str, add: Option<&mut dyn FnMut(&mut Ui)>) {
    let opts = CardOpts {
        padding: space::S20,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S16;
            mark_tile(ui, mark);
            ui.vertical(|ui| {
                let p = colors(ui);
                ui.spacing_mut().item_spacing.y = space::S4;
                ui.label(Text::Headline.color(title, p.text));
                ui.add(egui::Label::new(Text::Callout.color(body, p.text_secondary)).wrap());
                if let Some(add) = add {
                    ui.add_space(space::S8);
                    add(ui);
                }
            });
        });
    });
}

/// The square tile holding an item's mark.
fn mark_tile(ui: &mut Ui, mark: Mark) {
    let p = colors(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), egui::Sense::hover());
    let (tone, icon) = match mark {
        Mark::Checking => (Tone::Neutral, None),
        Mark::Done => (Tone::Success, Some(Icon::Check)),
        Mark::Todo => (Tone::Accent, Some(Icon::Sparkle)),
        Mark::Attention => (Tone::Warning, Some(Icon::Warning)),
        Mark::Off => (Tone::Neutral, Some(Icon::Stop)),
    };
    ui.painter()
        .rect_filled(rect, radius::CONTROL + 2, p.tone_subtle(tone));
    let inner = Rect::from_center_size(rect.center(), vec2(20.0, 20.0));
    match icon {
        Some(icon) => icons::paint(ui.painter(), inner, icon, p.tone_dot(tone)),
        None => crate::widgets::indicator::paint_spinning(ui, inner, p.accent),
    }
}

/// The model connection's card.
pub(crate) fn model_card(ui: &mut Ui, ctx: &mut ConnectCtx<'_>) {
    let Some(setup) = ctx.setup else {
        let body = "Looking for a model connection on this computer…";
        plain(ui, Mark::Checking, "Model connection", body);
        return;
    };
    if setup.connected && ctx.state.connected {
        connected(ui, ctx.state.saved);
    } else if setup.connected && !ctx.state.replacing {
        found(ui, setup, ctx.state);
    } else {
        choices(ui, setup, ctx);
    }
}

/// The model is connected.
fn connected(ui: &mut Ui, saved: bool) {
    let body = match saved {
        true => "You’re connected. The Project Agent is ready to talk with you.",
        false => {
            "Using the connection already on this computer. The Project Agent is ready to talk \
             with you."
        }
    };
    plain(ui, Mark::Done, "Model connected", body);
}

/// A connection was found: use it, or connect another way.
fn found(ui: &mut Ui, setup: &UserSetup, state: &mut ConnectUi) {
    let body = "It’s already set up on this computer, so the Project Agent can use it right \
                away.";
    let title = found_title(&setup.providers);
    item(ui, Mark::Done, &title, body, &mut |ui| {
        ui.horizontal(|ui| {
            if Button::primary("Use it").show(ui).clicked() {
                state.connected = true;
            }
            if Button::ghost("Connect another way").show(ui).clicked() {
                state.replacing = true;
            }
        });
        connection_details(ui, &setup.providers);
    });
}

/// Each shown provider's status, for the Details.
fn connection_details(ui: &mut Ui, rows: &[ProviderReport]) {
    disclosure(ui, "Details", |ui| {
        let p = colors(ui);
        for row in rows {
            let line = format!("{}: {}.", row.name, status_text(row));
            ui.add(egui::Label::new(Text::Caption.color(line, p.text_tertiary)).wrap());
        }
        let note = "A key you paste here is saved where Leviath, the task runner, reads it, so \
                    specialists can use it too.";
        ui.add(egui::Label::new(Text::Caption.color(note, p.text_tertiary)).wrap());
    });
}

/// The ways to connect: one choice for each provider PolyWright shows, best
/// first, so OpenRouter's key leads.
fn choices(ui: &mut Ui, setup: &UserSetup, ctx: &mut ConnectCtx<'_>) {
    let body = "Choose how the Project Agent reaches a model. You can add another way later in \
                Settings.";
    let state = &mut *ctx.state;
    let mut sent = None;
    item(ui, Mark::Todo, "Connect a model", body, &mut |ui| {
        for (index, entry) in providers::shown().enumerate() {
            if index > 0 {
                or_divider(ui);
            }
            let command = match entry.auth {
                ProviderAuth::SignIn => sign_in_choice(ui, entry, state),
                ProviderAuth::ApiKey | ProviderAuth::None | ProviderAuth::Other => {
                    key_choice(ui, entry, state)
                }
            };
            sent = sent.take().or(command);
        }
        if setup.connected && state.saving.is_none() && state.signing_in.is_none() {
            ui.add_space(space::S8);
            if Button::ghost("Cancel").size(Size::Small).show(ui).clicked() {
                state.replacing = false;
                state.keys.clear();
                state.refusal = None;
                state.sign_in_refusal = None;
            }
        }
        ui.add_space(space::S8);
        connection_details(ui, &setup.providers);
    });
    if let Some(command) = sent {
        ctx.launcher.push(command);
    }
}

/// The quiet "or" between two ways to connect.
fn or_divider(ui: &mut Ui) {
    let p = colors(ui);
    ui.add_space(space::S12);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), egui::Sense::hover());
    let painter = ui.painter();
    let word = painter.layout_no_wrap("or".to_string(), Text::Caption.font(), p.text_tertiary);
    let gap = word.size().x / 2.0 + space::S8;
    let middle = rect.center();
    let stroke = egui::Stroke::new(1.0, p.hairline);
    painter.hline(rect.left()..=middle.x - gap, middle.y, stroke);
    painter.hline(middle.x + gap..=rect.right(), middle.y, stroke);
    painter.galley(middle - word.size() / 2.0, word, p.text_tertiary);
    ui.add_space(space::S12);
}

/// An API-key provider's choice: the field to paste a key into, what is
/// wrong with it, where to get one, and Connect. Returns the command
/// Connect sends.
fn key_choice(
    ui: &mut Ui,
    entry: &ProviderEntry,
    state: &mut ConnectUi,
) -> Option<LauncherCommand> {
    let p = colors(ui);
    let saving = state.saving.as_deref() == Some(entry.id);
    let busy = state.saving.is_some() || state.signing_in.is_some();
    let key = state.keys.entry(entry.id.to_string()).or_default();
    ui.label(Text::BodyStrong.color(format!("{} API key", entry.name), p.text));
    let hint = format!("Paste your {} API key", entry.name);
    let field = secret_field(ui, key, &format!("{} API key", entry.name), &hint);
    let entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    let trimmed = key.trim().to_string();
    let wrong = providers::key_problem(&trimmed);
    if let Some(wrong) = wrong.filter(|_| !trimmed.is_empty()) {
        ui.add_space(space::S4);
        ui.add(egui::Label::new(Text::Caption.color(wrong, p.warning)).wrap());
    }
    if let Some(why) = &state.refusal {
        ui.add_space(space::S4);
        problem(ui, why);
    }
    ui.add_space(space::S8);
    let mut send = false;
    ui.horizontal(|ui| {
        let ready = wrong.is_none() && !busy;
        let connect = Button::primary("Connect")
            .loading(saving)
            .enabled(ready || saving)
            .name(format!("Connect {}", entry.name))
            .show(ui);
        send = ready && (connect.clicked() || entered);
        entry.key_url.iter().for_each(|url| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                icons::show(ui, Icon::External, 12.0, colors(ui).accent_text);
                if link(ui, "Get a key").clicked() {
                    ui.ctx().open_url(OpenUrl::new_tab(*url));
                }
            });
        });
    });
    disclosure(ui, "How to get a key", |ui| {
        for (index, step) in entry.steps.iter().enumerate() {
            let line = format!("{}. {step}", index + 1);
            ui.label(Text::Caption.color(line, p.text_tertiary));
        }
    });
    if !send {
        return None;
    }
    let key = std::mem::take(state.keys.entry(entry.id.to_string()).or_default());
    state.saving = Some(entry.id.to_string());
    state.refusal = None;
    Some(LauncherCommand::StoreProviderKey {
        provider: entry.id.to_string(),
        key: Secret::new(key.trim().to_string()),
    })
}

/// A sign-in provider's choice: "Sign in with ChatGPT", and while the user
/// signs in, a spinner and what it waits for. Returns the command the
/// button sends; the browser opens when the launcher says where.
fn sign_in_choice(
    ui: &mut Ui,
    entry: &ProviderEntry,
    state: &mut ConnectUi,
) -> Option<LauncherCommand> {
    let p = colors(ui);
    let waiting = state.signing_in.as_deref() == Some(entry.id);
    let busy = state.saving.is_some() || state.signing_in.is_some();
    let mut send = false;
    ui.horizontal(|ui| {
        let clicked = Button::secondary(sign_in_label(entry))
            .enabled(!busy)
            .show(ui)
            .clicked();
        send = clicked && !busy;
        if waiting {
            ui.add_space(space::S8);
            spinner(ui, 12.0);
            ui.label(Text::Callout.color(WAITING_FOR_SIGN_IN, p.text_secondary));
        }
    });
    if let Some(why) = &state.sign_in_refusal {
        ui.add_space(space::S4);
        problem(ui, why);
    }
    if !send {
        return None;
    }
    state.signing_in = Some(entry.id.to_string());
    state.sign_in_refusal = None;
    Some(LauncherCommand::SignIn(entry.id.to_string()))
}

/// The specialists' cards: one for each connected provider Leviath's
/// provider preference leaves out, saying what that means, with "Let
/// specialists use …", confirmed first, since it changes the user's Leviath
/// setup. Nothing otherwise.
pub(crate) fn specialists_card(ui: &mut Ui, ctx: &mut ConnectCtx<'_>) {
    let Some(setup) = ctx.setup else {
        return;
    };
    for standing in &setup.specialists {
        specialist(ui, standing, ctx.state, ctx.launcher);
    }
}

/// One specialists' card, for a provider the preference leaves out.
fn specialist(
    ui: &mut Ui,
    standing: &SpecialistStanding,
    state: &mut ConnectUi,
    launcher: &mut Vec<LauncherCommand>,
) {
    let Some(preference) = standing.standing.left_out() else {
        return;
    };
    let Some(name) = providers::display_name(&standing.provider) else {
        return;
    };
    let id = standing.provider.as_str();
    let title = format!("Specialists can’t use {name} yet");
    let body = format!(
        "Leviath only runs specialists on the providers it prefers, and {name} isn’t one of \
         them. Adding {name} at the end keeps your own order first."
    );
    let details = preference_details(preference, name);
    let action = let_specialists_use(name);
    let mut send = false;
    ui.add_space(space::S12);
    item(ui, Mark::Attention, &title, &body, &mut |ui| {
        if let Some((_, why)) = state
            .prefer_refusal
            .as_ref()
            .filter(|(about, _)| about == id)
        {
            problem(ui, why);
            ui.add_space(space::S8);
        }
        let preferring = state.preferring.as_deref() == Some(id);
        let button = Button::primary(&action).loading(preferring).show(ui);
        if button.clicked() && !preferring {
            state.confirming = Some(id.to_string());
        }
        let mut open = state.confirming.as_deref() == Some(id);
        let question = format!("Let specialists use {name}?");
        let body = let_specialists_use_confirm(name);
        let ask = widgets::Confirm {
            title: &question,
            body: &body,
            confirm: &action,
            destructive: false,
        };
        send = widgets::confirm_popover(&button, &mut open, ask) == Some(true);
        if !open && state.confirming.as_deref() == Some(id) {
            state.confirming = None;
        }
        disclosure(ui, "Details", |ui| {
            let p = colors(ui);
            ui.add(egui::Label::new(Text::Caption.color(&details, p.text_tertiary)).wrap());
        });
    });
    if send {
        launcher.push(LauncherCommand::LetSpecialistsUse(id.to_string()));
        state.preferring = Some(id.to_string());
        state.prefer_refusal = None;
    }
}

/// The task runner's card.
pub(crate) fn runner_card(ui: &mut Ui, ctx: &mut ConnectCtx<'_>) {
    let status = ctx.setup.map(|setup| &setup.task_runner);
    match status {
        None | Some(BackendStatus::Unknown) => {
            let body = "Making sure specialists can make changes in your projects…";
            plain(ui, Mark::Checking, "Checking the task runner", body);
        }
        Some(BackendStatus::Ready { version }) => {
            let body = "Specialists can make changes in your projects.";
            item(ui, Mark::Done, "Task runner ready", body, &mut |ui| {
                runner_details(ui, &format!("Leviath, the task runner: {version}."));
            });
        }
        Some(_) if ctx.prefs.without_specialists => {
            let body = "You can set up the task runner any time from Settings.";
            item(
                ui,
                Mark::Off,
                "Continuing without specialists",
                body,
                &mut |ui| {
                    check_again(ui, ctx.state, ctx.launcher, false);
                },
            );
        }
        Some(BackendStatus::NotInstalled { hint }) => install(ui, ctx, hint),
        Some(BackendStatus::NeedsAttention { problem, remedy }) => {
            let body = "It’s installed but not ready yet. Details says what to do, then check \
                        again.";
            let details = format!("{problem}. {remedy}");
            item(
                ui,
                Mark::Attention,
                "The task runner needs attention",
                body,
                &mut |ui| {
                    runner_actions(ui, ctx);
                    runner_details(ui, &details);
                },
            );
        }
    }
}

/// The task runner is not installed: the command, copied with one click.
fn install(ui: &mut Ui, ctx: &mut ConnectCtx<'_>, hint: &str) {
    let body = "Specialists use a small helper to make changes in your projects safely. Install \
                it once with this command in a terminal, then check again.";
    let now = ctx.now;
    item(
        ui,
        Mark::Attention,
        "Install the task runner",
        body,
        &mut |ui| {
            command_box(ui, &mut ctx.state.copied, now);
            ui.add_space(space::S8);
            runner_actions(ui, ctx);
            runner_details(ui, hint);
        },
    );
}

/// The install command in a code box, with Copy.
fn command_box(ui: &mut Ui, copied: &mut Option<f64>, now: f64) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin {
            left: space::S12 as i8,
            right: space::S4 as i8,
            top: space::S4 as i8,
            bottom: space::S4 as i8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let command = install_command(ui.ctx().os());
            ui.horizontal(|ui| {
                ui.label(Text::Mono.color(command, p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let fresh = copied.is_some_and(|at| now - at < COPIED_FOR);
                    let label = if fresh { "Copied" } else { "Copy" };
                    let copy = Button::ghost(label)
                        .size(Size::Small)
                        .name("Copy the install command")
                        .show(ui);
                    if copy.clicked() {
                        ui.ctx().copy_text(command.to_string());
                        *copied = Some(now);
                        ui.ctx().request_repaint_after_secs(COPIED_FOR as f32);
                    }
                });
            });
        });
}

/// Check again, and the quiet way on without specialists.
fn runner_actions(ui: &mut Ui, ctx: &mut ConnectCtx<'_>) {
    ui.horizontal(|ui| {
        check_again(ui, ctx.state, ctx.launcher, true);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let skip = Button::ghost("Continue without specialists").size(Size::Small);
            if skip.show(ui).clicked() {
                ctx.prefs.without_specialists = true;
            }
        });
    });
}

/// Check again: ask the launcher to check the task runner, showing the
/// check in flight.
fn check_again(
    ui: &mut Ui,
    state: &mut ConnectUi,
    launcher: &mut Vec<LauncherCommand>,
    prominent: bool,
) {
    let button = if prominent {
        Button::secondary("Check again")
    } else {
        Button::ghost("Check again").size(Size::Small)
    };
    if button.loading(state.checking).show(ui).clicked() && !state.checking {
        state.checking = true;
        launcher.push(LauncherCommand::CheckTaskRunner);
    }
}

/// The task runner's name and what its check said, for the Details.
fn runner_details(ui: &mut Ui, text: &str) {
    disclosure(ui, "Details", |ui| {
        let p = colors(ui);
        let what = "Specialists run on Leviath, PolyWright’s task runner (leviath.dev).";
        ui.add(egui::Label::new(Text::Caption.color(what, p.text_tertiary)).wrap());
        ui.add(egui::Label::new(Text::Caption.color(text, p.text_tertiary)).wrap());
    });
}

#[cfg(test)]
mod tests;
