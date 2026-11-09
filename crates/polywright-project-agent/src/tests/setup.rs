//! Setup, settings, keys, git, project state, and the project scan.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::RECORD_ASSUMPTION;
use polywright_backend::{BackendError, CredentialProvider};
use polywright_core::capability::{ProviderAuth, ProviderInfo, ProviderState};
use polywright_core::conversation::ConversationKind;
use polywright_core::decision::{
    AutonomyLevel, DecidedBy, DecisionCategory, DecisionStatus, Door, Impact,
};
use polywright_core::manifest::ProjectManifest;
use polywright_core::settings::{CredentialSource, DEFAULT_MODEL, SettingsStore, UserSettings};
use polywright_core::setup::{
    BackendStatus, KeyOrigin, PreferenceChange, ProviderCredential, ProviderPreference,
};
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::worker::{NoticeLevel, SCAN_CANCELLED};
use polywright_core::{ActivityId, ActivityKind, ActivityOutcome, Command, Event, Secret, Subject};
use serde_json::json;

use super::support::*;
use crate::service::Target;
use crate::setup::{CONTRIBUTOR_REFUSED, NO_PROJECT_STATE};

fn probes(h: &Harness) -> usize {
    h.rig
        .backend
        .calls()
        .iter()
        .filter(|call| **call == FakeBackendCall::Probe)
        .count()
}

#[test]
fn the_setup_report_comes_at_once_then_again_once_the_backend_is_checked() {
    let rig = Rig::new(Vec::new()).settings(UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    });
    *rig.vcs.enclosing.lock().unwrap() = Some(PathBuf::from("/code/app"));
    let mut h = rig.start();
    h.send(Command::LoadSetup);
    let first = h.setup();
    assert_eq!(first.backend, BackendStatus::Unknown);
    assert_eq!(first.credentials.source, CredentialSource::Leviath);
    assert_eq!(
        first.credentials.found,
        Some(KeyOrigin::Environment("FAKE_KEY".to_string()))
    );
    assert_eq!(first.model, DEFAULT_MODEL);
    assert!(first.project_state);
    assert!(first.git_repo);
    assert_eq!(
        first.git_note.as_deref(),
        Some(
            format!(
                "inside the repository at {}",
                PathBuf::from("/code/app").display()
            )
            .as_str()
        )
    );
    assert_eq!(
        (first.autonomy, first.autonomy_from_project),
        (AutonomyLevel::GuideMe, false)
    );
    let second = h.setup();
    assert_eq!(
        second.backend,
        BackendStatus::Ready {
            version: "lev 1.0".to_string()
        }
    );
    assert_eq!(
        second,
        polywright_core::setup::SetupReport {
            backend: second.backend.clone(),
            meta_preference: ProviderPreference::NotSetUp,
            ..first
        }
    );
    assert_eq!(probes(&h), 1);
    h.stop();
}

fn provider(id: &str) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: id.to_string(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    }
}

fn left_out() -> ProviderPreference {
    ProviderPreference::LeftOut {
        preference: vec!["anthropic".to_string()],
    }
}

/// What PolyWright said when it filled an empty preference.
const MADE_DEFAULT: &str =
    "Specialists will use OpenRouter, since nothing else was set up for them.";

#[test]
fn the_setup_report_says_where_each_provider_stands_once_leviath_is_ready() {
    let mut h = Rig::new(Vec::new()).start();
    let key = Secret::new("sk-or-0123456789".to_string());
    h.rig
        .credentials
        .inner
        .store_for("openrouter", &key)
        .unwrap();
    h.rig.backend.inner.on_providers(Ok((
        vec![provider("anthropic"), provider("openrouter")],
        vec!["anthropic".to_string()],
    )));
    h.rig
        .backend
        .inner
        .on_provider_states(Ok(vec![ProviderState {
            provider: "codex".to_string(),
            enabled: true,
            signed_in: true,
            account: Some("me@example.com".to_string()),
            plan: Some("plus".to_string()),
        }]));
    h.send(Command::LoadSetup);
    let first = h.setup();
    assert_eq!(first.meta_preference, ProviderPreference::Unknown);
    assert_eq!(first.default_provider, "openrouter");
    let report = h.setup();
    assert_eq!(report.meta_preference, left_out(), "the default provider's");
    let ids: Vec<&str> = report.providers.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["openrouter", "codex"]);
    assert!(report.providers[0].is_default);
    assert!(!report.providers[0].is_ready_for_specialists);
    assert_eq!(
        report.providers[1].state,
        ProviderCredential::Grant {
            account: Some("me@example.com".to_string()),
            plan: Some("plus".to_string()),
        }
    );
    assert_eq!(report.specialists.len(), 1);
    assert_eq!(report.specialists[0].provider, "openrouter");
    assert_eq!(report.specialists[0].standing, left_out());
    // Later reports keep what was read, without asking again.
    h.send(Command::SetAutonomy(AutonomyLevel::Autonomous));
    assert_eq!(h.setup().meta_preference, left_out());
    let reads = h.rig.backend.calls();
    assert_eq!(
        reads
            .iter()
            .filter(|call| **call == FakeBackendCall::Providers)
            .count(),
        1
    );
    h.stop();
}

#[test]
fn a_report_with_only_a_hidden_provider_connected_never_names_it() {
    let mut h = Rig::new(Vec::new()).start();
    let key = Secret::new("sk-hidden-0123456789".to_string());
    h.rig.credentials.inner.store_for("meta", &key).unwrap();
    h.rig.backend.inner.on_providers(Ok((
        vec![provider("meta"), provider("openrouter")],
        vec!["meta".to_string()],
    )));
    h.send(Command::LoadSetup);
    h.setup();
    let report = h.setup();
    assert!(report.credentials.found.is_some(), "a model is connected");
    let mut json = serde_json::to_value(&report).unwrap();
    json.as_object_mut().unwrap().remove("meta_preference");
    let text = json.to_string().to_lowercase();
    assert!(!text.contains("meta"), "{text}");
    assert_eq!(
        report.meta_preference,
        ProviderPreference::LeftOut {
            preference: Vec::new()
        },
        "the preference names no hidden provider"
    );
    h.stop();
}

#[test]
fn a_preference_that_cannot_be_read_or_a_runner_not_ready_is_unknown() {
    let _t = polywright_testkit::tracing_guard();
    let mut h = Rig::new(Vec::new()).start();
    h.rig
        .backend
        .inner
        .on_providers(Err(BackendError::Unavailable("lev is gone".to_string())));
    h.send(Command::LoadSetup);
    h.setup();
    assert_eq!(h.setup().meta_preference, ProviderPreference::Unknown);
    h.stop();

    // The preference reads, but the sign-ins do not: they are left out.
    let mut h = Rig::new(Vec::new()).start();
    h.rig
        .backend
        .inner
        .on_provider_states(Err(BackendError::Unavailable("lev is gone".to_string())));
    h.send(Command::LoadSetup);
    h.setup();
    assert_eq!(h.setup().meta_preference, ProviderPreference::NotSetUp);
    h.stop();

    let missing = BackendStatus::NotInstalled {
        hint: "install it".to_string(),
    };
    let mut h = Rig::with(Vec::new(), Vec::new(), missing).start();
    h.send(Command::LoadSetup);
    h.setup();
    assert_eq!(h.setup().meta_preference, ProviderPreference::Unknown);
    assert!(
        !h.rig.backend.calls().contains(&FakeBackendCall::Providers),
        "nothing is asked of a task runner that is not ready"
    );
    h.stop();
}

fn made_default() -> PreferenceChange {
    PreferenceChange {
        standing: ProviderPreference::Preferred { made_default: true },
        added: vec!["openrouter".to_string()],
    }
}

#[test]
fn a_key_that_fills_an_empty_preference_says_which_provider_specialists_will_use() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig.backend.inner.on_share_key(Ok(made_default()));
    h.send(Command::StoreApiKey {
        key: Secret::new("sk-new".to_string()),
        share_with_leviath: true,
    });
    h.setup();
    assert_eq!(
        h.count(&|e| *e
            == Event::Notice {
                level: NoticeLevel::Info,
                text: MADE_DEFAULT.to_string(),
            }),
        1
    );
    assert_eq!(
        h.rig.settings.inner.load().unwrap().preferred_by_polywright,
        ["openrouter"],
        "what PolyWright added is recorded"
    );
    h.stop();
}

#[test]
fn a_key_shared_beside_a_preference_the_user_has_says_nothing_more() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig
        .backend
        .inner
        .on_share_key(Ok(PreferenceChange::unchanged(left_out())));
    h.send(Command::StoreApiKey {
        key: Secret::new("sk-new".to_string()),
        share_with_leviath: true,
    });
    h.setup();
    assert_eq!(h.count(&|e| matches!(e, Event::Notice { .. })), 0);
    assert!(
        h.rig
            .settings
            .inner
            .load()
            .unwrap()
            .preferred_by_polywright
            .is_empty()
    );
    h.stop();
}

#[test]
fn letting_specialists_use_the_old_way_asks_for_the_default_provider() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::LetSpecialistsUseMeta);
    h.setup();
    assert!(
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::PreferProvider {
                provider: "openrouter".to_string(),
                by_polywright: Vec::new(),
            })
    );
    h.stop();
}

#[test]
fn a_change_leviath_refuses_is_said_and_the_setup_reported() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig
        .backend
        .inner
        .on_prefer_provider(Err(BackendError::Rejected("no key".to_string())));
    h.send(Command::LetSpecialistsUseMeta);
    assert_eq!(
        h.refused(&Subject::Settings),
        "Leviath didn't take the change, so specialists still can't use OpenRouter: no key"
    );
    assert_eq!(h.setup().meta_preference, ProviderPreference::Unknown);
    h.stop();
}

#[test]
fn settings_changes_are_saved_and_refresh_setup_without_a_probe() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::LoadSetup);
    h.setup();
    h.setup();
    h.send(Command::SetAutonomy(AutonomyLevel::Autonomous));
    assert_eq!(h.setup().autonomy, AutonomyLevel::Autonomous);
    h.send(Command::SetModel {
        model: "muse-spark-2".to_string(),
        allow_data_sharing: false,
    });
    let report = h.setup();
    assert_eq!(report.model, "muse-spark-2");
    // The status from the last probe, without probing again.
    assert_eq!(
        report.backend,
        BackendStatus::Ready {
            version: "lev 1.0".to_string()
        }
    );
    h.send(Command::SetCredentialSource(CredentialSource::PolyWright));
    assert_eq!(h.setup().credentials.source, CredentialSource::PolyWright);
    let saved = h.rig.settings.inner.load().unwrap();
    assert_eq!(
        saved,
        UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            credentials: CredentialSource::PolyWright,
            model: "muse-spark-2".to_string(),
            ..UserSettings::default()
        }
    );
    assert_eq!(probes(&h), 1);
    assert_eq!(h.count(&|e| matches!(e, Event::DecisionRecorded(_))), 0);
    h.stop();
}

#[test]
fn a_data_sharing_model_needs_the_users_consent() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::SetModel {
        model: "muse-spark-1.3-contributor".to_string(),
        allow_data_sharing: false,
    });
    assert_eq!(h.refused(&Subject::Settings), CONTRIBUTOR_REFUSED);
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Setup(_))), 0);
    assert_eq!(h.rig.settings.inner.load().unwrap().model, DEFAULT_MODEL);

    h.send(Command::SetModel {
        model: "muse-spark-1.3-contributor".to_string(),
        allow_data_sharing: true,
    });
    let decision = match h.next("the consent", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(
        (
            decision.door,
            decision.category,
            decision.impact,
            decision.decided_by,
            decision.status
        ),
        (
            Door::OneWay,
            DecisionCategory::Spending,
            Impact::High,
            DecidedBy::User,
            DecisionStatus::Accepted
        )
    );
    assert_eq!(
        decision.summary,
        "Use the data-sharing model muse-spark-1.3-contributor"
    );
    assert_eq!(decision.revert, None);
    // The refresh runs on its own task: before or after the decision.
    h.until("the new model's report", &|seen| {
        seen.iter().any(
            |e| matches!(e, Event::Setup(report) if report.model == "muse-spark-1.3-contributor"),
        )
    });
    assert_eq!(h.rig.store.inner.load_decisions().unwrap(), vec![decision]);

    // Consent whose model cannot be saved records nothing.
    h.rig.settings.fail.set("save");
    h.send(Command::SetModel {
        model: "other-contributor".to_string(),
        allow_data_sharing: true,
    });
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not save your settings: ")
    );
    h.setup();
    assert_eq!(h.rig.store.inner.load_decisions().unwrap().len(), 1);
    h.stop();
}

#[test]
fn a_project_can_set_its_own_autonomy_level() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::SetProjectAutonomy(Some(AutonomyLevel::Autonomous)));
    let report = h.setup();
    assert_eq!(
        (report.autonomy, report.autonomy_from_project),
        (AutonomyLevel::Autonomous, true)
    );
    let manifest = h.rig.store.inner.load_manifest().unwrap().unwrap();
    assert_eq!(
        manifest.preferences.autonomy,
        Some(AutonomyLevel::Autonomous)
    );
    // Back to the user's default.
    h.send(Command::SetProjectAutonomy(None));
    let report = h.setup();
    assert_eq!(
        (report.autonomy, report.autonomy_from_project),
        (AutonomyLevel::Balanced, false)
    );
    h.rig.store.fail.set("save_manifest");
    h.send(Command::SetProjectAutonomy(Some(AutonomyLevel::GuideMe)));
    assert!(
        h.notice()
            .starts_with("Could not save this project's autonomy level: ")
    );
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not save this project's autonomy level: ")
    );
    assert!(!h.setup().autonomy_from_project);
    h.rig.store.fail.set("load_manifest");
    h.send(Command::SetProjectAutonomy(Some(AutonomyLevel::GuideMe)));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not read this project's manifest: ")
    );
    h.stop();
}

#[test]
fn a_projects_own_level_needs_project_state() {
    let mut h = Rig::new(Vec::new()).without_state().start();
    h.send(Command::SetProjectAutonomy(Some(AutonomyLevel::GuideMe)));
    assert_eq!(h.refused(&Subject::Settings), NO_PROJECT_STATE);
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Setup(_))), 0);
    h.stop();
}

#[test]
fn unreadable_settings_fall_back_to_defaults_with_one_warning() {
    let mut h = Rig::new(Vec::new())
        .settings(UserSettings {
            model: "custom".to_string(),
            ..UserSettings::default()
        })
        .start();
    h.rig.settings.fail.set("load");
    h.send(Command::LoadSetup);
    assert_eq!(
        h.next("the warning", &|e| matches!(e, Event::Notice { .. })),
        Event::Notice {
            level: NoticeLevel::Warning,
            text: "Your settings could not be read (settings.toml is not a valid settings file: a \
                   test failure); PolyWright is using the defaults until they are saved again."
                .to_string(),
        }
    );
    assert_eq!(h.setup().model, DEFAULT_MODEL);
    h.setup();
    h.send(Command::LoadSetup);
    h.setup();
    h.setup();
    h.rig.settings.fail.set("save");
    h.send(Command::SetModel {
        model: "other".to_string(),
        allow_data_sharing: false,
    });
    assert!(h.notice().starts_with("Could not save your settings: "));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not save your settings: ")
    );
    h.setup();
    let notices = h.count(&|e| matches!(e, Event::Notice { .. }));
    assert_eq!(notices, 2);
    h.stop();
}

#[test]
fn a_key_or_source_change_refreshes_setup_exactly_once_without_a_probe() {
    let mut h = Rig::new(vec![reply("Ready.")]).start();
    h.send(Command::StoreApiKey {
        key: Secret::new("sk-1".to_string()),
        share_with_leviath: true,
    });
    // Nothing has probed the backend yet.
    assert_eq!(h.setup().backend, BackendStatus::Unknown);
    h.send(Command::SetCredentialSource(CredentialSource::PolyWright));
    h.setup();
    let conversation = h.open();
    h.say(&conversation, "Hi");
    h.turn_finished();
    assert_eq!(h.count(&|e| matches!(e, Event::Setup(_))), 2);
    assert_eq!(probes(&h), 0);
    h.stop();
}

#[test]
fn a_shared_key_is_polywrights_own_and_goes_to_leviath_through_its_settings() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::StoreApiKey {
        key: Secret::new("sk-new".to_string()),
        share_with_leviath: true,
    });
    h.setup();
    assert_eq!(
        h.rig.credentials.inner.stored(),
        vec![Secret::new("sk-new".to_string())]
    );
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::ShareKey {
        provider: "openrouter".to_string(),
        key: Secret::new("sk-new".to_string()),
    }));
    // The next turn reads the new key, not one kept from before.
    assert_eq!(h.rig.reasoner.forgotten(), 1);
    assert_eq!(
        h.rig.settings.inner.load().unwrap().credentials,
        CredentialSource::PolyWright,
        "Leviath keeps its copy where PolyWright does not read it"
    );
    h.stop();
}

#[test]
fn a_key_leviath_refuses_is_still_polywrights() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig
        .backend
        .inner
        .on_share_key(Err(BackendError::Unavailable("lev is gone".to_string())));
    h.send(Command::StoreApiKey {
        key: Secret::new("sk-new".to_string()),
        share_with_leviath: true,
    });
    h.setup();
    let notice = "Your key is saved for PolyWright, but Leviath didn't take it, so specialists \
         can't use it yet: the backend is unavailable: lev is gone";
    assert_eq!(
        h.count(&|e| *e
            == Event::Notice {
                level: NoticeLevel::Warning,
                text: notice.to_string(),
            }),
        1
    );
    assert_eq!(
        h.rig.credentials.inner.stored(),
        vec![Secret::new("sk-new".to_string())]
    );
    h.stop();
}

#[test]
fn a_key_for_polywright_only_switches_to_its_own_item() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::StoreApiKey {
        key: Secret::new("sk-own".to_string()),
        share_with_leviath: false,
    });
    assert_eq!(h.setup().credentials.source, CredentialSource::PolyWright);
    assert_eq!(
        h.rig.settings.inner.load().unwrap().credentials,
        CredentialSource::PolyWright
    );
    // Already on PolyWright's own item: nothing to switch.
    h.send(Command::StoreApiKey {
        key: Secret::new("sk-two".to_string()),
        share_with_leviath: false,
    });
    assert_eq!(h.setup().credentials.source, CredentialSource::PolyWright);
    assert_eq!(h.rig.credentials.inner.stored().len(), 2);
    assert_eq!(h.rig.reasoner.forgotten(), 2);
    h.stop();
}

#[test]
fn a_key_that_cannot_be_stored_is_refused() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig.credentials.fail.set("store");
    h.send(Command::StoreApiKey {
        key: Secret::new("sk".to_string()),
        share_with_leviath: false,
    });
    let text =
        "Could not store the API key: the OS credential store is unavailable: locked".to_string();
    assert_eq!(
        h.next("the failure", &|e| matches!(e, Event::Notice { .. })),
        Event::Notice {
            level: NoticeLevel::Error,
            text: text.clone(),
        }
    );
    assert_eq!(h.refused(&Subject::Settings), text);
    assert_eq!(h.setup().credentials.source, CredentialSource::Leviath);
    // Nothing was stored, so the kept key still stands.
    assert_eq!(h.rig.reasoner.forgotten(), 0);
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Setup(_))), 1);
    h.stop();
}

#[test]
fn git_is_initialized_on_request() {
    let rig = Rig::new(Vec::new());
    rig.vcs.repo.store(false, Ordering::SeqCst);
    let mut h = rig.start();
    h.send(Command::LoadSetup);
    assert!(!h.setup().git_repo);
    h.setup();
    h.send(Command::InitGit);
    assert!(h.setup().git_repo);
    h.rig.vcs.fail.set("init");
    h.send(Command::InitGit);
    assert_eq!(
        h.notice(),
        "Could not make this folder a git repository: git init failed: a test failure"
    );
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not make this folder a git repository: ")
    );
    h.setup();
    assert_eq!(
        h.rig.vcs.calls(),
        vec!["init".to_string(), "init".to_string()]
    );
    h.stop();
}

#[test]
fn consenting_to_project_state_saves_what_was_kept_in_memory() {
    let mut h = Rig::new(vec![
        calls(vec![call(
            "a",
            RECORD_ASSUMPTION,
            json!({
                "summary": "Tests", "assumption": "Use node:test", "rationale": "Built in",
                "category": "testing", "impact": "low"
            }),
        )]),
        reply("Noted."),
        reply("Saved now."),
    ])
    .without_state()
    .start();
    let conversation = h.open();
    h.say(&conversation, "Pick a test runner");
    h.turn_finished();
    assert!(
        h.rig
            .store
            .inner
            .load_transcript(&conversation)
            .unwrap()
            .is_empty()
    );
    h.send(Command::LoadDecisions);
    match h.next("the ledger", &|e| matches!(e, Event::Decisions(_))) {
        Event::Decisions(ledger) => assert_eq!(ledger.len(), 1),
        other => unreachable!("{other:?}"),
    }
    assert!(h.rig.store.inner.load_decisions().unwrap().is_empty());

    h.send(Command::InitProjectState);
    h.next("the state", &|e| *e == Event::ProjectStateReady);
    assert!(h.setup().project_state);
    let manifest = h.rig.store.inner.load_manifest().unwrap().unwrap();
    assert_eq!(manifest.name, "demo");
    let saved = h.rig.store.inner.load_transcript(&conversation).unwrap();
    assert_eq!(
        saved[0],
        TranscriptRecord::opened(ConversationKind::ProjectAgent)
    );
    let messages = saved
        .iter()
        .filter(|r| matches!(r, TranscriptRecord::Message { .. }))
        .count();
    assert_eq!(messages, 3, "{saved:#?}");
    assert_eq!(h.rig.store.inner.load_decisions().unwrap().len(), 1);

    // From now on each record is saved as it happens, once.
    let before = saved.len();
    h.say(&conversation, "Thanks");
    h.turn_finished();
    assert_eq!(
        h.rig
            .store
            .inner
            .load_transcript(&conversation)
            .unwrap()
            .len(),
        before + 4
    );
    h.send(Command::InitProjectState);
    h.next("the state again", &|e| *e == Event::ProjectStateReady);
    assert_eq!(
        h.rig
            .store
            .inner
            .load_transcript(&conversation)
            .unwrap()
            .len(),
        before + 4
    );
    h.stop();
}

#[test]
fn project_state_that_cannot_be_created_is_refused() {
    let mut h = Rig::new(Vec::new()).without_state().start();
    h.rig.store.fail.set("init");
    h.send(Command::InitProjectState);
    assert!(h.notice().starts_with("Could not create .polywright/: "));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not create .polywright/: ")
    );
    assert!(!h.setup().project_state);
    h.stop();
}

#[test]
fn records_that_cannot_be_saved_are_reported() {
    let mut h = Rig::new(vec![reply("Hello.")]).start();
    h.rig.store.fail.set("append_transcript");
    let conversation = h.open();
    h.say(&conversation, "Hi");
    assert!(h.notice().starts_with("Could not save to .polywright/: "));
    h.message("the reply", &|c| matches!(c, polywright_core::conversation::MessageContent::Text { text } if text == "Hello."));
    h.stop();
}

#[test]
fn a_project_with_its_own_level_reports_it() {
    let rig = Rig::new(Vec::new()).manifest(ProjectManifest {
        preferences: polywright_core::decision::Preferences {
            autonomy: Some(AutonomyLevel::GuideMe),
            ..Default::default()
        },
        ..ProjectManifest::named("demo")
    });
    let mut h = rig.start();
    h.send(Command::LoadSetup);
    let report = h.setup();
    assert_eq!(
        (
            report.autonomy,
            report.autonomy_from_project,
            report.git_note
        ),
        (AutonomyLevel::GuideMe, true, None)
    );
    h.stop();
}

#[test]
fn the_project_scan_reports_its_summary() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::LoadSummary);
    let started = h.next("the scan", &|e| matches!(e, Event::ActivityStarted { .. }));
    assert_eq!(
        started,
        Event::ActivityStarted {
            id: ActivityId(1),
            label: "Scanning demo".to_string(),
            kind: ActivityKind::Background,
            cancellable: true,
        }
    );
    match h.next("the summary", &|e| matches!(e, Event::SummaryLoaded(_))) {
        Event::SummaryLoaded(Ok(summary)) => assert_eq!(summary.name, "demo"),
        other => unreachable!("{other:?}"),
    }
    assert_eq!(
        h.next("the scan's end", &|e| matches!(
            e,
            Event::ActivityFinished { .. }
        )),
        Event::ActivityFinished {
            id: ActivityId(1),
            outcome: ActivityOutcome::Succeeded
        }
    );
    h.stop();
}

#[test]
fn a_scan_can_be_cancelled_or_fail() {
    let unit = Rig::new(Vec::new()).unit();
    let flag = Arc::new(AtomicBool::new(false));
    unit.service
        .state()
        .targets
        .insert(ActivityId(9), Target::Scan(Arc::clone(&flag)));
    unit.service.cancel(ActivityId(9));
    assert!(flag.load(Ordering::SeqCst));
    unit.service.cancel(ActivityId(10));
    unit.service.scan(ActivityId(9), &flag);
    assert_eq!(
        unit.events(),
        vec![
            Event::SummaryLoaded(Err(SCAN_CANCELLED.to_string())),
            Event::ActivityFinished {
                id: ActivityId(9),
                outcome: ActivityOutcome::Cancelled
            },
        ]
    );
    assert!(unit.service.state().targets.is_empty());

    let mut rig = Rig::new(Vec::new());
    rig.project.root = rig.project.root.join("gone");
    let unit = rig.unit();
    unit.service.scan(ActivityId(1), &AtomicBool::new(false));
    let events = unit.events();
    let Event::ActivityFinished {
        outcome: ActivityOutcome::Failed { message },
        ..
    } = &events[1]
    else {
        unreachable!("{events:?}")
    };
    assert!(message.ends_with("does not exist"), "{message}");
    assert_eq!(events[0], Event::SummaryLoaded(Err(message.clone())));
}

#[test]
fn a_slow_key_read_is_announced_as_a_note() {
    let mut h = Rig::new(Vec::new()).start();
    // Once the service answers, it has asked to hear of slow reads.
    h.send(Command::LoadSetup);
    h.setup();
    assert!(
        h.rig
            .credentials
            .inner
            .read_slowly("approve the macOS prompt")
    );
    let note = h.next("the note", &|e| matches!(e, Event::Notice { .. }));
    assert_eq!(
        note,
        Event::Notice {
            level: NoticeLevel::Info,
            text: "approve the macOS prompt".to_string(),
        }
    );
}
