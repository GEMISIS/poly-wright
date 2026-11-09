//! The provider commands from Settings: storing and forgetting keys,
//! signing in and out, the default provider, and letting specialists use a
//! provider.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use polywright_backend::BackendError;
use polywright_backend::CredentialProvider;
use polywright_backend::fake::FakeBackendCall;
use polywright_core::capability::{ConnectHow, ConnectOutcome, ProviderState};
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::setup::{PreferenceChange, ProviderCredential, ProviderPreference};
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, Secret, Subject};
use polywright_testkit::wait_until;

use super::support::*;
use crate::provider_setup::{SIGN_IN_NEEDS_LEVIATH, SIGN_IN_UNFINISHED, UNKNOWN_PROVIDER};

fn key() -> Secret {
    Secret::new("sk-or-v1-0123456789".to_string())
}

fn store(provider: &str) -> Command {
    Command::StoreProviderKey {
        provider: provider.to_string(),
        key: key(),
    }
}

/// A harness whose service has probed Leviath, which is ready.
fn ready(rig: Rig) -> Harness {
    let mut h = rig.start();
    h.send(Command::LoadSetup);
    h.setup();
    h.setup();
    h
}

fn calls(h: &Harness, want: &dyn Fn(&FakeBackendCall) -> bool) -> usize {
    h.rig
        .backend
        .calls()
        .iter()
        .filter(|call| want(call))
        .count()
}

fn shares(h: &Harness) -> usize {
    calls(h, &|call| matches!(call, FakeBackendCall::ShareKey { .. }))
}

fn made_default(provider: &str) -> PreferenceChange {
    PreferenceChange {
        standing: ProviderPreference::Preferred { made_default: true },
        added: vec![provider.to_string()],
    }
}

fn notices(h: &mut Harness, text: &str) -> usize {
    h.count(&|e| matches!(e, Event::Notice { text: said, .. } if said == text))
}

#[test]
fn a_provider_polywright_does_not_offer_is_refused_by_every_command() {
    let mut h = Rig::new(Vec::new()).start();
    for provider in ["meta", "anthropic"] {
        let commands = [
            store(provider),
            Command::ForgetKey(provider.to_string()),
            Command::SignIn(provider.to_string()),
            Command::SignOut(provider.to_string()),
            Command::SetDefaultProvider(provider.to_string()),
            Command::LetSpecialistsUse(provider.to_string()),
        ];
        for command in commands {
            h.send(command);
            let refused = h.refused(&Subject::Settings);
            assert_eq!(refused, UNKNOWN_PROVIDER);
            assert!(!refused.contains("Meta"));
        }
    }
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Setup(_))), 0);
    assert_eq!(
        h.rig.settings.inner.load().unwrap().default_provider,
        "openrouter"
    );
    h.stop();
}

#[test]
fn a_key_goes_to_leviath_when_it_is_ready() {
    let mut h = ready(Rig::new(Vec::new()));
    h.rig
        .backend
        .inner
        .on_share_key(Ok(made_default("openrouter")));
    h.send(Command::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: Secret::new("  sk-or-v1-0123456789\n".to_string()),
    });
    h.setup();
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::ShareKey {
        provider: "openrouter".to_string(),
        key: key(),
    }));
    assert_eq!(
        h.rig.credentials.inner.provider_status("openrouter"),
        ProviderCredential::Missing {
            detail: "no fake key for openrouter".to_string()
        },
        "Leviath keeps it, in its own store"
    );
    assert_eq!(
        notices(
            &mut h,
            "Specialists will use OpenRouter, since nothing else was set up for them."
        ),
        1
    );
    let settings = h.rig.settings.inner.load().unwrap();
    assert_eq!(settings.preferred_by_polywright, ["openrouter"]);
    assert_eq!(h.rig.reasoner.forgotten(), 1);
    assert_eq!(
        calls(&h, &|call| *call == FakeBackendCall::Providers),
        2,
        "Leviath's side is read again"
    );
    h.stop();
}

#[test]
fn a_key_is_polywrights_own_while_leviath_is_not_ready() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(store("openrouter"));
    let report = h.setup();
    assert_eq!(
        report.providers[0].state,
        ProviderCredential::Key {
            origin: polywright_core::setup::KeyOrigin::PolyWrightKeychain
        }
    );
    assert_eq!(shares(&h), 0);
    assert_eq!(h.rig.reasoner.forgotten(), 1);
    h.stop();
}

#[test]
fn a_key_leviath_refuses_is_kept_as_polywrights_own() {
    let mut h = ready(Rig::new(Vec::new()));
    h.rig
        .backend
        .inner
        .on_share_key(Err(BackendError::Unavailable("lev is gone".to_string())));
    h.send(store("openrouter"));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Your key is saved for PolyWright, but Leviath didn't take it")
    );
    h.setup();
    assert!(matches!(
        h.rig.credentials.inner.provider_status("openrouter"),
        ProviderCredential::Key { .. }
    ));
    h.stop();
}

#[test]
fn a_key_that_cannot_be_kept_anywhere_is_refused() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig.credentials.fail.set("store");
    h.send(store("openrouter"));
    assert_eq!(
        h.refused(&Subject::Settings),
        "Could not store the key for OpenRouter: the OS credential store is unavailable: locked"
    );
    h.setup();
    h.stop();
}

#[test]
fn a_key_is_checked_and_a_sign_in_provider_takes_none() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: Secret::new("short".to_string()),
    });
    assert!(h.refused(&Subject::Settings).contains("too short"));
    h.send(store("codex"));
    assert_eq!(
        h.refused(&Subject::Settings),
        "ChatGPT (OpenAI) connects with a sign-in, not a key."
    );
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Setup(_))), 0);
    assert_eq!(h.rig.reasoner.forgotten(), 0);
    h.stop();
}

#[test]
fn forgetting_a_key_while_leviath_is_not_ready_says_its_copy_stays() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig
        .credentials
        .inner
        .store_for("openrouter", &key())
        .unwrap();
    h.send(Command::ForgetKey("openrouter".to_string()));
    let notice = h.notice();
    assert!(notice.contains("Leviath isn't ready"), "{notice}");
    assert!(notice.contains("OpenRouter"), "{notice}");
    h.setup();
    assert!(matches!(
        h.rig.credentials.inner.provider_status("openrouter"),
        ProviderCredential::Missing { .. }
    ));
    assert_eq!(
        calls(&h, &|call| matches!(call, FakeBackendCall::ForgetKey(_))),
        0
    );
    assert_eq!(h.rig.reasoner.forgotten(), 1);
    h.stop();
}

#[test]
fn forgetting_a_key_takes_leviath_s_copy_too() {
    let mut h = ready(Rig::new(Vec::new()));
    h.send(Command::ForgetKey("openrouter".to_string()));
    h.setup();
    assert!(
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::ForgetKey("openrouter".to_string()))
    );
    h.rig
        .backend
        .inner
        .on_forget_key(Err(BackendError::Rejected("no such key".to_string())));
    h.send(Command::ForgetKey("openrouter".to_string()));
    assert_eq!(
        h.refused(&Subject::Settings),
        "PolyWright forgot its copy, but Leviath still holds the key for OpenRouter: no such key"
    );
    h.setup();
    h.rig.credentials.fail.set("forget");
    h.send(Command::ForgetKey("openrouter".to_string()));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not forget the key for OpenRouter: ")
    );
    h.stop();
}

#[test]
fn signing_in_needs_a_sign_in_provider_and_leviath() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::SignIn("openrouter".to_string()));
    assert_eq!(
        h.refused(&Subject::Settings),
        "OpenRouter connects with a key, not a sign-in."
    );
    h.send(Command::SignIn("codex".to_string()));
    assert_eq!(h.refused(&Subject::Settings), SIGN_IN_NEEDS_LEVIATH);
    h.send(Command::SignOut("codex".to_string()));
    assert_eq!(h.refused(&Subject::Settings), SIGN_IN_NEEDS_LEVIATH);
    assert_eq!(
        calls(&h, &|call| matches!(
            call,
            FakeBackendCall::Connect { .. } | FakeBackendCall::SignOut(_)
        )),
        0
    );
    h.stop();
}

#[test]
fn a_sign_in_leviath_will_not_start_is_said() {
    let mut h = ready(Rig::new(Vec::new()));
    h.rig
        .backend
        .inner
        .on_connect(Err(BackendError::Rejected("one at a time".to_string())));
    h.send(Command::SignIn("codex".to_string()));
    assert_eq!(
        h.refused(&Subject::Settings),
        "Couldn't start signing in to ChatGPT: one at a time"
    );
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::Connect {
        how: ConnectHow::SignIn {
            provider: "codex".to_string()
        },
        key: None,
    }));
    h.stop();
}

#[test]
fn a_provider_already_signed_in_fills_the_preference_at_once() {
    let mut h = ready(Rig::new(Vec::new()));
    h.rig
        .backend
        .inner
        .on_fill_default(Err(BackendError::Unavailable("lev is gone".to_string())));
    h.send(Command::SignIn("codex".to_string()));
    h.setup();
    assert!(
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::FillDefault("codex".to_string()))
    );
    assert_eq!(h.rig.reasoner.forgotten(), 1);
    h.stop();
}

/// The service, having probed Leviath, with sign-ins checked for quickly.
fn signing_in(tries: u32) -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.probe_backend();
    unit.service.sign_in_every_ms.store(1, Ordering::SeqCst);
    unit.service.sign_in_tries.store(tries, Ordering::SeqCst);
    unit.rig
        .backend
        .inner
        .on_connect(Ok(ConnectOutcome::OpenInBrowser {
            url: "https://auth.example/codex".to_string(),
        }));
    unit
}

/// Wait until nothing but `unit` holds its service: the sign-in watcher
/// has stopped.
fn watcher_stopped(unit: &Unit) {
    let service = &unit.service;
    wait_until("the sign-in watcher to stop", &mut || {
        Arc::strong_count(service) == 1
    });
}

fn codex(signed_in: bool) -> ProviderState {
    ProviderState {
        provider: "codex".to_string(),
        enabled: true,
        signed_in,
        account: None,
        plan: None,
    }
}

#[test]
fn a_browser_sign_in_opens_its_page_and_reports_once_the_grant_lands() {
    let unit = signing_in(50);
    unit.rig
        .backend
        .inner
        .on_provider_states(Ok(vec![codex(false)]))
        .on_provider_states(Ok(vec![codex(true)]));
    unit.rig.backend.inner.on_fill_default(Ok(PreferenceChange {
        standing: ProviderPreference::Preferred { made_default: true },
        added: vec!["codex".to_string()],
    }));
    unit.service.handle(Command::SignIn("codex".to_string()));
    watcher_stopped(&unit);
    let events = unit.events();
    assert_eq!(
        events[0],
        Event::OpenInBrowser {
            url: "https://auth.example/codex".to_string()
        }
    );
    assert!(events.iter().any(|e| matches!(e, Event::Setup(_))));
    assert!(
        events.contains(&Event::Notice {
            level: NoticeLevel::Info,
            text: "Specialists will use ChatGPT (OpenAI), since nothing else was set up for them."
                .to_string(),
        })
    );
    assert_eq!(unit.rig.reasoner.forgotten(), 1);
}

#[test]
fn a_browser_sign_in_that_never_lands_is_given_up_on() {
    let unit = signing_in(2);
    unit.rig
        .backend
        .inner
        .on_provider_states(Err(BackendError::Unavailable("lev is gone".to_string())));
    unit.service.handle(Command::SignIn("codex".to_string()));
    watcher_stopped(&unit);
    let events = unit.events();
    assert!(events.contains(&Event::Refused {
        subject: Subject::Settings,
        message: SIGN_IN_UNFINISHED.to_string(),
    }));
    assert!(!events.iter().any(|e| matches!(e, Event::Setup(_))));
}

#[test]
fn signing_out_goes_through_leviath() {
    let mut h = ready(Rig::new(Vec::new()));
    h.send(Command::SignOut("codex".to_string()));
    h.setup();
    assert!(
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::SignOut("codex".to_string()))
    );
    h.rig
        .backend
        .inner
        .on_sign_out(Err(BackendError::Rejected("not signed in".to_string())));
    h.send(Command::SignOut("codex".to_string()));
    assert_eq!(
        h.refused(&Subject::Settings),
        "Couldn't sign out of ChatGPT: not signed in"
    );
    h.setup();
    h.stop();
}

#[test]
fn the_default_provider_is_saved_and_fills_an_empty_preference() {
    // Leviath not ready: only the setting changes.
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::SetDefaultProvider("codex".to_string()));
    assert_eq!(h.setup().default_provider, "codex");
    assert_eq!(
        calls(&h, &|call| matches!(call, FakeBackendCall::FillDefault(_))),
        0
    );
    h.stop();

    let mut h = ready(Rig::new(Vec::new()));
    h.rig
        .backend
        .inner
        .on_fill_default(Ok(made_default("openrouter")));
    h.send(Command::SetDefaultProvider("codex".to_string()));
    let report = h.setup();
    assert_eq!(report.default_provider, "codex");
    assert!(report.providers[1].is_default);
    assert!(
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::FillDefault("codex".to_string()))
    );
    let settings = h.rig.settings.inner.load().unwrap();
    assert_eq!(settings.default_provider, "codex");
    assert_eq!(settings.preferred_by_polywright, ["openrouter"]);
    assert_eq!(h.rig.reasoner.forgotten(), 1);
    // A preference Leviath will not fill is only logged.
    h.rig
        .backend
        .inner
        .on_fill_default(Err(BackendError::Unavailable("lev is gone".to_string())));
    h.send(Command::SetDefaultProvider("openrouter".to_string()));
    assert_eq!(h.setup().default_provider, "openrouter");
    h.stop();
}

#[test]
fn a_default_provider_that_cannot_be_saved_is_refused() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig.settings.fail.set("save");
    h.send(Command::SetDefaultProvider("codex".to_string()));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not save your settings: ")
    );
    assert_eq!(h.setup().default_provider, "openrouter");
    assert_eq!(h.rig.reasoner.forgotten(), 0);
    h.stop();
}

#[test]
fn letting_specialists_use_a_provider_passes_what_polywright_added_before() {
    let rig = Rig::new(Vec::new()).settings(UserSettings {
        preferred_by_polywright: vec!["openrouter".to_string()],
        ..UserSettings::default()
    });
    let mut h = rig.start();
    h.rig.backend.inner.on_prefer_provider(Ok(PreferenceChange {
        standing: ProviderPreference::Preferred {
            made_default: false,
        },
        added: vec!["codex".to_string()],
    }));
    h.send(Command::LetSpecialistsUse("codex".to_string()));
    h.setup();
    assert!(
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::PreferProvider {
                provider: "codex".to_string(),
                by_polywright: vec!["openrouter".to_string()],
            })
    );
    assert_eq!(
        h.rig.settings.inner.load().unwrap().preferred_by_polywright,
        ["openrouter", "codex"]
    );
    assert_eq!(
        h.count(&|e| matches!(e, Event::Notice { .. })),
        0,
        "the user asked for it: nothing more to say"
    );
    h.stop();
}
