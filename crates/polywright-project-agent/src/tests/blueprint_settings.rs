//! PolyWright's agents in Leviath from Settings, and what installing them
//! records in the user's settings.

use polywright_backend::BackendError;
use polywright_backend::fake::FakeBackendCall;
use polywright_core::blueprints::{
    self, AgentBlueprint, BlueprintState, InstalledAgent, KeptAgent,
};
use polywright_core::settings::UserSettings;
use polywright_core::{Command, Event, TaskAnswer};

use super::blueprints::{
    CODER, INVESTIGATOR, answer, blueprint_writes, by_name, dispatching, dispatching_each,
    question_about, recorded, settings, shipped, started, started_all,
};
use super::support::*;
use crate::agent_blueprints::settings::NO_BLUEPRINTS;

/// The rows of the next settings answer, and the install it answers.
fn listed(h: &mut Harness) -> (Result<Vec<AgentBlueprint>, String>, Option<String>) {
    match h.next("the agents in Leviath", &|e| {
        matches!(e, Event::AgentBlueprints { .. })
    }) {
        Event::AgentBlueprints { rows, installed } => (rows, installed),
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn settings_list_each_built_in_where_it_stands() {
    let rig = Rig::new(Vec::new());
    rig.backend.inner.keep_blueprints();
    let shipped_coder = shipped(&rig, "coder");
    let investigator = shipped(&rig, "investigator");
    let old = rig.backend.inner.seed_blueprint(CODER, "old manifest");
    rig.backend.inner.seed_blueprint(INVESTIGATOR, "edited");
    let mut settings_then = recorded(
        UserSettings::default(),
        CODER,
        "old manifest",
        "old",
        Vec::new(),
    );
    settings_then.installed_agents.insert(
        INVESTIGATOR.to_string(),
        InstalledAgent {
            digest: "what PolyWright installed".to_string(),
            graph: investigator.graph_digest.clone(),
            version: "0.0.1".to_string(),
            stages: Vec::new(),
        },
    );
    settings_then.kept_agents.insert(
        INVESTIGATOR.to_string(),
        KeptAgent {
            installed: blueprints::digest("edited"),
            shipped: investigator.graph_digest.clone(),
        },
    );
    let mut h = rig.settings(settings_then).start();
    h.send(Command::CheckAgentBlueprints);
    let (rows, installed) = listed(&mut h);
    let rows = rows.expect("rows");
    assert_eq!(installed, None);
    assert_eq!(rows.len(), h.rig.catalog.built_ins().len());
    // Every built-in is asked about by name, in one read.
    let names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
    assert!(
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::Blueprints(names))
    );
    let coder = rows.iter().find(|row| row.name == CODER).expect("coder");
    assert_eq!(coder.state, BlueprintState::Outdated);
    assert_eq!(coder.installed_digest.as_deref(), Some(old.digest.as_str()));
    assert!(!coder.kept);
    assert!(
        coder.changes[0].starts_with("Version "),
        "{:?}",
        coder.changes
    );
    let investigator_row = rows.iter().find(|row| row.name == INVESTIGATOR).unwrap();
    assert_eq!(investigator_row.state, BlueprintState::Modified);
    assert!(investigator_row.kept);
    assert!(investigator_row.changes.is_empty());
    let scout = rows
        .iter()
        .find(|row| row.name == "polywright-provider-scout")
        .expect("scout");
    assert_eq!(scout.state, BlueprintState::Missing);
    assert_eq!(scout.installed_digest, None);
    // Reading changed nothing.
    assert!(blueprint_writes(&h).is_empty());
    // Install the missing one, and update the outdated one at the revision
    // seen; each answer says which it answers.
    h.send(Command::InstallAgentBlueprint {
        name: "polywright-provider-scout".to_string(),
        installed: None,
    });
    let (after, installed) = listed(&mut h);
    assert_eq!(installed.as_deref(), Some("polywright-provider-scout"));
    let scout = after
        .expect("rows")
        .into_iter()
        .find(|row| row.name == "polywright-provider-scout")
        .expect("scout");
    assert_eq!(scout.state, BlueprintState::Current);
    h.send(Command::InstallAgentBlueprint {
        name: CODER.to_string(),
        installed: Some(old.digest.clone()),
    });
    let (after, _) = listed(&mut h);
    let coder = after
        .expect("rows")
        .into_iter()
        .find(|row| row.name == CODER)
        .expect("coder");
    assert_eq!(coder.state, BlueprintState::Current);
    assert_eq!(
        coder.installed_digest.as_deref(),
        Some(shipped_coder.digest.as_str())
    );
    h.stop();
}

#[test]
fn settings_never_replace_a_copy_changed_since_it_was_seen() {
    let rig = Rig::new(Vec::new());
    rig.backend.inner.keep_blueprints();
    rig.backend.inner.seed_blueprint(CODER, "edited again");
    let mut h = rig.start();
    h.send(Command::InstallAgentBlueprint {
        name: CODER.to_string(),
        installed: Some(blueprints::digest("edited")),
    });
    let notice = h.notice();
    assert!(notice.contains("changed since you last looked"), "{notice}");
    assert!(listed(&mut h).0.is_ok());
    h.send(Command::InstallAgentBlueprint {
        name: "polywright-nobody".to_string(),
        installed: None,
    });
    let notice = h.notice();
    assert!(
        notice.contains("no agent installed as polywright-nobody"),
        "{notice}"
    );
    assert!(listed(&mut h).0.is_ok());
    // An install Leviath refuses is said, and the rows show where it stands.
    h.rig
        .backend
        .inner
        .on_install_blueprint(Err(BackendError::Rejected("refused".into())));
    h.send(Command::InstallAgentBlueprint {
        name: INVESTIGATOR.to_string(),
        installed: None,
    });
    let notice = h.notice();
    assert!(
        notice.contains("couldn't install the investigator"),
        "{notice}"
    );
    assert!(listed(&mut h).0.is_ok());
    assert_eq!(blueprint_writes(&h).len(), 1);
    // Leviath can't be read.
    let down = || BackendError::Unavailable("down".into());
    h.rig.backend.inner.on_blueprints(Err(down()));
    h.send(Command::InstallAgentBlueprint {
        name: CODER.to_string(),
        installed: None,
    });
    let notice = h.notice();
    assert!(notice.contains("left the coder agent as it is"), "{notice}");
    let (rows, _) = listed(&mut h);
    assert!(
        rows.as_ref()
            .is_err_and(|why| why.contains("couldn't read")),
        "{rows:?}"
    );
    h.stop();
}

#[test]
fn a_task_runner_without_the_blueprint_api_says_to_update_it() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::CheckAgentBlueprints);
    assert_eq!(listed(&mut h).0, Err(NO_BLUEPRINTS.to_string()));
    assert!(NO_BLUEPRINTS.starts_with("Update Leviath to keep PolyWright’s agents installed"));
    h.stop();
}

#[test]
fn an_update_made_in_settings_starts_the_tasks_asking_about_it() {
    let rig = dispatching(Vec::new());
    let shipped = shipped(&rig, "coder");
    let old = rig.backend.inner.seed_blueprint(CODER, "old manifest");
    let rig = rig.settings(recorded(
        UserSettings::default(),
        CODER,
        "old manifest",
        "old",
        Vec::new(),
    ));
    let (mut h, task) = started(rig);
    question_about(&mut h, CODER);
    h.send(Command::InstallAgentBlueprint {
        name: CODER.to_string(),
        installed: Some(old.digest),
    });
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(CODER, &shipped.digest));
    h.stop();
}

#[test]
fn agents_installed_at_once_keep_each_other_s_records() {
    let rig = dispatching_each(&[&["coder", "investigator"]], Vec::new());
    let (h, _) = started_all(rig, 2);
    h.rig.backend.wait_started(2);
    let records = settings(&h).installed_agents;
    assert!(records.contains_key(CODER), "{records:?}");
    assert!(records.contains_key(INVESTIGATOR), "{records:?}");
    h.stop();
}

#[test]
fn settings_that_cannot_be_read_are_never_written_over() {
    let rig = dispatching(Vec::new());
    rig.settings.fail.set("load");
    let (mut h, task) = started(rig);
    // It still runs, by the name it was installed under.
    assert!(h.rig.backend.started_task(&task).blueprint.is_some());
    let notice = h.next(
        "the skipped record",
        &|e| matches!(e, Event::Notice { text, .. } if text.contains("couldn't record")),
    );
    assert!(format!("{notice:?}").contains("installed the coder agent"));
    h.rig.settings.fail.clear("load");
    assert_eq!(settings(&h), UserSettings::default(), "nothing written");
    h.stop();
    // Settings that can't be saved are said too.
    let rig = dispatching(Vec::new());
    rig.settings.fail.set("save");
    let (mut h, task) = started(rig);
    h.rig.backend.started_task(&task);
    h.next(
        "the unsaved record",
        &|e| matches!(e, Event::Notice { text, .. } if text.contains("couldn't record")),
    );
    h.stop();
}

#[test]
fn a_kept_answer_is_recorded_through_the_same_writer() {
    let rig = dispatching(Vec::new());
    rig.backend.inner.seed_blueprint(CODER, "someone else's");
    let (mut h, task) = started(rig);
    question_about(&mut h, CODER);
    h.rig.settings.fail.set("load");
    answer(&h, &task, CODER, TaskAnswer::option(blueprints::KEEP_ID));
    h.next("the skipped keep", &|e| {
        matches!(e, Event::Notice { text, .. } if text.contains("that you keep your coder agent"))
    });
    h.rig.backend.started_task(&task);
    h.stop();
}
