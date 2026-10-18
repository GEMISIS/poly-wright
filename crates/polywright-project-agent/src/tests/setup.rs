//! Setup, settings, keys, git, project state, and the project scan.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use polywright_backend::tools::RECORD_ASSUMPTION;
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::{CredentialSource, DEFAULT_MODEL, SettingsStore, UserSettings};
use polywright_core::setup::{BackendStatus, KeyOrigin, SetupReport};
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::worker::{NoticeLevel, SCAN_CANCELLED};
use polywright_core::{ActivityId, ActivityKind, ActivityOutcome, Command, Event, Secret};
use serde_json::json;

use super::support::*;
use crate::service::Target;

fn setup(h: &mut Harness) -> SetupReport {
    match h.next("the setup report", &|e| matches!(e, Event::Setup(_))) {
        Event::Setup(report) => report,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn the_setup_report_says_what_is_there() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::LoadSetup);
    let report = setup(&mut h);
    assert_eq!(report.credentials.source, CredentialSource::Leviath);
    assert_eq!(
        report.credentials.found,
        Some(KeyOrigin::Environment("FAKE_KEY".to_string()))
    );
    assert_eq!(
        report.backend,
        BackendStatus::Ready {
            version: "lev 1.0".to_string()
        }
    );
    assert_eq!(report.model, DEFAULT_MODEL);
    assert!(report.project_state);
    assert!(report.git_repo);
    h.stop();
}

#[test]
fn settings_changes_are_saved_and_refresh_setup() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::SetAutonomy(AutonomyLevel::Autonomous));
    setup(&mut h);
    h.send(Command::SetModel("muse-spark-2".to_string()));
    assert_eq!(setup(&mut h).model, "muse-spark-2");
    h.send(Command::SetCredentialSource(CredentialSource::PolyWright));
    assert_eq!(
        setup(&mut h).credentials.source,
        CredentialSource::PolyWright
    );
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
    assert_eq!(setup(&mut h).model, DEFAULT_MODEL);
    h.send(Command::LoadSetup);
    setup(&mut h);
    h.rig.settings.fail.set("save");
    h.send(Command::SetModel("other".to_string()));
    assert!(h.notice().starts_with("Could not save your settings: "));
    setup(&mut h);
    let notices = h
        .all()
        .iter()
        .filter(|e| matches!(e, Event::Notice { .. }))
        .count();
    assert_eq!(notices, 2);
    h.stop();
}

#[test]
fn a_key_or_source_change_refreshes_setup_exactly_once() {
    let mut h = Rig::new(vec![reply("Ready.")]).start();
    h.send(Command::StoreApiKey {
        key: Secret::new("sk-1".to_string()),
        share_with_leviath: true,
    });
    setup(&mut h);
    h.send(Command::SetCredentialSource(CredentialSource::PolyWright));
    setup(&mut h);
    let conversation = h.open();
    h.say(&conversation, "Hi");
    h.turn_finished();
    let reports = h
        .all()
        .iter()
        .filter(|e| matches!(e, Event::Setup(_)))
        .count();
    assert_eq!(reports, 2);
    h.stop();
}

#[test]
fn a_shared_key_keeps_the_leviath_source() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::StoreApiKey {
        key: Secret::new("sk-new".to_string()),
        share_with_leviath: true,
    });
    setup(&mut h);
    assert_eq!(
        h.rig.credentials.inner.stored(),
        vec![(Secret::new("sk-new".to_string()), true)]
    );
    assert_eq!(
        h.rig.settings.inner.load().unwrap().credentials,
        CredentialSource::Leviath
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
    assert_eq!(
        setup(&mut h).credentials.source,
        CredentialSource::PolyWright
    );
    assert_eq!(
        h.rig.settings.inner.load().unwrap().credentials,
        CredentialSource::PolyWright
    );
    // Already on PolyWright's own item: nothing to switch.
    h.send(Command::StoreApiKey {
        key: Secret::new("sk-two".to_string()),
        share_with_leviath: false,
    });
    assert_eq!(
        setup(&mut h).credentials.source,
        CredentialSource::PolyWright
    );
    assert_eq!(h.rig.credentials.inner.stored().len(), 2);
    h.stop();
}

#[test]
fn a_key_that_cannot_be_stored_is_reported() {
    let mut h = Rig::new(Vec::new()).start();
    h.rig.credentials.fail.set("store");
    h.send(Command::StoreApiKey {
        key: Secret::new("sk".to_string()),
        share_with_leviath: false,
    });
    assert_eq!(
        h.next("the failure", &|e| matches!(e, Event::Notice { .. })),
        Event::Notice {
            level: NoticeLevel::Error,
            text: "Could not store the API key: the OS credential store is unavailable: locked"
                .to_string(),
        }
    );
    assert_eq!(setup(&mut h).credentials.source, CredentialSource::Leviath);
    h.stop();
}

#[test]
fn git_is_initialized_on_request() {
    let rig = Rig::new(Vec::new());
    rig.vcs.repo.store(false, Ordering::SeqCst);
    let mut h = rig.start();
    h.send(Command::LoadSetup);
    assert!(!setup(&mut h).git_repo);
    h.send(Command::InitGit);
    assert!(setup(&mut h).git_repo);
    h.rig.vcs.fail.set("init");
    h.send(Command::InitGit);
    assert_eq!(
        h.notice(),
        "Could not make this folder a git repository: git init failed: a test failure"
    );
    setup(&mut h);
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
    assert!(setup(&mut h).project_state);
    let manifest = h.rig.store.inner.load_manifest().unwrap().unwrap();
    assert_eq!(manifest.name, "demo");
    let saved = h.rig.store.inner.load_transcript(&conversation).unwrap();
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
fn project_state_that_cannot_be_created_is_reported() {
    let mut h = Rig::new(Vec::new()).without_state().start();
    h.rig.store.fail.set("init");
    h.send(Command::InitProjectState);
    assert!(h.notice().starts_with("Could not create .polywright/: "));
    assert!(!setup(&mut h).project_state);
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
