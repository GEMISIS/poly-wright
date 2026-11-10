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
use polywright_core::setup::{
    BackendStatus, PreferenceChange, ProviderCredential, ProviderPreference,
};
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, Secret, Subject};
use polywright_testkit::wait_until;

use super::support::*;
use polywright_core::provider_commands::{
    self as commands, SIGN_IN_INTERRUPTED, SIGN_IN_NEEDS_LEVIATH, SIGN_IN_UNFINISHED,
    UNKNOWN_PROVIDER,
};
use polywright_core::providers::entry;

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

/// The subject of a refusal about `provider`.
fn about(provider: &str) -> Subject {
    Subject::Provider(provider.to_string())
}

/// Wait for the next `ProviderDone` about `provider` and return its note.
fn done(h: &mut Harness, provider: &str) -> Option<String> {
    let event = h.next(
        "a provider command to finish",
        &|e| matches!(e, Event::ProviderDone { provider: id, .. } if id == provider),
    );
    match event {
        Event::ProviderDone { note, .. } => note,
        other => unreachable!("{other:?}"),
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
            let refused = h.refused(&about(provider));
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
    assert_eq!(done(&mut h, "openrouter"), None);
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
            "Specialists will use OpenRouter, since Leviath had no provider preference yet."
        ),
        1
    );
    let settings = h.rig.settings.inner.load().unwrap();
    assert_eq!(settings.preferred_by_polywright, ["openrouter"]);
    assert_eq!(
        settings.default_filled_by_polywright.as_deref(),
        Some("openrouter"),
        "the fill is recorded"
    );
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
    let missing = polywright_core::setup::BackendStatus::NotInstalled {
        hint: "install it".to_string(),
    };
    let mut h = Rig::with(Vec::new(), Vec::new(), missing).start();
    h.send(store("openrouter"));
    let report = h.setup();
    assert_eq!(
        report.providers[0].state,
        ProviderCredential::Key {
            origin: polywright_core::setup::KeyOrigin::PolyWrightKeychain
        }
    );
    assert_eq!(done(&mut h, "openrouter"), None);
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
    h.setup();
    let note = done(&mut h, "openrouter").expect("a note: the key took, with a caveat");
    assert!(
        note.starts_with("Leviath didn’t take your OpenRouter key"),
        "{note}"
    );
    assert!(note.contains("saved for the Project Agent"), "{note}");
    assert_eq!(notices(&mut h, &note), 1);
    assert_eq!(h.count(&|e| matches!(e, Event::Refused { .. })), 0);
    assert!(matches!(
        h.rig.credentials.inner.provider_status("openrouter"),
        ProviderCredential::Key { .. }
    ));
    h.stop();
}

#[test]
fn a_key_that_cannot_be_kept_anywhere_is_refused() {
    let missing = polywright_core::setup::BackendStatus::NotInstalled {
        hint: "install it".to_string(),
    };
    let mut h = Rig::with(Vec::new(), Vec::new(), missing).start();
    h.rig.credentials.fail.set("store");
    h.send(store("openrouter"));
    assert_eq!(
        h.refused(&about("openrouter")),
        "Couldn’t save your OpenRouter key — this computer’s password storage didn’t answer. \
         Unlock it and try again."
    );
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::ProviderDone { .. })), 0);
    h.stop();
}

#[test]
fn a_key_leviath_refuses_and_the_store_too_never_claims_to_be_saved() {
    let mut h = ready(Rig::new(Vec::new()));
    h.rig
        .backend
        .inner
        .on_share_key(Err(BackendError::Unavailable("lev is gone".to_string())));
    h.rig.credentials.fail.set("store");
    h.send(store("openrouter"));
    let refused = h.refused(&about("openrouter"));
    assert!(
        refused.starts_with("Couldn’t save your OpenRouter key"),
        "{refused}"
    );
    assert!(!refused.contains("saved for"), "{refused}");
    h.stop();
}

#[test]
fn a_key_is_checked_and_a_sign_in_provider_takes_none() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: Secret::new("short".to_string()),
    });
    assert!(h.refused(&about("openrouter")).contains("too short"));
    h.send(store("codex"));
    assert_eq!(
        h.refused(&about("codex")),
        "ChatGPT (OpenAI) connects with a sign-in, not a key."
    );
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Setup(_))), 0);
    assert_eq!(h.rig.reasoner.forgotten(), 0);
    h.stop();
}

#[test]
fn forgetting_a_key_while_leviath_is_not_ready_says_its_copy_stays() {
    // Never checked, it is checked first (`polywright key --forget`), and
    // found unable to serve.
    let not_installed = BackendStatus::NotInstalled {
        hint: "brew install leviath".to_string(),
    };
    let mut h = Rig::with(Vec::new(), Vec::new(), not_installed).start();
    h.rig
        .credentials
        .inner
        .store_for("openrouter", &key())
        .unwrap();
    h.send(Command::ForgetKey("openrouter".to_string()));
    h.setup();
    assert_eq!(
        done(&mut h, "openrouter"),
        Some(commands::leviath_keeps_key(entry("openrouter").unwrap()))
    );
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
    assert_eq!(done(&mut h, "openrouter"), None);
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
    h.setup();
    assert_eq!(
        done(&mut h, "openrouter"),
        Some(commands::leviath_keeps_key(entry("openrouter").unwrap()))
    );
    h.rig.credentials.fail.set("forget");
    h.send(Command::ForgetKey("openrouter".to_string()));
    assert_eq!(
        h.refused(&about("openrouter")),
        commands::key_not_forgotten(entry("openrouter").unwrap())
    );
    h.stop();
}

#[test]
fn signing_in_needs_a_sign_in_provider_and_leviath() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::SignIn("openrouter".to_string()));
    assert_eq!(
        h.refused(&about("openrouter")),
        "OpenRouter connects with a key, not a sign-in."
    );
    h.send(Command::SignIn("codex".to_string()));
    assert_eq!(h.refused(&about("codex")), SIGN_IN_NEEDS_LEVIATH);
    h.send(Command::SignOut("codex".to_string()));
    assert_eq!(h.refused(&about("codex")), SIGN_IN_NEEDS_LEVIATH);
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
        h.refused(&about("codex")),
        commands::sign_in_failed(entry("codex").unwrap())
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
    assert_eq!(done(&mut h, "codex"), None);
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
    let report = events.iter().rposition(|e| matches!(e, Event::Setup(_)));
    let finished = events.iter().position(|e| {
        *e == Event::ProviderDone {
            provider: "codex".to_string(),
            note: None,
        }
    });
    assert!(
        report.is_some() && finished > report,
        "done after its report"
    );
    assert!(
        events.contains(&Event::Notice {
            level: NoticeLevel::Info,
            text: "Specialists will use ChatGPT (OpenAI), since Leviath had no provider preference yet."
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
        subject: about("codex"),
        message: SIGN_IN_UNFINISHED.to_string(),
    }));
    assert!(!events.iter().any(|e| matches!(e, Event::Setup(_))));
}

#[test]
fn a_sign_in_check_that_breaks_is_said_never_dropped() {
    let unit = signing_in(50);
    unit.rig.backend.fail.set("states_panic");
    polywright_testkit::with_silenced_panics(|| {
        unit.service.handle(Command::SignIn("codex".to_string()));
        watcher_stopped(&unit);
    });
    let events = unit.events();
    assert!(events.contains(&Event::Refused {
        subject: about("codex"),
        message: SIGN_IN_INTERRUPTED.to_string(),
    }));
}

#[test]
fn signing_out_goes_through_leviath() {
    let mut h = ready(Rig::new(Vec::new()));
    h.send(Command::SignOut("codex".to_string()));
    h.setup();
    assert_eq!(done(&mut h, "codex"), None);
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
    h.setup();
    assert_eq!(
        h.refused(&about("codex")),
        commands::sign_out_failed(entry("codex").unwrap())
    );
    h.stop();
}

#[test]
fn the_default_provider_is_saved_and_fills_an_empty_preference() {
    // Leviath not ready: only the setting changes.
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::SetDefaultProvider("codex".to_string()));
    assert_eq!(h.setup().default_provider, "codex");
    assert_eq!(done(&mut h, "codex"), None);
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
    assert_eq!(h.setup().default_provider, "openrouter");
    assert!(
        h.refused(&about("codex"))
            .starts_with("Could not save your settings: ")
    );
    assert_eq!(h.count(&|e| matches!(e, Event::ProviderDone { .. })), 0);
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
    assert_eq!(done(&mut h, "codex"), None);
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

#[test]
fn letting_specialists_use_a_provider_leviath_refuses_is_refused_about_it() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig
        .backend
        .inner
        .on_prefer_provider(Err(BackendError::Unavailable("lev is gone".to_string())));
    h.send(Command::LetSpecialistsUse("codex".to_string()));
    h.setup();
    assert_eq!(h.refused(&about("codex")), commands::not_preferred("codex"));
    assert_eq!(h.count(&|e| matches!(e, Event::ProviderDone { .. })), 0);
    h.stop();
}

#[test]
fn a_bug_in_a_provider_command_is_refused_about_its_provider() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig.credentials.fail.set("panic:forget");
    polywright_testkit::with_silenced_panics(|| {
        h.send(Command::ForgetKey("openrouter".to_string()));
        let refused = h.refused(&about("openrouter"));
        assert!(refused.contains("changing a provider"), "{refused}");
    });
    assert_eq!(
        h.count(
            &|e| matches!(e, Event::Notice { text, .. } if text.contains("changing a provider"))
        ),
        1
    );
    h.stop();
}

fn left_out_of(preference: &[&str]) -> Result<PreferenceChange, BackendError> {
    Ok(PreferenceChange::unchanged(ProviderPreference::LeftOut {
        preference: preference.iter().map(ToString::to_string).collect(),
    }))
}

fn joined(provider: &str) -> Result<PreferenceChange, BackendError> {
    Ok(PreferenceChange {
        standing: ProviderPreference::Preferred {
            made_default: false,
        },
        added: vec![provider.to_string()],
    })
}

fn ours(names: &[&str]) -> UserSettings {
    UserSettings {
        preferred_by_polywright: names.iter().map(ToString::to_string).collect(),
        ..UserSettings::default()
    }
}

#[test]
fn a_key_or_sign_in_joins_polywright_s_own_preference_by_tier_without_asking() {
    // ChatGPT came first; OpenRouter's key joins it, and Leviath puts it
    // first by tier.
    let mut h = ready(Rig::new(Vec::new()).settings(ours(&["codex"])));
    h.rig.backend.inner.on_share_key(left_out_of(&["codex"]));
    h.rig.backend.inner.on_prefer_provider(joined("openrouter"));
    h.send(store("openrouter"));
    h.setup();
    assert_eq!(done(&mut h, "openrouter"), None);
    assert!(
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::PreferProvider {
                provider: "openrouter".to_string(),
                by_polywright: vec!["codex".to_string()],
            })
    );
    assert_eq!(
        h.rig.settings.inner.load().unwrap().preferred_by_polywright,
        ["codex", "openrouter"]
    );
    h.stop();

    // OpenRouter's key came first; the ChatGPT sign-in joins it.
    let mut h = ready(Rig::new(Vec::new()).settings(ours(&["openrouter"])));
    h.rig
        .backend
        .inner
        .on_fill_default(left_out_of(&["openrouter"]));
    h.rig.backend.inner.on_prefer_provider(joined("codex"));
    h.send(Command::SignIn("codex".to_string()));
    h.setup();
    assert_eq!(done(&mut h, "codex"), None);
    assert_eq!(
        h.rig.settings.inner.load().unwrap().preferred_by_polywright,
        ["openrouter", "codex"]
    );
    assert_eq!(
        h.count(&|e| matches!(e, Event::Notice { .. })),
        0,
        "joining is not a fill: no notice"
    );
    h.stop();
}

#[test]
fn taking_away_a_provider_polywright_preferred_takes_it_out_of_the_preference() {
    let mut h = ready(Rig::new(Vec::new()).settings(ours(&["openrouter", "codex"])));
    let gone = polywright_core::setup::Withdrawal {
        removed: true,
        promoted: None,
    };
    h.rig.backend.inner.on_withdraw_provider(Ok(gone));
    // Leviath removed the key, then could not list the models again: it
    // answers an error, and the provider is gone all the same.
    h.rig
        .backend
        .inner
        .on_forget_key(Err(BackendError::Unavailable("no refresh".to_string())));
    h.send(Command::ForgetKey("openrouter".to_string()));
    h.setup();
    assert!(done(&mut h, "openrouter").is_some(), "the error is said");
    h.send(Command::SignOut("codex".to_string()));
    h.setup();
    assert_eq!(done(&mut h, "codex"), None);
    let calls = h.rig.backend.calls();
    // No record of a fill: a provider PolyWright added is taken as the one
    // it filled the default with, and may move among what it added.
    for (provider, ours) in [
        ("openrouter", vec!["openrouter", "codex"]),
        ("codex", vec!["codex"]),
    ] {
        let withdrawn = FakeBackendCall::WithdrawProvider {
            provider: provider.to_string(),
            own_default: Some(ours.iter().map(ToString::to_string).collect()),
        };
        assert!(calls.contains(&withdrawn), "{calls:?}");
    }
    let settings = h.rig.settings.inner.load().unwrap();
    assert!(settings.preferred_by_polywright.is_empty());
    h.stop();
}

#[test]
fn a_promoted_default_is_recorded_and_a_default_of_the_users_is_not_moved() {
    // PolyWright filled the default with OpenRouter; forgetting it promotes
    // ChatGPT, which is then the provider PolyWright filled it with.
    let filled = UserSettings {
        default_filled_by_polywright: Some("openrouter".to_string()),
        ..ours(&["openrouter", "codex"])
    };
    let mut h = ready(Rig::new(Vec::new()).settings(filled));
    let promoted = polywright_core::setup::Withdrawal {
        removed: true,
        promoted: Some("codex".to_string()),
    };
    h.rig.backend.inner.on_withdraw_provider(Ok(promoted));
    h.send(Command::ForgetKey("openrouter".to_string()));
    h.setup();
    assert_eq!(done(&mut h, "openrouter"), None);
    let settings = h.rig.settings.inner.load().unwrap();
    assert_eq!(settings.preferred_by_polywright, ["codex"]);
    assert_eq!(
        settings.default_filled_by_polywright.as_deref(),
        Some("codex")
    );
    h.stop();

    // The record names ChatGPT, so OpenRouter's removal is told PolyWright
    // has no default of its own to move.
    let filled = UserSettings {
        default_filled_by_polywright: Some("codex".to_string()),
        ..ours(&["codex", "openrouter"])
    };
    let mut h = ready(Rig::new(Vec::new()).settings(filled));
    h.send(Command::ForgetKey("openrouter".to_string()));
    h.setup();
    assert_eq!(done(&mut h, "openrouter"), None);
    let withdrawn = FakeBackendCall::WithdrawProvider {
        provider: "openrouter".to_string(),
        own_default: None,
    };
    assert!(h.rig.backend.calls().contains(&withdrawn));
    h.stop();
}
