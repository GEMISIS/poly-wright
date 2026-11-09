//! "Get connected": the two things PolyWright needs before the user goes
//! on, each as one calm card. First-run setup shows them as its last step,
//! and the start-up check shows the ones that are missing.
//!
//! - **Model connection.** A key already on the computer is offered as is
//!   ("We found your Meta API key", Use it). Otherwise one field to paste
//!   a key into, a link to get one, and "Also use it for specialists", on
//!   by default. Connect sends the key to the launcher as a secret, which
//!   stores it and looks for it again: the card then says it is connected,
//!   or why not.
//! - **Task runner.** When it is missing: what it is for in one sentence,
//!   the command that installs it with a Copy button, Check again, and a
//!   quiet way to carry on without specialists.
//! - **Specialists and the Meta key.** Only while Leviath's provider
//!   preference leaves Meta out: "Specialists can't use your Meta key yet",
//!   and "Let specialists use Meta", confirmed first, which adds Meta at the
//!   end of that preference. When sharing the key made Meta Leviath's
//!   default (it was the only provider), the model's card says so instead.
//!
//! Technical details (where the key lives, the task runner's name and what
//! its check said) stay in a collapsed Details.

use eframe::egui::{self, Align, Key, Layout, Margin, OpenUrl, Rect, Ui, vec2};
use polywright_core::Secret;
use polywright_core::launcher::{LauncherCommand, UserSetup};
use polywright_core::setup::{BackendStatus, ProviderPreference};

use crate::icons::{self, Icon};
use crate::prefs::Prefs;
use crate::screens::creator::frame::problem;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::views::settings_view::model::origin_text;
use crate::views::setup_checklist::{LET_SPECIALISTS_USE_META, META_CONFIRM};
use crate::widgets::{
    self, Button, CardOpts, Size, card, checkbox, disclosure, link, secret_field,
};

/// Where to get a Meta API key.
pub(crate) const KEY_URL: &str = "https://dev.meta.ai";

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

/// What the key field is called.
pub(crate) const KEY_FIELD: &str = "API key";

/// How long "Copied" shows after the command is copied, in seconds.
const COPIED_FOR: f64 = 2.0;

/// What the connection cards remember between frames.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ConnectUi {
    /// The key being pasted. Sent as a secret and cleared at once.
    pub(crate) key: String,
    /// Whether specialists use the key too.
    pub(crate) share: bool,
    /// Whether the user asked to paste a different key than the one found.
    pub(crate) replacing: bool,
    /// Whether a key is being stored.
    pub(crate) saving: bool,
    /// Whether the user took the key found, or one was stored.
    pub(crate) connected: bool,
    /// Whether the key was stored here, rather than found.
    pub(crate) saved: bool,
    /// Why the last key was not taken.
    pub(crate) refusal: Option<String>,
    /// Whether the task runner is being checked again.
    pub(crate) checking: bool,
    /// When the install command was copied.
    pub(crate) copied: Option<f64>,
    /// Whether the task runner's card showed while it was not ready, so
    /// it stays to say when it is.
    pub(crate) show_runner: bool,
    /// Whether "Let specialists use Meta" is asking to be confirmed.
    pub(crate) confirming_meta: bool,
    /// Whether Meta is being added to Leviath's provider preference.
    pub(crate) preferring: bool,
    /// Why Leviath did not take that change.
    pub(crate) prefer_refusal: Option<String>,
}

impl Default for ConnectUi {
    fn default() -> Self {
        Self {
            key: String::new(),
            share: true,
            replacing: false,
            saving: false,
            connected: false,
            saved: false,
            refusal: None,
            checking: false,
            copied: None,
            show_runner: false,
            confirming_meta: false,
            preferring: false,
            prefer_refusal: None,
        }
    }
}

impl ConnectUi {
    /// A new report came: a key being stored is connected if it is found
    /// now, and a check in flight is done.
    pub(crate) fn settle(&mut self, setup: &UserSetup) {
        if self.saving {
            self.saving = false;
            if setup.credentials.found.is_some() {
                self.connected = true;
                self.saved = true;
                self.replacing = false;
                self.refusal = None;
            }
        }
        self.checking = false;
        self.preferring = false;
    }

    /// The key was not taken, for `message`.
    pub(crate) fn refused(&mut self, message: String) {
        self.saving = false;
        self.refusal = Some(message);
    }

    /// Leviath did not let specialists use Meta, for `message`.
    pub(crate) fn prefer_refused(&mut self, message: String) {
        self.preferring = false;
        self.prefer_refusal = Some(message);
    }

    /// Whether the model is connected: a key is found and the user took it.
    pub(crate) fn key_ready(&self, setup: Option<&UserSetup>) -> bool {
        self.connected && setup.is_some_and(|setup| setup.credentials.found.is_some())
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
        let body = "Looking for an API key on this computer…";
        plain(ui, Mark::Checking, "Model connection", body);
        return;
    };
    let found = setup.credentials.found.is_some();
    if found && ctx.state.connected {
        let made_default = setup.meta_preference == MADE_DEFAULT;
        connected(ui, ctx.state.saved, made_default);
    } else if found && !ctx.state.replacing {
        found_key(ui, setup, ctx.state);
    } else {
        key_form(ui, setup, ctx, found);
    }
}

/// The model is connected; `made_default` says sharing the key made Meta
/// Leviath's default provider.
fn connected(ui: &mut Ui, saved: bool, made_default: bool) {
    let body = if saved {
        "Your key is saved. The Project Agent is ready to talk with you."
    } else {
        "Using the key already on this computer. The Project Agent is ready to talk with you."
    };
    let body = match made_default {
        true => format!("{body} {META_ONLY}"),
        false => body.to_string(),
    };
    plain(ui, Mark::Done, "Model connected", &body);
}

/// Where Meta stands once sharing the key made it Leviath's default.
const MADE_DEFAULT: ProviderPreference = ProviderPreference::Preferred { made_default: true };

/// What the user is told when sharing the key made Meta Leviath's default.
pub(crate) const META_ONLY: &str = "Specialists will use Meta, your only provider.";

/// What the specialists' card is called.
pub(crate) const SPECIALISTS_TITLE: &str = "Specialists can’t use your Meta key yet";

/// Leviath's provider preference in words: the providers it names, or a
/// sentence naming none when every one it prefers is one PolyWright does
/// not show.
pub(crate) fn preference_details(preference: &[String]) -> String {
    match preference {
        [] => "Specialists use providers PolyWright does not offer.".to_string(),
        names => format!(
            "Leviath’s provider preference, best first: {}.",
            names.join(", ")
        ),
    }
}

/// The specialists' card, while Leviath's provider preference leaves Meta
/// out: what that means, and "Let specialists use Meta", confirmed first,
/// since it changes the user's Leviath setup. Nothing otherwise.
pub(crate) fn specialists_card(ui: &mut Ui, ctx: &mut ConnectCtx<'_>) {
    let Some(preference) = ctx.setup.and_then(|setup| setup.meta_preference.left_out()) else {
        return;
    };
    let body = "Leviath only runs specialists on the providers it prefers, and Meta isn’t one of \
                them. Adding Meta at the end keeps your own order first.";
    let details = preference_details(preference);
    let state = &mut *ctx.state;
    let mut send = false;
    ui.add_space(space::S12);
    item(ui, Mark::Attention, SPECIALISTS_TITLE, body, &mut |ui| {
        if let Some(why) = &state.prefer_refusal {
            problem(ui, why);
            ui.add_space(space::S8);
        }
        let button = Button::primary(LET_SPECIALISTS_USE_META)
            .loading(state.preferring)
            .show(ui);
        if button.clicked() {
            state.confirming_meta = true;
        }
        let ask = widgets::Confirm {
            title: "Let specialists use Meta?",
            body: META_CONFIRM,
            confirm: LET_SPECIALISTS_USE_META,
            destructive: false,
        };
        send = widgets::confirm_popover(&button, &mut state.confirming_meta, ask) == Some(true);
        disclosure(ui, "Details", |ui| {
            let p = colors(ui);
            ui.add(egui::Label::new(Text::Caption.color(&details, p.text_tertiary)).wrap());
        });
    });
    if send {
        ctx.launcher.push(LauncherCommand::LetSpecialistsUseMeta);
        state.preferring = true;
        state.prefer_refusal = None;
    }
}

/// A key was found: use it, or paste another.
fn found_key(ui: &mut Ui, setup: &UserSetup, state: &mut ConnectUi) {
    let body = "It’s already on this computer, so the Project Agent can use it right away.";
    item(
        ui,
        Mark::Done,
        "We found your Meta API key",
        body,
        &mut |ui| {
            ui.horizontal(|ui| {
                if Button::primary("Use it").show(ui).clicked() {
                    state.connected = true;
                }
                if Button::ghost("Use a different key").show(ui).clicked() {
                    state.replacing = true;
                }
            });
            key_details(ui, setup);
        },
    );
}

/// Where the key is, for the Details.
fn key_details(ui: &mut Ui, setup: &UserSetup) {
    disclosure(ui, "Details", |ui| {
        let p = colors(ui);
        let status = &setup.credentials;
        let origin = origin_text(status.found.as_ref());
        ui.label(Text::Caption.color(origin, p.text_tertiary));
        let note = "PolyWright keeps the key in this computer’s password storage. Shared with \
                    specialists, it is also saved where Leviath, the task runner, reads it.";
        ui.add(egui::Label::new(Text::Caption.color(note, p.text_tertiary)).wrap());
        if !status.detail.is_empty() {
            let detail = Text::Caption.color(&status.detail, p.text_tertiary);
            ui.add(egui::Label::new(detail).wrap());
        }
    });
}

/// The field to paste a key into, with sharing, where to get one, and
/// Connect.
fn key_form(ui: &mut Ui, setup: &UserSetup, ctx: &mut ConnectCtx<'_>, found: bool) {
    let body = "The Project Agent needs a Meta API key to talk with you. Paste yours below.";
    let state = &mut *ctx.state;
    let mut send = false;
    item(ui, Mark::Todo, "Connect a model", body, &mut |ui| {
        let field = secret_field(ui, &mut state.key, KEY_FIELD, "Paste your Meta API key");
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        ui.add_space(space::S4);
        checkbox(ui, &mut state.share, "Also use it for specialists");
        if let Some(why) = &state.refusal {
            ui.add_space(space::S4);
            problem(ui, why);
        }
        ui.add_space(space::S8);
        ui.horizontal(|ui| {
            let ready = !state.key.trim().is_empty() && !state.saving;
            let connect = Button::primary("Connect")
                .loading(state.saving)
                .enabled(ready)
                .show(ui);
            send = ready && (connect.clicked() || entered);
            if found && !state.saving && Button::ghost("Cancel").show(ui).clicked() {
                state.replacing = false;
                state.key.clear();
                state.refusal = None;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                icons::show(ui, Icon::External, 12.0, colors(ui).accent_text);
                if link(ui, "Get a key").clicked() {
                    ui.ctx().open_url(OpenUrl::new_tab(KEY_URL));
                }
            });
        });
        key_details(ui, setup);
    });
    if send {
        let key = std::mem::take(&mut state.key).trim().to_string();
        ctx.launcher.push(LauncherCommand::StoreApiKey {
            key: Secret::new(key),
            share: state.share,
        });
        state.saving = true;
        state.refusal = None;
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
