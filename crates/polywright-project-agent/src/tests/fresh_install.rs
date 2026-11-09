//! A fresh install: a Leviath that can serve but has no provider yet gets
//! the user's key, and becomes ready without a restart; a key only
//! PolyWright keeps is offered to it on the user's next gesture, never on a
//! passive load; and a `lev` too old for PolyWright's provider settings is
//! a setup item of its own.

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::{BackendError, CredentialProvider};
use polywright_core::provider_commands::SIGN_IN_NEEDS_LEVIATH;
use polywright_core::provider_view::{GIVE_KEY_REMEDY, NO_PROVIDER};
use polywright_core::settings::SettingsStore;
use polywright_core::setup::{
    BackendStatus, KeyOrigin, LEVIATH_OUTDATED, PreferenceChange, ProviderCredential,
    ProviderPreference,
};
use polywright_core::{Command, Event, Secret, Subject};

use super::support::*;

fn key() -> Secret {
    Secret::new("sk-or-v1-0123456789".to_string())
}

/// What a fresh Leviath's check says: it serves, but its default provider
/// is not set up.
fn fresh() -> BackendStatus {
    BackendStatus::NeedsProvider {
        problem: "Leviath is not ready: resolve: default_provider = 'anthropic' is not \
                  configured. Run `lev setup` to add a provider."
            .to_string(),
        remedy: "Run `lev setup` to configure a model provider, then check again.".to_string(),
    }
}

fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 1.0".to_string(),
    }
}

/// A harness on a fresh Leviath that has loaded its setup.
fn loaded() -> Harness {
    let mut h = Rig::with(Vec::new(), Vec::new(), fresh()).start();
    h.send(Command::LoadSetup);
    h.setup();
    h.setup();
    h
}

fn count(h: &Harness, want: &dyn Fn(&FakeBackendCall) -> bool) -> usize {
    h.rig
        .backend
        .calls()
        .iter()
        .filter(|call| want(call))
        .count()
}

fn shares(h: &Harness) -> usize {
    count(h, &|call| matches!(call, FakeBackendCall::ShareKey { .. }))
}

fn probes(h: &Harness) -> usize {
    count(h, &|call| *call == FakeBackendCall::Probe)
}

fn made_default() -> PreferenceChange {
    PreferenceChange {
        standing: ProviderPreference::Preferred { made_default: true },
        added: vec!["openrouter".to_string()],
    }
}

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

fn outdated() -> BackendError {
    BackendError::Outdated {
        needs: "sign out of a provider".to_string(),
    }
}

#[test]
fn a_fresh_leviath_is_said_in_polywright_s_words() {
    let mut h = Rig::with(Vec::new(), Vec::new(), fresh()).start();
    h.send(Command::LoadSetup);
    h.setup();
    let report = h.setup();
    let BackendStatus::NeedsProvider { problem, remedy } = report.backend else {
        panic!(
            "a fresh Leviath only lacks a provider: {:?}",
            report.backend
        );
    };
    assert_eq!(problem, NO_PROVIDER);
    assert!(!remedy.contains("lev setup"), "{remedy}");
    assert_eq!(
        count(&h, &|call| *call == FakeBackendCall::Providers),
        1,
        "a Leviath that serves is read, short of a provider or not"
    );
    h.stop();
}

#[test]
fn a_fresh_leviath_gets_the_key_and_reads_ready_without_a_restart() {
    let mut h = loaded();
    h.rig.backend.inner.on_share_key(Ok(made_default()));
    h.rig.backend.inner.set_status(ready());
    let before = probes(&h);
    h.send(Command::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: key(),
    });
    let report = h.setup();
    assert_eq!(done(&mut h, "openrouter"), None);
    assert_eq!(shares(&h), 1, "Leviath has the key");
    assert_eq!(probes(&h), before + 1, "and was checked again");
    assert_eq!(report.backend, ready());
    let settings = h.rig.settings.inner.load().unwrap();
    assert_eq!(settings.preferred_by_polywright, ["openrouter"]);
    h.stop();
}

#[test]
fn a_key_only_polywright_keeps_is_offered_on_check_again_never_on_load() {
    let mut h = Rig::with(Vec::new(), Vec::new(), fresh()).start();
    h.rig
        .credentials
        .inner
        .store_for("openrouter", &key())
        .unwrap();
    h.send(Command::LoadSetup);
    h.setup();
    let report = h.setup();
    assert_eq!(shares(&h), 0, "a passive load changes nothing");
    let BackendStatus::NeedsProvider { remedy, .. } = report.backend else {
        panic!("still short of a provider");
    };
    assert_eq!(remedy, GIVE_KEY_REMEDY);

    h.rig.backend.inner.on_share_key(Ok(made_default()));
    h.rig.backend.inner.set_status(ready());
    h.send(Command::CheckSetup);
    h.setup();
    let report = h.setup();
    assert_eq!(shares(&h), 1);
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::ShareKey {
        provider: "openrouter".to_string(),
        key: key(),
    }));
    assert_eq!(report.backend, ready());
    assert_eq!(h.rig.reasoner.forgotten(), 1);
    h.stop();
}

#[test]
fn a_check_again_with_nothing_to_offer_or_a_refusal_changes_nothing() {
    let mut h = Rig::with(Vec::new(), Vec::new(), fresh()).start();
    h.send(Command::CheckSetup);
    h.setup();
    h.setup();
    assert_eq!(shares(&h), 0);
    h.rig
        .credentials
        .inner
        .store_for("openrouter", &key())
        .unwrap();
    h.rig
        .backend
        .inner
        .on_share_key(Err(BackendError::Unavailable("lev is gone".to_string())));
    h.send(Command::CheckSetup);
    h.setup();
    let report = h.setup();
    assert_eq!(shares(&h), 1);
    assert!(matches!(
        report.backend,
        BackendStatus::NeedsProvider { .. }
    ));
    h.stop();
}

#[test]
fn a_lev_too_old_for_provider_settings_is_a_setup_item() {
    let mut h = loaded();
    h.rig.backend.inner.on_share_key(Err(outdated()));
    h.send(Command::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: key(),
    });
    let report = h.setup();
    let note = done(&mut h, "openrouter").expect("a note");
    assert!(note.starts_with(LEVIATH_OUTDATED), "{note}");
    let BackendStatus::NeedsAttention { problem, .. } = report.backend else {
        panic!("an update is a setup item: {:?}", report.backend);
    };
    assert_eq!(problem, LEVIATH_OUTDATED);
    assert_eq!(
        report.providers[0].state,
        ProviderCredential::Key {
            origin: KeyOrigin::PolyWrightKeychain
        },
        "kept for the Project Agent"
    );
    h.stop();
}

#[test]
fn other_provider_commands_offer_the_keys_only_polywright_keeps() {
    let mut h = loaded();
    h.rig
        .credentials
        .inner
        .store_for("openrouter", &key())
        .unwrap();
    // Signing in works on a Leviath that only lacks a provider.
    h.send(Command::SignIn("codex".to_string()));
    h.setup();
    assert_eq!(done(&mut h, "codex"), None);
    assert_eq!(shares(&h), 1);

    h.send(Command::LetSpecialistsUse("openrouter".to_string()));
    h.setup();
    assert_eq!(done(&mut h, "openrouter"), None);
    assert_eq!(shares(&h), 2);

    let before = probes(&h);
    h.send(Command::SetDefaultProvider("openrouter".to_string()));
    h.setup();
    assert_eq!(done(&mut h, "openrouter"), None);
    assert_eq!(shares(&h), 3);
    assert_eq!(probes(&h), before + 1, "checked again once");
    h.stop();
}

#[test]
fn a_default_leviath_will_not_fill_is_only_logged_and_may_say_to_update() {
    let mut h = loaded();
    h.rig.backend.inner.on_fill_default(Err(outdated()));
    let before = probes(&h);
    h.send(Command::SetDefaultProvider("openrouter".to_string()));
    let report = h.setup();
    assert_eq!(done(&mut h, "openrouter"), None);
    assert_eq!(probes(&h), before, "nothing took, so nothing to check");
    assert!(matches!(
        report.backend,
        BackendStatus::NeedsAttention { problem, .. } if problem == LEVIATH_OUTDATED
    ));
    h.stop();
}

#[test]
fn a_leviath_that_cannot_serve_still_refuses_a_sign_in() {
    let attention = BackendStatus::NeedsAttention {
        problem: "another build".to_string(),
        remedy: "restart it".to_string(),
    };
    let mut h = Rig::with(Vec::new(), Vec::new(), attention).start();
    h.send(Command::LoadSetup);
    h.setup();
    h.setup();
    h.send(Command::SignIn("codex".to_string()));
    assert_eq!(
        h.refused(&Subject::Provider("codex".to_string())),
        SIGN_IN_NEEDS_LEVIATH
    );
    h.stop();
}

fn configured(id: &str) -> polywright_core::capability::ProviderInfo {
    polywright_core::capability::ProviderInfo {
        id: id.to_string(),
        name: id.to_string(),
        auth: polywright_core::capability::ProviderAuth::ApiKey,
        configured: true,
    }
}

#[test]
fn a_leviath_short_of_a_provider_still_shows_the_one_it_leaves_out() {
    let mut h = Rig::with(Vec::new(), Vec::new(), fresh()).start();
    h.rig
        .credentials
        .inner
        .store_for("openrouter", &key())
        .unwrap();
    h.rig.backend.inner.on_providers(Ok((
        vec![configured("openrouter"), configured("anthropic")],
        vec!["anthropic".to_string()],
    )));
    h.send(Command::LoadSetup);
    h.setup();
    let report = h.setup();
    assert_eq!(report.specialists.len(), 1, "{:?}", report.specialists);
    assert_eq!(report.specialists[0].provider, "openrouter");
    assert!(matches!(
        report.specialists[0].standing,
        ProviderPreference::LeftOut { .. }
    ));
    assert_eq!(shares(&h), 0, "a passive load changes nothing");
    h.stop();
}

/// A harness on a ready Leviath that has loaded its setup.
fn ready_loaded() -> Harness {
    let mut h = Rig::with(Vec::new(), Vec::new(), ready()).start();
    h.send(Command::LoadSetup);
    h.setup();
    h.setup();
    h
}

#[test]
fn every_change_a_lev_is_too_old_for_says_how_to_update_it() {
    let update = polywright_core::provider_commands::outdated_message("sign out of a provider");
    let outdated_report = |report: &polywright_core::setup::SetupReport| {
        matches!(
            &report.backend,
            BackendStatus::NeedsAttention { problem, .. } if problem == LEVIATH_OUTDATED
        )
    };

    let mut h = ready_loaded();
    h.rig.backend.inner.on_sign_out(Err(outdated()));
    h.send(Command::SignOut("codex".to_string()));
    let report = h.setup();
    assert!(outdated_report(&report), "{:?}", report.backend);
    assert_eq!(h.refused(&Subject::Provider("codex".to_string())), update);
    h.stop();

    let mut h = ready_loaded();
    h.rig.backend.inner.on_connect(Err(outdated()));
    h.send(Command::SignIn("codex".to_string()));
    let report = h.setup();
    assert!(outdated_report(&report), "{:?}", report.backend);
    assert_eq!(h.refused(&Subject::Provider("codex".to_string())), update);
    h.stop();

    let mut h = ready_loaded();
    h.rig.backend.inner.on_prefer_provider(Err(outdated()));
    h.send(Command::LetSpecialistsUse("openrouter".to_string()));
    let report = h.setup();
    assert!(outdated_report(&report), "{:?}", report.backend);
    assert_eq!(
        h.refused(&Subject::Provider("openrouter".to_string())),
        update
    );
    h.stop();

    let mut h = ready_loaded();
    h.rig.backend.inner.on_forget_key(Err(outdated()));
    h.send(Command::ForgetKey("openrouter".to_string()));
    let report = h.setup();
    assert!(outdated_report(&report), "{:?}", report.backend);
    assert_eq!(done(&mut h, "openrouter"), Some(update));
    h.stop();
}

#[test]
fn a_leviath_left_without_a_provider_reads_so_after_a_removal() {
    let emptied = || {
        Ok((
            vec![polywright_core::capability::ProviderInfo {
                configured: false,
                ..configured("openrouter")
            }],
            vec!["openrouter".to_string()],
        ))
    };
    let mut h = ready_loaded();
    let before = probes(&h);
    h.rig.backend.inner.on_providers(emptied());
    h.send(Command::ForgetKey("openrouter".to_string()));
    let report = h.setup();
    assert_eq!(done(&mut h, "openrouter"), None);
    assert_eq!(probes(&h), before + 1, "checked again");
    assert!(
        matches!(report.backend, BackendStatus::NeedsProvider { .. }),
        "{:?}",
        report.backend
    );
    h.stop();

    let mut h = ready_loaded();
    h.rig.backend.inner.on_providers(emptied());
    h.send(Command::SignOut("codex".to_string()));
    let report = h.setup();
    assert_eq!(done(&mut h, "codex"), None);
    assert!(
        matches!(report.backend, BackendStatus::NeedsProvider { .. }),
        "{:?}",
        report.backend
    );
    h.stop();
}

#[test]
fn a_key_stored_before_leviath_was_checked_checks_it_first() {
    let mut h = Rig::with(Vec::new(), Vec::new(), fresh()).start();
    // An old key for the same provider, kept only by PolyWright.
    h.rig
        .credentials
        .inner
        .store_for(
            "openrouter",
            &Secret::new("sk-or-v1-old0123456789".to_string()),
        )
        .unwrap();
    h.rig.backend.inner.on_share_key(Ok(made_default()));
    h.send(Command::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: key(),
    });
    h.setup();
    assert_eq!(done(&mut h, "openrouter"), None);
    let calls = h.rig.backend.calls();
    assert_eq!(
        calls.first(),
        Some(&FakeBackendCall::Probe),
        "checked first"
    );
    let shared: Vec<&FakeBackendCall> = calls
        .iter()
        .filter(|call| matches!(call, FakeBackendCall::ShareKey { .. }))
        .collect();
    assert_eq!(
        shared,
        [&FakeBackendCall::ShareKey {
            provider: "openrouter".to_string(),
            key: key(),
        }],
        "only the new key, never the old one first"
    );
    h.stop();
}
