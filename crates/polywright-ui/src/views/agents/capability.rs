//! The card for a task that needs a model that can handle some content:
//! "Needs a model that can read 3D models (.obj)".
//!
//! Its states, each designed:
//!
//! - **available:** a model the user has fits, so the card is one quiet
//!   line saying which;
//! - **connect:** a service the user has not connected has models that fit:
//!   its name and models, and a key (with "Get a key") and Connect, or Sign
//!   in, which opens the browser and then says to finish there;
//! - **web research:** nothing known fits, so the card asks, as the one-way
//!   door it is, whether PolyWright may search the web, which installs web
//!   search tools for every agent; a Brave Search key is optional;
//! - **searching:** live, with how long it has run and what it reads now;
//! - **found:** what the search found, its sources, and the next step;
//! - **script review:** a found provider script, shown whole with line
//!   numbers in a warning-toned card, to approve or decline;
//! - **checking:** while a connection is made and the models are checked;
//! - **connected**, folded to one line;
//! - **failed:** the reason in plain words, Details, and Retry;
//! - **set aside:** after Not now, Decline or Dismiss, one quiet line.

use eframe::egui::{self, Align, Layout, Margin, Stroke, Ui, vec2};
use polywright_core::capability::{ConnectHow, ModelInfo, ScoutFinding};
use polywright_core::{Command, Secret};

use super::code::code_view;
use super::{fact, folded, words};
use crate::detail::AgentView;
use crate::icons::{self, Icon};
use crate::model::Model;
use crate::model::agents::{Closed, Request, Sent, Step};
use crate::theme::{Text, Tone, colors, radius, space};
use crate::views::common::{self, door_badge};
use crate::views::messages::{self, icon_tile, thinking, trailing};
use crate::views::task_card::{TILE, elapsed_text, indented};
use crate::views::{Out, UiState};
use crate::widgets::{Button, IconButton, Size, disclosure, link, secret_field, spinner, tag};

/// What a sign-in says while the user finishes it in their browser.
pub(crate) const FINISH_SIGN_IN: &str = "Finish signing in in your browser…";

/// What a sign-in says about how long it may take.
pub(crate) const SIGN_IN_NOTE: &str =
    "It can take a few minutes. This card updates once you’re signed in.";

/// What the key's caption promises.
pub(crate) const KEY_PROMISE: &str =
    "Your key goes straight to the task runner. PolyWright doesn’t keep it.";

/// The most models a card lists by name before "+N more".
const MODELS_SHOWN: usize = 4;

/// What heads the steps to get a key or a subscription.
pub(crate) const STEPS_TITLE: &str = "How to get access";

/// Draw the card for `request`.
pub(crate) fn show(
    ui: &mut Ui,
    request: &Request,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    if let Some(closed) = request.closed {
        folded(
            ui,
            Icon::Close,
            Tone::Neutral,
            &closed_line(request, closed),
            None,
        );
        return;
    }
    match &request.step {
        Step::Available(route) => {
            let text = format!("{} with {}.", fits_line(request), words::route_text(route));
            folded(ui, Icon::Check, Tone::Success, &text, None);
        }
        Step::Connected(route) => {
            let text = format!(
                "Connected. {} with {}.",
                fits_line(request),
                words::route_text(route)
            );
            folded(ui, Icon::Check, Tone::Success, &text, None);
        }
        Step::Found(ScoutFinding {
            how: ConnectHow::Script { .. },
            ..
        }) => warning_card(ui, &mut |ui| contents(ui, request, model, ui_state, out)),
        _ => common::card(ui, &mut |ui| contents(ui, request, model, ui_state, out)),
    }
}

/// What a request that is met says: `Mesh checker can read 3D models
/// (.obj)`.
fn fits_line(request: &Request) -> String {
    let who = if request.for_what.is_empty() {
        "This task"
    } else {
        request.for_what.as_str()
    };
    format!("{who} can {}", words::can_phrase(&request.needs))
}

/// What a request the user set aside says.
pub(crate) fn closed_line(request: &Request, closed: Closed) -> String {
    let can = words::can_phrase(&request.needs);
    match closed {
        Closed::NotNow => {
            format!("Not now. PolyWright won’t search the web for a model that can {can}.")
        }
        Closed::ScriptDeclined => "You declined the script. Nothing was installed.".to_string(),
        Closed::Dismissed => format!(
            "Dismissed: {}.",
            lower_first(&words::needs_title(&request.needs))
        ),
    }
}

/// `text` with its first letter in lowercase.
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

/// A card in the warning tone, for a one-way door: the raised fill, edged
/// in the warning color.
fn warning_card(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.warning.gamma_multiply(0.55)))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S16 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

/// The open card: its header, then what its step shows.
fn contents(
    ui: &mut Ui,
    request: &Request,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    header(ui, request, out);
    let mut inner = |ui: &mut Ui| {
        ui.add_space(space::S4);
        if let Some(refused) = &request.refusal {
            failure(ui, refused);
            ui.add_space(space::S12);
        }
        body(ui, request, model, ui_state, out);
    };
    if reviewing(request) {
        // A script reads best at the card's full width.
        ui.add_space(space::S8);
        inner(ui);
    } else {
        indented(ui, &mut inner);
    }
}

/// Whether `request` waits for the user to review a script.
fn reviewing(request: &Request) -> bool {
    matches!(
        &request.step,
        Step::Found(ScoutFinding {
            how: ConnectHow::Script { .. },
            ..
        })
    )
}

/// The header: an icon for the step, the title, what it is for, and
/// Dismiss.
fn header(ui: &mut Ui, request: &Request, out: &mut Out<'_>) {
    let p = colors(ui);
    let (icon, tone, title) = match &request.step {
        Step::Found(ScoutFinding {
            how: ConnectHow::Script { .. },
            ..
        }) => (
            Icon::Warning,
            Tone::Warning,
            "Review this script before it runs".to_string(),
        ),
        Step::Scouting { .. } => (Icon::Search, Tone::Info, words::needs_title(&request.needs)),
        Step::Research | Step::Found(_) | Step::NothingFound => (
            Icon::Search,
            Tone::Warning,
            words::needs_title(&request.needs),
        ),
        _ => (
            Icon::Sparkle,
            Tone::Warning,
            words::needs_title(&request.needs),
        ),
    };
    let tone = if request.refusal.is_some() {
        Tone::Danger
    } else if request.sent.is_some() {
        Tone::Info
    } else {
        tone
    };
    let icon = if tone == Tone::Danger {
        Icon::Close
    } else {
        icon
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        icon_tile(ui, icon, TILE, tone);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if request.sent.is_none() {
                let name = format!("Dismiss the request for {}", request.for_what);
                let dismiss = IconButton::new(Icon::Close, name)
                    .size(Size::Small)
                    .show(ui);
                if dismiss.clicked() {
                    out.outbox
                        .push(Command::DismissCapability(request.id.clone()));
                }
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = space::S2;
                ui.add(egui::Label::new(Text::BodyStrong.color(title, p.text)).wrap());
                if !request.for_what.is_empty() {
                    let line = format!("for {}", request.for_what);
                    ui.label(Text::Mono.color(line, p.text_tertiary));
                }
            });
        });
    });
}

/// Why the last step failed: the x and the words, on the failure tint.
fn failure(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.danger_subtle)
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S8 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                let (rect, _) = ui.allocate_exact_size(vec2(12.0, 18.0), egui::Sense::hover());
                let mark = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(12.0));
                icons::paint(ui.painter(), mark, Icon::Close, p.danger);
                ui.add(egui::Label::new(Text::Callout.color(text, p.text)).wrap());
            });
        });
}

/// What the card's step shows.
fn body(ui: &mut Ui, request: &Request, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    match &request.step {
        Step::Connect(offer) => {
            let count = offer.models.len();
            let models = if count == 1 { "a model" } else { "models" };
            let text = format!(
                "{} has {models} that can {}. Connect it to use them here.",
                offer.provider.name,
                words::can_phrase(&request.needs)
            );
            label(ui, &format!("Connect {}", offer.provider.name));
            callout(ui, &text);
            model_tags(ui, &offer.models);
            more(ui, request);
            connect(ui, request, &offer.how, &offer.provider.name, ui_state, out);
        }
        Step::Research => research(ui, request, ui_state, out),
        Step::Scouting { since } => scouting(ui, request, model, *since, out),
        Step::Found(finding) => found(ui, request, finding, ui_state, out),
        Step::SignIn { url, code } => sign_in(ui, request, url, code.as_deref(), out),
        // A met request folds before its card is drawn.
        Step::NothingFound | Step::Available(_) | Step::Connected(_) => {
            nothing_found(ui, request, out);
        }
    }
}

/// The search found nothing: say so, and offer to search again.
fn nothing_found(ui: &mut Ui, request: &Request, out: &mut Out<'_>) {
    let text = format!(
        "The search didn’t find a model that {}.",
        words::files_phrase(&request.needs)
    );
    callout(ui, &text);
    more(ui, request);
    trailing(ui, &mut |ui| {
        let again = Button::secondary("Search again").size(Size::Small).show(ui);
        if again.clicked() {
            out.outbox.push(allow(request, None));
        }
    });
}

/// A small label in spaced capitals, over a part of the card.
fn label(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    ui.label(Text::Label.color(text, p.text_tertiary));
    ui.add_space(space::S4);
}

/// The Details disclosure, with room around it, before a step's actions.
fn more(ui: &mut Ui, request: &Request) {
    ui.add_space(space::S4);
    disclosure(ui, "Details", |ui| details(ui, request));
    ui.add_space(space::S8);
}

/// Secondary text that wraps.
fn callout(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    ui.add(egui::Label::new(Text::Callout.color(text, p.text_secondary)).wrap());
}

/// The models a service offers, as tags, the first few by name.
fn model_tags(ui: &mut Ui, models: &[ModelInfo]) {
    if models.is_empty() {
        return;
    }
    ui.add_space(space::S8);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S4 + 2.0, space::S4 + 2.0);
        for model in models.iter().take(MODELS_SHOWN) {
            tag(ui, words::model_label(model), Tone::Neutral);
        }
        if models.len() > MODELS_SHOWN {
            let more = format!("+{} more", models.len() - MODELS_SHOWN);
            ui.label(Text::Caption.color(more, colors(ui).text_tertiary));
        }
    });
}

/// The model ids an endpoint or script serves, as tags.
fn id_tags(ui: &mut Ui, ids: &[String]) {
    let models: Vec<ModelInfo> = ids
        .iter()
        .map(|id| ModelInfo {
            provider: String::new(),
            model: id.clone(),
            display_name: None,
            input_types: Vec::new(),
            output_types: Vec::new(),
            supports_tools: false,
            context_window: None,
            configured: false,
            pricing: None,
        })
        .collect();
    model_tags(ui, &models);
}

/// The key being entered for `request`, taken out to send: `None` when
/// none was typed.
fn take_key(ui_state: &mut UiState, request: &Request) -> Option<Secret> {
    let key = ui_state.agents.keys.remove(&request.id).unwrap_or_default();
    let key = key.trim();
    (!key.is_empty()).then(|| Secret::new(key.to_string()))
}

/// Whether a key has been typed for `request`.
fn has_key(ui_state: &UiState, request: &Request) -> bool {
    ui_state
        .agents
        .keys
        .get(&request.id)
        .is_some_and(|key| !key.trim().is_empty())
}

/// The key field for `service`, in the row of its Connect button.
fn key_field(ui: &mut Ui, request: &Request, service: &str, ui_state: &mut UiState) {
    let key = ui_state.agents.keys.entry(request.id.clone()).or_default();
    let name = format!("{service} key");
    let hint = format!("Paste your {service} key");
    secret_field(ui, key, &name, &hint);
}

/// The primary button's label: `label`, or Retry after a failure.
fn action_label(request: &Request, label: &str) -> String {
    if request.refusal.is_some() {
        "Retry".to_string()
    } else {
        label.to_string()
    }
}

/// How to connect `service`: a key and Connect, a sign-in, or an endpoint
/// with its key when it takes one; a script is reviewed first.
fn connect(
    ui: &mut Ui,
    request: &Request,
    how: &ConnectHow,
    service: &str,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let busy = request.sent.is_some();
    match how {
        ConnectHow::ApiKey {
            get_key_url, steps, ..
        } => {
            guide(ui, steps);
            key_row(ui, request, how, service, ui_state, out);
            ui.add_space(space::S4);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                if let Some(url) = get_key_url.as_deref().filter(|url| messages::safe_url(url))
                    && link(ui, "Get a key").on_hover_text(url).clicked()
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                ui.label(Text::Caption.color(KEY_PROMISE, colors(ui).text_tertiary));
            });
        }
        ConnectHow::SignIn { .. } => {
            let mut clicked = false;
            ui.horizontal(|ui| {
                clicked = Button::primary(action_label(request, "Sign in"))
                    .trailing_icon(Icon::External)
                    .size(Size::Small)
                    .loading(busy)
                    .name(format!("Sign in to {service}"))
                    .show(ui)
                    .clicked();
                let note = if busy {
                    "Opening your browser…".to_string()
                } else {
                    format!("Opens {service} in your browser.")
                };
                ui.label(Text::Caption.color(note, colors(ui).text_tertiary));
            });
            if clicked {
                out.outbox.push(Command::ConnectProvider {
                    request: request.id.clone(),
                    how: how.clone(),
                    key: None,
                });
            }
        }
        ConnectHow::Endpoint {
            base_url,
            models,
            needs_key,
            ..
        } => {
            fact(ui, "Connects to", &words::host(base_url));
            id_tags(ui, models);
            ui.add_space(space::S4);
            if *needs_key {
                key_row(ui, request, how, service, ui_state, out);
            } else {
                trailing(ui, &mut |ui| {
                    connect_button(ui, request, how, service, true, out)
                });
            }
        }
        ConnectHow::Script {
            source,
            base_url,
            models,
            needs_key,
            steps,
            ..
        } => {
            let script = Script {
                how,
                source,
                base_url: base_url.as_deref(),
                models,
                needs_key: *needs_key,
                steps,
                service,
            };
            review(ui, request, &script, ui_state, out);
        }
    }
    if request.sent == Some(Sent::Connecting) {
        ui.add_space(space::S8);
        checking(ui, service);
    }
}

/// The steps to get a key or a subscription, numbered, under a quiet
/// title; nothing when there are none.
fn guide(ui: &mut Ui, steps: &[String]) {
    if steps.is_empty() {
        return;
    }
    let p = colors(ui);
    ui.label(Text::Label.color(STEPS_TITLE, p.text_tertiary));
    ui.add_space(space::S4);
    for (i, step) in steps.iter().enumerate() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.label(Text::Callout.color(format!("{}.", i + 1), p.text_tertiary));
            ui.add(egui::Label::new(Text::Callout.color(step, p.text)).wrap());
        });
    }
    ui.add_space(space::S8);
}

/// "Connecting OpenAI and checking its models…", with a spinner.
fn checking(ui: &mut Ui, service: &str) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        spinner(ui, 12.0);
        let line = format!("Connecting {service} and checking its models…");
        ui.label(Text::Callout.color(line, p.text_secondary));
    });
}

/// A key field with Connect beside it.
fn key_row(
    ui: &mut Ui,
    request: &Request,
    how: &ConnectHow,
    service: &str,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let ready = has_key(ui_state, request);
    let mut sent = false;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut send = None;
            connect_button_into(ui, request, service, ready, &mut send);
            sent = send.is_some();
            ui.add_enabled_ui(request.sent.is_none(), |ui| {
                key_field(ui, request, service, ui_state);
            });
        });
    });
    if sent {
        let key = take_key(ui_state, request);
        out.outbox.push(Command::ConnectProvider {
            request: request.id.clone(),
            how: how.clone(),
            key,
        });
    }
}

/// Connect, in a row: whether it was clicked goes in `send`.
fn connect_button_into(
    ui: &mut Ui,
    request: &Request,
    service: &str,
    ready: bool,
    send: &mut Option<()>,
) {
    let clicked = Button::primary(action_label(request, "Connect"))
        .size(Size::Regular)
        .min_width(96.0)
        .loading(request.sent.is_some())
        .enabled(ready)
        .name(format!("Connect {service}"))
        .show(ui)
        .clicked();
    if clicked {
        *send = Some(());
    }
}

/// Connect on its own, for a service that takes no key.
fn connect_button(
    ui: &mut Ui,
    request: &Request,
    how: &ConnectHow,
    service: &str,
    ready: bool,
    out: &mut Out<'_>,
) {
    let mut send = None;
    connect_button_into(ui, request, service, ready, &mut send);
    if send.is_some() {
        out.outbox.push(Command::ConnectProvider {
            request: request.id.clone(),
            how: how.clone(),
            key: None,
        });
    }
}

/// The command that allows web research for `request`.
fn allow(request: &Request, brave_key: Option<Secret>) -> Command {
    Command::AllowWebResearch {
        request: request.id.clone(),
        allow: true,
        brave_key,
    }
}

/// Asking to search the web: what it would do, that it is a one-way door,
/// an optional Brave Search key, and Allow or Not now.
fn research(ui: &mut Ui, request: &Request, ui_state: &mut UiState, out: &mut Out<'_>) {
    let p = colors(ui);
    let none = format!(
        "No model you have can {}.",
        words::can_phrase(&request.needs)
    );
    callout(ui, &none);
    ui.add_space(space::S12);
    egui::Frame::NONE
        .stroke(Stroke::new(1.0, p.warning.gamma_multiply(0.45)))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::same(space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            door_badge(ui, polywright_core::decision::Door::OneWay);
            ui.add_space(space::S8);
            let text = format!(
                "PolyWright can search the web for a model that {}. This installs web search \
                 tools for all your agents.",
                words::files_phrase(&request.needs)
            );
            ui.add(egui::Label::new(Text::Callout.color(text, p.text)).wrap());
        });
    ui.add_space(space::S12);
    let busy = request.sent == Some(Sent::Researching);
    let brave = ui_state
        .agents
        .brave_keys
        .entry(request.id.clone())
        .or_default();
    ui.add_enabled_ui(!busy, |ui| {
        secret_field(
            ui,
            brave,
            "Brave Search key (optional)",
            "Brave Search key (optional)",
        );
    });
    ui.add_space(space::S4);
    let note = "Optional. With a key, searches go through Brave Search.";
    ui.label(Text::Caption.color(note, p.text_tertiary));
    ui.add_space(space::S4);
    more(ui, request);
    let mut answer = None;
    trailing(ui, &mut |ui| {
        let allow = Button::primary(action_label(request, "Allow"))
            .size(Size::Small)
            .min_width(88.0)
            .loading(busy)
            .name("Allow web research")
            .show(ui);
        if allow.clicked() {
            answer = Some(true);
        }
        let later = Button::secondary("Not now")
            .size(Size::Small)
            .enabled(!busy)
            .show(ui);
        if later.clicked() {
            answer = Some(false);
        }
        if busy {
            ui.label(Text::Caption.color("Installing web search tools…", p.text_tertiary));
        }
    });
    let Some(yes) = answer else {
        return;
    };
    let key = ui_state.agents.brave_keys.remove(&request.id);
    let key = key
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
        .map(Secret::new);
    let command = if yes {
        allow(request, key)
    } else {
        Command::AllowWebResearch {
            request: request.id.clone(),
            allow: false,
            brave_key: None,
        }
    };
    out.outbox.push(command);
}

/// The search at work: a live line, how long it has run, and what the
/// scout reads now, when it says.
fn scouting(ui: &mut Ui, request: &Request, model: &Model, since: f64, out: &mut Out<'_>) {
    let p = colors(ui);
    thinking(ui, "Searching the web…");
    let now = ui.input(|input| input.time);
    let mut progress = format!(
        "For a model that {} · {}",
        words::files_phrase(&request.needs),
        elapsed_text(now - since)
    );
    let detail = model
        .activities
        .items()
        .iter()
        .filter(|activity| activity.finished.is_none())
        .filter(|activity| activity.label.to_lowercase().contains("scout"))
        .find_map(|activity| activity.detail_for(AgentView::Everything));
    if let Some(detail) = detail {
        progress = format!("{progress} · {detail}");
    }
    ui.add_space(space::S4);
    ui.horizontal(|ui| {
        ui.add_space(16.0);
        ui.add(egui::Label::new(Text::Caption.color(progress, p.text_tertiary)).wrap());
    });
    ui.add_space(space::S4);
    more(ui, request);
    if request.refusal.is_some() {
        ui.add_space(space::S12);
        trailing(ui, &mut |ui| {
            if Button::primary("Retry")
                .size(Size::Small)
                .show(ui)
                .clicked()
            {
                out.outbox.push(allow(request, None));
            }
        });
    }
}

/// What the search found: its summary, its sources, and the next step.
fn found(
    ui: &mut Ui,
    request: &Request,
    finding: &ScoutFinding,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    if !matches!(finding.how, ConnectHow::Script { .. }) {
        ui.label(Text::Label.color("What the search found", p.text_tertiary));
        ui.add_space(space::S4);
    }
    messages::markdown(ui, &finding.summary);
    sources(ui, &finding.sources);
    ui.add_space(space::S8);
    let service = match &finding.how {
        ConnectHow::ApiKey { provider, .. } | ConnectHow::SignIn { provider } => {
            words::service_name(provider).unwrap_or_else(|| "this provider".to_string())
        }
        ConnectHow::Endpoint { name, .. } | ConnectHow::Script { name, .. } => name.clone(),
    };
    if !matches!(finding.how, ConnectHow::Script { .. }) {
        more(ui, request);
        crate::widgets::divider(ui);
        ui.add_space(space::S12);
        label(ui, &format!("Connect {service}"));
    }
    connect(ui, request, &finding.how, &service, ui_state, out);
}

/// The pages a finding came from, as links by site.
fn sources(ui: &mut Ui, sources: &[String]) {
    let shown: Vec<&String> = sources
        .iter()
        .filter(|url| messages::safe_url(url))
        .collect();
    if shown.is_empty() {
        return;
    }
    let p = colors(ui);
    ui.add_space(space::S8);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.label(Text::Caption.color("Sources", p.text_tertiary));
        for url in shown {
            if link(ui, &words::source_label(url))
                .on_hover_text(url.as_str())
                .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        }
    });
}

/// A provider script and what it connects.
#[derive(Clone, Copy)]
struct Script<'a> {
    /// How it connects, whole, to pass through.
    how: &'a ConnectHow,
    /// Its full source.
    source: &'a str,
    /// Where the API it talks to lives, when it says.
    base_url: Option<&'a str>,
    /// The model ids it serves.
    models: &'a [String],
    /// Whether it takes a key.
    needs_key: bool,
    /// How to get what it takes, one step each.
    steps: &'a [String],
    /// The service's name.
    service: &'a str,
}

/// A found provider script, to read whole before approving: the one-way
/// door, what it connects to and serves, its source with line numbers, its
/// key when it takes one, and Approve or Decline.
fn review(
    ui: &mut Ui,
    request: &Request,
    script: &Script<'_>,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let Script {
        how,
        source,
        base_url,
        models,
        needs_key,
        steps,
        service,
    } = *script;
    let p = colors(ui);
    ui.horizontal(|ui| {
        door_badge(ui, polywright_core::decision::Door::OneWay);
    });
    ui.add_space(space::S8);
    let text = format!(
        "This script connects {service} so {} can {}. It runs on your computer, so read all \
         of it before you approve.",
        if request.for_what.is_empty() {
            "the task"
        } else {
            request.for_what.as_str()
        },
        words::can_phrase(&request.needs)
    );
    ui.add(egui::Label::new(Text::Callout.color(text, p.text)).wrap());
    ui.add_space(space::S8);
    let target = base_url.map_or_else(|| "Nothing stated".to_string(), words::host);
    fact(ui, "Connects to", &target);
    if !models.is_empty() {
        fact(ui, "Models", &models.join(", "));
    }
    ui.add_space(space::S8);
    code_view(ui, source, &request.id.0);
    ui.add_space(space::S4);
    more(ui, request);
    guide(ui, steps);
    if needs_key {
        ui.add_enabled_ui(request.sent.is_none(), |ui| {
            key_field(ui, request, service, ui_state);
        });
    }
    ui.add_space(space::S12);
    let ready = !needs_key || has_key(ui_state, request);
    let busy = request.sent.is_some();
    let mut answer = None;
    trailing(ui, &mut |ui| {
        let approve = Button::primary(action_label(request, "Approve"))
            .size(Size::Small)
            .min_width(88.0)
            .loading(busy)
            .enabled(ready)
            .name("Approve the script")
            .show(ui);
        if approve.clicked() {
            answer = Some(true);
        }
        let decline = Button::secondary("Decline")
            .size(Size::Small)
            .enabled(!busy)
            .name("Decline the script")
            .show(ui);
        if decline.clicked() {
            answer = Some(false);
        }
    });
    let Some(approve) = answer else {
        return;
    };
    out.outbox.push(Command::ApproveScript {
        request: request.id.clone(),
        approve,
    });
    if approve && needs_key {
        let key = take_key(ui_state, request);
        out.outbox.push(Command::ConnectProvider {
            request: request.id.clone(),
            how: how.clone(),
            key,
        });
    }
}

/// Signing in in the browser: what to do there, the code to enter if the
/// service gives one, a way back to the page, and Retry after a failure.
fn sign_in(ui: &mut Ui, request: &Request, url: &str, code: Option<&str>, out: &mut Out<'_>) {
    let p = colors(ui);
    if request.refusal.is_none() {
        ui.horizontal(|ui| {
            spinner(ui, 12.0);
            ui.label(Text::Body.color(FINISH_SIGN_IN, p.text));
        });
    }
    if let Some(code) = code {
        ui.add_space(space::S8);
        ui.horizontal(|ui| {
            ui.label(Text::Callout.color("Enter this code there:", p.text_secondary));
            ui.label(
                Text::Mono
                    .rich(code)
                    .font(crate::theme::font(16.0, crate::theme::Weight::Mono))
                    .color(p.text),
            );
        });
    }
    if request.refusal.is_none() {
        ui.add_space(space::S4);
        ui.label(Text::Caption.color(SIGN_IN_NOTE, p.text_tertiary));
    }
    ui.add_space(space::S8);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        if messages::safe_url(url) && link(ui, "Open the sign-in page again").clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        let how = request
            .connecting
            .as_ref()
            .filter(|_| request.refusal.is_some());
        if let Some(how) = how
            && Button::primary("Retry")
                .size(Size::Small)
                .show(ui)
                .clicked()
        {
            out.outbox.push(Command::ConnectProvider {
                request: request.id.clone(),
                how: how.clone(),
                key: None,
            });
        }
    });
    ui.add_space(space::S4);
    more(ui, request);
}

/// How a request will be connected, as Details says it.
fn how_line(how: &ConnectHow) -> String {
    match how {
        ConnectHow::ApiKey { provider, .. } => format!("API key for {provider}"),
        ConnectHow::SignIn { provider } => format!("Browser sign-in to {provider}"),
        ConnectHow::Endpoint { name, base_url, .. } => {
            format!("OpenAI-compatible endpoint {name} at {base_url}")
        }
        ConnectHow::Script { name, base_url, .. } => format!(
            "Rhai provider script {name}{}",
            base_url
                .as_deref()
                .map_or_else(String::new, |url| format!(" for {url}"))
        ),
    }
}

/// The technical details: the request, the content types, how it would be
/// connected and where it goes.
fn details(ui: &mut Ui, request: &Request) {
    let p = colors(ui);
    let mut lines = vec![format!("Request {}", request.id.0)];
    for need in &request.needs {
        lines.push(format!("Needs {} ({:?})", need.mime, need.direction));
    }
    match &request.step {
        Step::Connect(offer) => {
            lines.push(how_line(&offer.how));
            let ids: Vec<&str> = offer.models.iter().map(|m| m.model.as_str()).collect();
            lines.push(format!("Models: {}", ids.join(", ")));
        }
        Step::Found(finding) => {
            lines.push(how_line(&finding.how));
            lines.extend(finding.sources.iter().cloned());
        }
        Step::SignIn { url, .. } => lines.push(format!("Sign-in page: {url}")),
        Step::Research => lines.push(
            "Allowing installs Leviath’s web_search and web_fetch tools in ~/.leviath/tools, \
             for every agent."
                .to_string(),
        ),
        _ => {}
    }
    lines.push(
        "Keys and connections go straight to Leviath’s provider settings; PolyWright stores \
         nothing."
            .to_string(),
    );
    for line in lines {
        ui.add(egui::Label::new(Text::Mono.color(line, p.text_secondary)).wrap());
    }
}
