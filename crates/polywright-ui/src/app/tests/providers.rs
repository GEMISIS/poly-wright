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
use crate::model::setup::{KEY_NOT_FOUND, SIGN_IN_NOT_SEEN, STOPPED_WAITING};
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::{
    codex_row, new_user, not_connected, openrouter_row, provider_rows, ready_report, ready_user,
    signed_in,
};
use crate::views::settings_view::SettingsUi;
use crate::views::settings_view::model_override::{
    DATA_SHARING_NOTE, PICKS_MODEL, SHARE_DATA, USES_MODEL, shares_data,
};
use crate::views::settings_view::providers::{
    CONNECTED_ELSEWHERE, DEFAULT_HINT, WAITING_FOR_SIGN_IN,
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
    rig.emit(done("codex", None));
    rig.harness.run();
    assert!(chosen(&rig, "Use ChatGPT (OpenAI) by default"));
    rig.control("Use OpenRouter by default").hover();
    rig.harness.run();
}

/// The Save button of OpenRouter's key form.
const SAVE: &str = "Save the OpenRouter key";

/// The worker's word that `provider`'s command finished, with `note`.
fn done(provider: &str, note: Option<&str>) -> Event {
    Event::ProviderDone {
        provider: provider.to_string(),
        note: note.map(str::to_string),
    }
}

/// A refusal about `provider`.
fn refused(provider: &str, message: &str) -> Event {
    Event::Refused {
        subject: Subject::Provider(provider.to_string()),
        message: message.to_string(),
    }
}

/// OpenRouter's key draft in Settings, if it has one.
fn draft(rig: &Rig) -> Option<String> {
    let settings = &rig.project_screen().ui_state.settings;
    settings.key_drafts.get("openrouter").cloned()
}

#[test]
fn a_key_is_checked_as_it_is_pasted_then_saved_and_the_form_closes_once_it_lands() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Model);
    assert_eq!(rig.label_count("Not connected"), 2);
    assert!(!rig.has_label(SAVE));
    rig.reveal_and_click("Add a key for OpenRouter");
    rig.click("How to get a key");
    assert!(rig.has_label("1. Create an account at openrouter.ai."));
    assert!(rig.control(SAVE).accesskit_node().is_disabled());
    rig.type_into(Role::PasswordInput, "OpenRouter API key", "sk-short");
    assert!(!rig.has_label_containing("sk-short"), "masked");
    assert!(rig.has_label_containing("too short"));
    assert!(rig.control(SAVE).accesskit_node().is_disabled());
    rig.type_into(Role::PasswordInput, "OpenRouter API key", "-0123456789");
    assert!(!rig.has_label_containing("too short"));
    rig.reveal_and_click("Get a key");
    rig.reveal_and_click(SAVE);
    assert_eq!(
        rig.commands(),
        [Command::StoreProviderKey {
            provider: "openrouter".to_string(),
            key: Secret::new("sk-short-0123456789".to_string()),
        }]
    );
    assert!(rig.has_label("Saving your key…"));
    assert!(!rig.has_label("Cancel"), "nothing to cancel while it saves");

    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(
        rig.has_label(SAVE),
        "a report alone is not the key's answer"
    );
    rig.emit(done("openrouter", None));
    rig.harness.run();
    assert!(!rig.has_label(SAVE), "the form closes");
    assert_eq!(draft(&rig), None, "and forgets the key");
    assert!(rig.has_label("Connected from Leviath’s settings"));
}

#[test]
fn a_refused_key_keeps_its_form_open_with_the_key_to_try_again() {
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
    rig.emit(refused("openrouter", "Couldn’t save your OpenRouter key."));
    rig.emit(Event::Setup(set_up_but_missing()));
    rig.harness.run();
    assert!(rig.has_label("Couldn’t save your OpenRouter key."));
    assert!(rig.has_label(SAVE), "still open");
    assert_eq!(draft(&rig).as_deref(), Some("sk-or-v1-0123456789"));
    rig.reveal_and_click("Cancel");
    assert!(!rig.has_label(SAVE));
    assert_eq!(draft(&rig), None, "a closed form forgets its key");
    rig.reveal_and_click("Add a key for OpenRouter");
    assert_eq!(
        draft(&rig).as_deref(),
        Some(""),
        "a fresh form starts empty"
    );
}

#[test]
fn a_key_kept_with_a_caution_closes_the_form_and_says_it_beside_the_row() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Model);
    rig.reveal_and_click("Add a key for OpenRouter");
    rig.type_into(
        Role::PasswordInput,
        "OpenRouter API key",
        "sk-or-v1-0123456789",
    );
    rig.reveal_and_click(SAVE);
    rig.emit(Event::Setup(ready_report()));
    let caution = "Leviath didn’t take your OpenRouter key, so specialists can’t use it yet.";
    rig.emit(done("openrouter", Some(caution)));
    rig.harness.run();
    assert!(!rig.has_label(SAVE));
    assert!(rig.has_label(caution));
}

#[test]
fn a_saved_key_the_report_does_not_show_says_so_with_check_again() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Model);
    rig.reveal_and_click("Add a key for OpenRouter");
    rig.type_into(
        Role::PasswordInput,
        "OpenRouter API key",
        "sk-or-v1-0123456789",
    );
    rig.reveal_and_click(SAVE);
    rig.emit(Event::Setup(set_up_but_missing()));
    rig.emit(done("openrouter", None));
    rig.harness.run();
    assert!(rig.has_label(KEY_NOT_FOUND));
    rig.commands();
    rig.reveal_and_click("Check OpenRouter again");
    assert_eq!(rig.commands(), [Command::CheckSetup]);
    rig.reveal_and_click("Check OpenRouter again");
    assert!(rig.commands().is_empty(), "not again while it checks");
    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(!rig.has_label(KEY_NOT_FOUND), "gone once it shows");
}

#[test]
fn a_connected_key_is_replaced_or_removed_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Model);
    assert!(rig.has_label(DEFAULT_HINT));
    rig.reveal_and_click("Replace the OpenRouter key");
    rig.type_into(Role::PasswordInput, "OpenRouter API key", "sk-new");
    rig.reveal_and_click("Cancel");
    assert!(!rig.has_label(SAVE));
    assert_eq!(draft(&rig), None);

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
    // Another source still provides a key: the row says where from.
    rig.emit(Event::Setup(ready_report()));
    rig.emit(done("openrouter", None));
    rig.harness.run();
    assert!(rig.has_label("Still connected from Leviath’s settings."));
}

#[test]
fn a_key_from_the_environment_is_not_offered_for_removal() {
    let _trace = tracing_guard();
    let rig = settings_with(both_connected(), SettingsSection::Model);
    assert!(rig.has_label("Set by OPENROUTER_API_KEY. Unset it to remove."));
    assert!(!rig.has_label("Remove the OpenRouter key"));
    assert!(!rig.has_label("Replace the OpenRouter key"));
}

#[test]
fn signing_in_waits_for_its_own_outcome_and_can_be_stopped() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Model);
    rig.reveal_and_click("Sign in to ChatGPT (OpenAI)");
    assert_eq!(rig.commands(), [Command::SignIn("codex".to_string())]);
    assert!(rig.has_label(WAITING_FOR_SIGN_IN));
    let granted = SetupReport {
        connected: true,
        providers: provider_rows(not_connected(), signed_in()),
        ..set_up_but_missing()
    };
    rig.emit(Event::Setup(granted.clone()));
    rig.harness.run();
    assert!(rig.has_label(WAITING_FOR_SIGN_IN), "until its own outcome");
    rig.emit(done("codex", None));
    rig.harness.run();
    assert!(!rig.has_label(WAITING_FOR_SIGN_IN));
    assert!(rig.has_label("Signed in to ChatGPT as me@example.com (Plus)"));
    rig.reveal_and_click("Sign out of ChatGPT (OpenAI)");
    assert_eq!(rig.commands(), [Command::SignOut("codex".to_string())]);
    assert!(rig.has_label("Signing out…"));
    rig.reveal_and_click("Sign out of ChatGPT (OpenAI)");
    assert!(rig.commands().is_empty());
    rig.emit(Event::Setup(set_up_but_missing()));
    rig.emit(done("codex", None));
    rig.harness.run();

    // The browser never answers: Cancel stops waiting, and says how on.
    rig.reveal_and_click("Sign in to ChatGPT (OpenAI)");
    rig.commands();
    rig.reveal_and_click("Stop waiting for ChatGPT (OpenAI)");
    rig.harness.run();
    assert!(!rig.has_label(WAITING_FOR_SIGN_IN));
    assert!(rig.has_label(STOPPED_WAITING));
    assert!(
        !rig.control("Sign in to ChatGPT (OpenAI)")
            .accesskit_node()
            .is_disabled()
    );
    // A sign-in that finished without a grant the report shows.
    rig.reveal_and_click("Sign in to ChatGPT (OpenAI)");
    rig.emit(Event::Setup(set_up_but_missing()));
    rig.emit(done("codex", None));
    rig.harness.run();
    assert!(rig.has_label(SIGN_IN_NOT_SEEN));
    assert!(rig.has_label("Check ChatGPT (OpenAI) again"));
    // A refusal about it says why, beside it.
    rig.reveal_and_click("Sign in to ChatGPT (OpenAI)");
    rig.emit(refused("codex", "The sign-in wasn’t finished."));
    rig.harness.run();
    assert!(rig.has_label("The sign-in wasn’t finished."));
    assert!(!rig.has_label(WAITING_FOR_SIGN_IN));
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
fn a_provider_outside_the_catalog_gets_a_row_but_no_key_form() {
    let _trace = tracing_guard();
    let mut report = set_up_but_missing();
    let mut acme = openrouter_row(not_connected());
    acme.id = "acme".to_string();
    acme.name = "Acme".to_string();
    report.providers.push(acme);
    let mut rig = settings_with(report, SettingsSection::Model);
    rig.reveal_and_click("Add a key for Acme");
    assert!(!rig.has_label("Acme API key"));
}

#[test]
fn the_model_override_is_what_the_service_reports_and_empty_clears_it() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Model);
    assert!(rig.has_label(PICKS_MODEL));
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
    let chosen = SetupReport {
        model_override: Some("openai/gpt-4.1".to_string()),
        ..ready_report()
    };
    rig.emit(Event::Setup(chosen.clone()));
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.model_draft, None);
    assert!(rig.has_label("Saved"));

    // Saving an empty field clears the override.
    let mut rig = settings_with(chosen.clone(), SettingsSection::Model);
    assert!(rig.has_label(USES_MODEL));
    rig.project_screen_mut().ui_state.model_draft = Some(String::new());
    rig.harness.run();
    rig.reveal_and_click("Save model");
    assert_eq!(
        rig.commands(),
        [Command::SetModel {
            model: String::new(),
            allow_data_sharing: false,
        }]
    );

    // So does the legacy default, which settles once the report says so.
    let mut rig = settings_with(chosen, SettingsSection::Model);
    let legacy = polywright_core::settings::DEFAULT_MODEL.to_string();
    rig.project_screen_mut().ui_state.model_draft = Some(legacy);
    rig.harness.run();
    rig.reveal_and_click("Save model");
    assert_eq!(rig.commands().len(), 1);
    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.model_draft, None);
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

#[test]
fn each_key_form_keeps_its_own_draft_and_forgets_it_when_another_opens() {
    let mut ui = SettingsUi::default();
    ui.open_key_form("openrouter");
    ui.key_drafts
        .insert("openrouter".to_string(), "sk-or-v1-secret".to_string());
    ui.open_key_form("acme");
    assert_eq!(ui.key_form.as_deref(), Some("acme"));
    assert!(
        !ui.key_drafts.contains_key("openrouter"),
        "a pasted key never carries over"
    );
    ui.close_key_form();
    ui.close_key_form();
    assert_eq!(ui.key_form, None);
}
