//! The picker of models for one rule: exactly the models Leviath knows that
//! could handle its content, the ones set up first, each with its provider,
//! its price when Leviath knows it, and Add.
//!
//! A model whose provider is not set up says how it signs in, and offers
//! "Set up" the provider: a key with a link to where to get one, or a browser
//! sign-in, passed straight through to Leviath. Connecting a provider
//! changes the user's Leviath setup, a one-way door the row marks. Once it
//! is connected the list is read again and its models can be added.
//!
//! A rule for PolyWright's own work takes Meta's Muse models only; every
//! other model shows, with Add turned off and why.

use eframe::egui::{self, Margin, Ui};
use polywright_core::capability::resolve::{Scope, is_muse};
use polywright_core::capability::{ConnectHow, ModelInfo, ProviderAuth, ProviderInfo, guide};
use polywright_core::decision::Door;
use polywright_core::{Command, Secret};

use super::rules;
use crate::model::routing::{RouteCandidates, RouteKey};
use crate::theme::{Text, colors, radius, space};
use crate::views::agents::words::{model_label, service_name};
use crate::views::common::door_badge;
use crate::views::settings_view::ProjectCtx;
use crate::widgets::{Button, Size, link, secret_field, spinner};

/// Why a model can't be added to a rule for PolyWright's own work.
pub(crate) const MUSE_ONLY: &str = "PolyWright itself runs on Meta's Muse models only. The \
    others can handle this content for agents.";

/// What the picker says while the models are listed.
pub(crate) const LISTING: &str = "Finding the models that can…";

/// What it says when no model Leviath knows can.
pub(crate) const NONE_FOUND: &str = "No model the task runner knows can do this yet.";

/// What connecting a provider changes.
pub(crate) const CONNECT_NOTE: &str =
    "Connecting it changes your Leviath setup, for every project.";

/// What a sign-in waiting in the browser says.
pub(crate) const FINISH_SIGN_IN: &str = "Finish signing in in your browser, then check again.";

/// Draw the picker for `key`, whose rule names `models`: the models it
/// adds to them, when the user adds one.
pub(crate) fn show(
    ui: &mut Ui,
    key: &RouteKey,
    models: &[String],
    project: &mut ProjectCtx<'_, '_>,
) -> Option<Vec<String>> {
    let p = colors(ui);
    let routing = project.routing;
    let asked = (key.0.trim().to_string(), key.1, Scope::Agent);
    let listed = routing.candidates.as_ref().filter(|c| c.is_for(&asked));
    let mut added = None;
    ui.add_space(space::S8);
    egui::Frame::NONE
        .fill(p.inset)
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::same(space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = space::S8;
            let waiting = routing.listing.as_ref() == Some(&asked);
            ui.horizontal(|ui| {
                ui.label(Text::Label.color("Choose a model", p.text_tertiary));
                if waiting {
                    spinner(ui, 10.0);
                }
            });
            let Some(listed) = listed else {
                ui.label(Text::Caption.color(LISTING, p.text_secondary));
                return;
            };
            if listed.models.is_empty() {
                ui.label(Text::Caption.color(NONE_FOUND, p.text_secondary));
                return;
            }
            if key.2 == Scope::InApp && listed.models.iter().any(|m| !is_muse(m)) {
                let words = Text::Caption.color(MUSE_ONLY, p.text_secondary);
                ui.add(egui::Label::new(words).wrap());
            }
            for model in &listed.models {
                if let Some(name) = candidate(ui, model, listed, key, models, project) {
                    let mut more = models.to_vec();
                    more.push(name);
                    added = Some(more);
                }
            }
        });
    added
}

/// One model: its name, provider, price and Add, or how to set its
/// provider up; the name to add, when the user adds it.
fn candidate(
    ui: &mut Ui,
    model: &ModelInfo,
    listed: &RouteCandidates,
    key: &RouteKey,
    models: &[String],
    project: &mut ProjectCtx<'_, '_>,
) -> Option<String> {
    let p = colors(ui);
    let provider = listed.providers.iter().find(|p| p.id == model.provider);
    let provider_name = provider.map_or_else(|| service_name(&model.provider), |p| p.name.clone());
    let allowed = key.2 == Scope::Agent || is_muse(model);
    let name = rules::model_name(&listed.models, model);
    let mut add = false;
    let mut set_up = false;
    egui::containers::Sides::new()
        .shrink_left()
        .spacing(space::S12)
        .show(
            ui,
            |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S2;
                    ui.label(Text::BodyStrong.color(model_label(model), p.text));
                    let mut facts = vec![model.model.clone(), provider_name.clone()];
                    if !model.configured {
                        let auth = provider.map_or(ProviderAuth::Other, |p| p.auth);
                        facts.push(format!("Not set up · {}", rules::auth_text(auth)));
                    }
                    let words = Text::Caption.color(facts.join(" · "), p.text_tertiary);
                    ui.add(egui::Label::new(words).wrap());
                    if let Some(pricing) = &model.pricing {
                        let price = rules::price_text(pricing);
                        ui.label(Text::Caption.color(price, p.text_tertiary));
                    }
                });
            },
            |ui| {
                if rules::listed(models, &listed.models, model) {
                    ui.label(Text::Caption.color("Added", p.success));
                } else if !allowed || model.configured {
                    add = Button::secondary("Add")
                        .size(Size::Small)
                        .enabled(allowed)
                        .name(format!("Add {name}"))
                        .show(ui)
                        .on_disabled_hover_text(MUSE_ONLY)
                        .clicked();
                } else if let Some(provider) = provider.filter(|p| connectable(p)) {
                    set_up = Button::secondary(format!("Set up {}", provider.name))
                        .size(Size::Small)
                        .name(format!("Set up {} for {name}", provider.name))
                        .show(ui)
                        .clicked();
                }
            },
        );
    let media = &mut project.ui_state.media;
    if set_up {
        let open = media.setting_up.as_deref() == Some(model.provider.as_str());
        media.setting_up = (!open).then(|| model.provider.clone());
        media.key.clear();
    }
    let first_of_provider = listed
        .models
        .iter()
        .find(|known| known.provider == model.provider)
        == Some(model);
    let setting_up = media.setting_up.as_deref() == Some(model.provider.as_str());
    if let Some(provider) = provider.filter(|_| setting_up && first_of_provider && allowed) {
        connect(ui, provider, key, project);
    }
    add.then_some(name)
}

/// Whether the picker can set `provider` up: by key or by sign-in.
fn connectable(provider: &ProviderInfo) -> bool {
    matches!(provider.auth, ProviderAuth::ApiKey | ProviderAuth::SignIn)
}

/// How to connect `provider`: a key, a link to get one and Connect, or a
/// browser sign-in.
fn connect(ui: &mut Ui, provider: &ProviderInfo, key: &RouteKey, project: &mut ProjectCtx<'_, '_>) {
    let p = colors(ui);
    let routing = project.routing;
    let busy = routing.connecting.as_deref() == Some(provider.id.as_str());
    let media = &mut project.ui_state.media;
    let mut sent = None;
    let mut again = false;
    egui::Frame::NONE
        .inner_margin(Margin {
            left: space::S12 as i8,
            ..Margin::ZERO
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = space::S8;
            let signing_in = routing.signing_in.as_deref() == Some(provider.id.as_str());
            match provider.auth {
                ProviderAuth::ApiKey => {
                    let name = format!("{} key", provider.name);
                    let hint = format!("Paste your {} key", provider.name);
                    secret_field(ui, &mut media.key, &name, &hint);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        let typed = !media.key.trim().is_empty();
                        let connect = Button::primary("Connect")
                            .size(Size::Small)
                            .loading(busy)
                            .enabled(typed && !busy)
                            .name(format!("Connect {}", provider.name))
                            .show(ui);
                        if connect.clicked() {
                            let key = std::mem::take(&mut media.key).trim().to_string();
                            sent = Some(Command::ConnectRouteProvider {
                                how: ConnectHow::ApiKey {
                                    provider: provider.id.clone(),
                                    get_key_url: key_url(provider),
                                },
                                key: Some(Secret::new(key)),
                            });
                        }
                        if let Some(url) = key_url(provider)
                            && link(ui, "Get a key").on_hover_text(&url).clicked()
                        {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                        }
                    });
                }
                _ if signing_in => {
                    ui.label(Text::Caption.color(FINISH_SIGN_IN, p.text_secondary));
                    again = Button::secondary("Check again")
                        .size(Size::Small)
                        .show(ui)
                        .clicked();
                }
                _ => {
                    let sign_in = Button::primary(format!("Sign in to {}", provider.name))
                        .trailing_icon(crate::icons::Icon::External)
                        .size(Size::Small)
                        .loading(busy)
                        .show(ui);
                    if sign_in.clicked() {
                        sent = Some(Command::ConnectRouteProvider {
                            how: ConnectHow::SignIn {
                                provider: provider.id.clone(),
                            },
                            key: None,
                        });
                    }
                }
            }
            ui.horizontal_wrapped(|ui| {
                door_badge(ui, Door::OneWay);
                ui.label(Text::Caption.color(CONNECT_NOTE, p.text_tertiary));
            });
        });
    project.out.outbox.extend(sent);
    if again {
        super::list(project, key);
    }
}

/// Where to get a key for `provider`, when PolyWright knows.
fn key_url(provider: &ProviderInfo) -> Option<String> {
    guide(&provider.id).map(|guide| guide.key_url.to_string())
}
