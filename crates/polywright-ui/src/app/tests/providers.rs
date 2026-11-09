//! Settings › Providers & model: each provider's row, connecting one with a
//! key or a sign-in, the default provider, the model override, and a
//! hidden provider that is never named anywhere.

use eframe::egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::NodeT;
use polywright_core::setup::{
    KeyOrigin, ProviderCredential, ProviderPreference, SetupReport, SpecialistStanding,
};
use polywright_core::{Command, Event, LauncherEvent, Secret, Subject};
use polywright_testkit::tracing_guard;

use super::Rig;
use super::banners::set_up_but_missing;
use super::settings::settings_with;
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::{
    codex_row, new_user, not_connected, openrouter_row, provider_rows, ready_report, ready_user,
    signed_in,
};
use crate::views::settings_view::providers::{
    CONNECTED_ELSEWHERE, DATA_SHARING_NOTE, PICKS_MODEL, SHARE_DATA, USES_MODEL,
    WAITING_FOR_SIGN_IN, shares_data,
};

/// Whether the radio `name` shows as chosen.
fn chosen(rig: &Rig, name: &str) -> bool {
    rig.control(name).accesskit_node().toggled() == Some(Toggled::True)
}

/// A report with an OpenRouter key from the environment and a ChatGPT
/// sign-in.
fn both_connected() -> SetupReport {
    let key = ProviderCredential::Key {
        origin: KeyOrigin::Environment("OPENROUTER_API_KEY".to_string()),
    };
    SetupReport {
        providers: provider_rows(key, signed_in()),
        ..ready_report()
    }
}

#[test]
fn each_provider_says_how_it_is_connected_and_which_is_the_default() {
    let _trace = tracing_guard();
    let mut rig = settings_with(both_connected(), SettingsSection::Model);
    assert!(rig.has_label("Providers & model"));
    assert!(rig.has_label("Connected from OPENROUTER_API_KEY"));
    assert!(rig.has_label("Signed in to ChatGPT as me@example.com (Plus)"));
    assert!(chosen(&rig, "Use OpenRouter by default"));
    assert!(!chosen(&rig, "Use ChatGPT (OpenAI) by default"));
    rig.reveal_and_click("Use OpenRouter by default");
    assert!(rig.commands().is_empty(), "already the default");
    rig.reveal_and_click("Use ChatGPT (OpenAI) by default");
    assert_eq!(
        rig.commands(),
        [Command::SetDefaultProvider("codex".to_string())]
    );
    rig.reveal_and_click("Use ChatGPT (OpenAI) by default");
    assert!(rig.commands().is_empty(), "not again while it is saved");
    let mut moved = both_connected();
    moved.providers[0].is_default = false;
    moved.providers[1].is_default = true;
    rig.emit(Event::Setup(moved));
    rig.harness.run();
    assert!(chosen(&rig, "Use ChatGPT (OpenAI) by default"));
}

#[test]
fn a_key_is_checked_as_it_is_pasted_then_saved_and_the_form_closes() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Model);
    assert_eq!(rig.label_count("Not connected"), 2);
    assert!(!rig.has_label("Save key"));
    rig.reveal_and_click("Add a key for OpenRouter");
    assert!(rig.has_label("1. Create an account at openrouter.ai."));
    assert!(rig.control("Save key").accesskit_node().is_disabled());
    rig.type_into(Role::PasswordInput, "OpenRouter API key", "sk-short");
    assert!(!rig.has_label_containing("sk-short"), "masked");
    assert!(rig.has_label_containing("too short"));
    assert!(rig.control("Save key").accesskit_node().is_disabled());
    rig.type_into(Role::PasswordInput, "OpenRouter API key", "-0123456789");
    assert!(!rig.has_label_containing("too short"));
    rig.reveal_and_click("Get a key");
    rig.reveal_and_click("Save key");
    assert_eq!(
        rig.commands(),
        [Command::StoreProviderKey {
            provider: "openrouter".to_string(),
            key: Secret::new("sk-short-0123456789".to_string()),
        }]
    );
    assert!(rig.project_screen().ui_state.api_key.is_empty());
    assert!(rig.has_label("Saving your key…"));
    assert!(!rig.has_label("Cancel"), "nothing to cancel while it saves");

    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(!rig.has_label("Save key"), "the form closes");
    assert!(rig.has_label("Connected from Leviath’s settings"));
}

#[test]
fn a_refused_key_keeps_its_form_open_to_try_again() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Model);
    rig.reveal_and_click("Add a key for OpenRouter");
    rig.type_into(
        Role::PasswordInput,
        "OpenRouter API key",
        "sk-or-v1-0123456789",
    );
    rig.harness.key_press(eframe::egui::Key::Enter);
    rig.harness.run();
    assert_eq!(rig.commands().len(), 1, "Enter saves it");
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "Couldn’t save your OpenRouter key.".to_string(),
    });
    rig.emit(Event::Setup(set_up_but_missing()));
    rig.harness.run();
    assert!(rig.has_label("Couldn’t save your OpenRouter key."));
    assert!(rig.has_label("Save key"), "still open");
    rig.reveal_and_click("Cancel");
    assert!(!rig.has_label("Save key"));
}

#[test]
fn a_connected_key_is_replaced_or_removed_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Model);
    rig.reveal_and_click("Replace the OpenRouter key");
    rig.type_into(Role::PasswordInput, "OpenRouter API key", "sk-new");
    rig.reveal_and_click("Cancel");
    assert!(!rig.has_label("Save key"));
    assert!(rig.project_screen().ui_state.api_key.is_empty());

    rig.reveal_and_click("Remove the OpenRouter key");
    assert!(rig.has_label("Remove your OpenRouter key?"));
    assert!(rig.commands().is_empty(), "not before the confirmation");
    rig.reveal_and_click("Cancel");
    assert!(!rig.has_label("Remove your OpenRouter key?"));
    assert_eq!(rig.project_screen().ui_state.confirm, None);
    rig.reveal_and_click("Remove the OpenRouter key");
    rig.reveal_and_click("Remove");
    assert_eq!(
        rig.commands(),
        [Command::ForgetKey("openrouter".to_string())]
    );
    assert!(rig.has_label("Removing your key…"));
    rig.reveal_and_click("Remove the OpenRouter key");
    assert!(!rig.has_label("Remove your OpenRouter key?"), "busy");
}

#[test]
fn signing_in_waits_for_the_browser_until_the_grant_shows() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Model);
    rig.reveal_and_click("Sign in to ChatGPT (OpenAI)");
    assert_eq!(rig.commands(), [Command::SignIn("codex".to_string())]);
    assert!(rig.has_label(WAITING_FOR_SIGN_IN));
    rig.reveal_and_click("Sign in to ChatGPT (OpenAI)");
    assert!(rig.commands().is_empty(), "one sign-in at a time");
    rig.emit(Event::Setup(set_up_but_missing()));
    rig.harness.run();
    assert!(rig.has_label(WAITING_FOR_SIGN_IN), "still waiting");
    let granted = SetupReport {
        connected: true,
        providers: provider_rows(not_connected(), signed_in()),
        ..set_up_but_missing()
    };
    rig.emit(Event::Setup(granted));
    rig.harness.run();
    assert!(!rig.has_label(WAITING_FOR_SIGN_IN));
    assert!(rig.has_label("Signed in to ChatGPT as me@example.com (Plus)"));
    rig.reveal_and_click("Sign out of ChatGPT (OpenAI)");
    assert_eq!(rig.commands(), [Command::SignOut("codex".to_string())]);
    assert!(rig.has_label("Signing out…"));
    rig.reveal_and_click("Sign out of ChatGPT (OpenAI)");
    assert!(rig.commands().is_empty());
}

#[test]
fn a_locked_password_store_and_a_connection_it_does_not_list_are_said_plainly() {
    let _trace = tracing_guard();
    let locked = SetupReport {
        connected: true,
        providers: provider_rows(
            ProviderCredential::StoreUnavailable {
                detail: "Unlock your keychain, then check again.".to_string(),
            },
            not_connected(),
        ),
        ..ready_report()
    };
    let rig = settings_with(locked, SettingsSection::Model);
    assert!(rig.has_label("Unlock your keychain, then check again."));
    assert!(rig.has_label(CONNECTED_ELSEWHERE));
}

#[test]
fn the_model_override_is_empty_until_the_user_names_one() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Model);
    assert!(rig.has_label(PICKS_MODEL));
    assert!(
        !rig.has_label_containing("muse"),
        "the legacy default is no override"
    );
    assert!(rig.control("Save model").accesskit_node().is_disabled());
    rig.type_into(Role::TextInput, "Model override", "openai/gpt-4.1");
    assert!(rig.has_label(USES_MODEL));
    rig.reveal_and_click("Save model");
    assert_eq!(
        rig.commands(),
        [Command::SetModel {
            model: "openai/gpt-4.1".to_string(),
            allow_data_sharing: false,
        }]
    );
    assert_eq!(
        rig.project_screen().ui_state.model_draft.as_deref(),
        Some("openai/gpt-4.1"),
        "the edit stays until the report catches up"
    );
    rig.emit(Event::Setup(SetupReport {
        model: "openai/gpt-4.1".to_string(),
        ..ready_report()
    }));
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.model_draft, None);
    assert!(rig.has_label("Saved"));
}

#[test]
fn a_model_that_trains_on_your_data_is_used_only_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Model);
    rig.type_into(Role::TextInput, "Model override", "acme-contributor");
    assert!(rig.has_label("trains on your data"));
    rig.reveal_and_click("Save model");
    rig.harness.run();
    assert!(rig.commands().is_empty(), "not before the confirmation");
    assert!(rig.has_label(DATA_SHARING_NOTE));
    rig.reveal_and_click("Cancel");
    rig.harness.run();
    assert!(rig.commands().is_empty());
    assert!(!rig.has_label(DATA_SHARING_NOTE));
    assert_eq!(rig.project_screen().ui_state.confirm, None);

    rig.reveal_and_click("Save model");
    rig.harness.run();
    rig.reveal_and_click(SHARE_DATA);
    assert_eq!(
        rig.commands(),
        [Command::SetModel {
            model: "acme-contributor".to_string(),
            allow_data_sharing: true,
        }]
    );
    rig.harness.run();
    assert!(!rig.has_label(DATA_SHARING_NOTE));
    assert!(shares_data("acme-contributor") && !shares_data("acme"));
}

/// A report in which the only connection is the hidden provider: what the
/// service sends, with a standing that names it too, as a guard.
fn hidden_only() -> SetupReport {
    SetupReport {
        connected: true,
        providers: provider_rows(not_connected(), not_connected()),
        specialists: vec![SpecialistStanding {
            provider: "meta".to_string(),
            name: "Meta".to_string(),
            standing: ProviderPreference::LeftOut {
                preference: vec!["meta".to_string()],
            },
        }],
        ..ready_report()
    }
}

/// Whether anything on screen names the hidden provider.
fn names_hidden(rig: &Rig) -> bool {
    [
        "Meta",
        "meta",
        "Muse",
        "muse",
        "dev.meta.ai",
        "META_AI_API_KEY",
    ]
    .iter()
    .any(|word| rig.has_label_containing(word))
}

#[test]
fn a_connected_hidden_provider_is_never_named_anywhere() {
    let _trace = tracing_guard();
    for section in [SettingsSection::Model, SettingsSection::Setup] {
        let rig = settings_with(hidden_only(), section);
        assert!(!names_hidden(&rig), "{section:?}");
    }
    let rig = settings_with(hidden_only(), SettingsSection::Setup);
    assert!(rig.has_label("Connected"), "the checklist just says so");

    let user = polywright_core::launcher::UserSetup {
        connected: true,
        providers: vec![openrouter_row(not_connected()), codex_row(not_connected())],
        specialists: [
            hidden_only().specialists,
            vec![SpecialistStanding {
                provider: "openrouter".to_string(),
                name: "OpenRouter".to_string(),
                standing: ProviderPreference::NotSetUp,
            }],
        ]
        .concat(),
        onboarding: None,
        ..ready_user()
    };
    let mut rig = super::welcome::connect_step(user);
    assert!(rig.has_label("You’re connected"));
    assert!(!names_hidden(&rig));
    rig.reveal_and_click("Connect another way");
    assert!(rig.has_label("Sign in with ChatGPT"));
    assert!(!names_hidden(&rig));
    rig.launcher.emit(LauncherEvent::UserSetup(new_user()));
    rig.harness.run();
    assert!(!names_hidden(&rig));
}
