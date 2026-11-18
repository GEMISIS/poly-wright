//! Which agents can run, worked out on the worker and published with the
//! model: an agent no model runs is badged with why, the check starts
//! nothing, and it runs again when the agents or the models change and
//! when the user asks.

use panel_spec::slice::{Actor, Origin};
use polywright_backend::BackendStatus;
use polywright_context::{Envelope, Mutation};
use polywright_core::capability::{ConnectHow, ProviderAuth, ProviderInfo, ProviderOffer};
use polywright_core::worker::{Event, PanelCommand, PanelEvent};
use polywright_testkit::wait_until;
use serde_json::json;

use polywright_core::store::StateStore;

use super::*;
use crate::panel_host::tests::wait_for;
use crate::tests::routing::{mine, obj};
use crate::tests::support::{Rig, Unit};

/// A unit whose project has the mesh checker: it reads meshes, which no
/// model the user set up does.
fn mesh_unit(status: BackendStatus) -> Unit {
    let rig = Rig::with(Vec::new(), Vec::new(), status);
    let mut specialist = mine("mesh-checker", vec![obj()], true);
    for stage in specialist.graph["stages"].as_array_mut().unwrap() {
        stage["model"]["models"] = json!([{"provider": "acme", "model": "mesh-1"}]);
    }
    specialist.graph["stages"][0]["layout"]["regions"] =
        json!([{"name": "meshes", "accepts": ["model/stl"]}]);
    rig.store.inner.save_specialist(&specialist).unwrap();
    let unit = rig.unit();
    // As the setup check leaves it.
    unit.service.probe_backend();
    unit
}

/// What the models sent say can't run, newest last.
fn published(unit: &Unit) -> Vec<BTreeMap<String, String>> {
    unit.link
        .drain()
        .into_iter()
        .filter_map(|event| match event {
            Event::Panel(PanelEvent::Model(model)) => Some(model.unavailable.clone()),
            _ => None,
        })
        .collect()
}

fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 1.0".to_owned(),
    }
}

#[test]
fn an_agent_no_model_runs_is_published_with_why_and_the_check_starts_nothing() {
    let unit = mesh_unit(ready());
    unit.link.drain();
    unit.service.check_agents(None);
    let blocked = unit.service.panels.availability.blocked();
    let why = &blocked["mesh-checker"];
    assert!(why.contains("model/stl"), "{why}");
    assert_eq!(blocked.len(), 1, "the built-in agents can run: {blocked:?}");
    let sent = published(&unit);
    assert_eq!(sent.last(), Some(&blocked));
    // Nothing was started, nor asked of the user.
    assert!(unit.rig.backend.started().is_empty());
    assert!(
        !unit
            .events()
            .iter()
            .any(|event| matches!(event, Event::CapabilityNeeded { .. }))
    );
    // Checked again with nothing changed: nothing is sent.
    unit.service.check_agents(None);
    assert!(published(&unit).is_empty());
    // A check of another agent keeps what was found of this one; one no
    // longer there is dropped.
    unit.service.check_agents(Some(&["scout".to_owned()]));
    assert!(
        unit.service
            .panels
            .availability
            .blocked()
            .contains_key("mesh-checker")
    );
    unit.rig
        .store
        .inner
        .remove_specialist("mesh-checker")
        .unwrap();
    unit.service.check_agents(Some(&["scout".to_owned()]));
    assert!(unit.service.panels.availability.blocked().is_empty());
}

#[test]
fn no_task_runner_means_no_agent_can_run() {
    let status = BackendStatus::NotInstalled {
        hint: "brew install leviath".to_owned(),
    };
    let unit = mesh_unit(status);
    unit.service.check_agents(None);
    let blocked = unit.service.panels.availability.blocked();
    assert_eq!(blocked.len(), unit.service.button_agents().len());
    assert!(blocked.values().all(|why| why.contains("not installed")));
}

#[test]
fn a_task_runner_never_looked_at_or_no_project_state_is_said_too() {
    // Never looked at: nothing is said of it (the check never probes).
    let unit = Rig::new(Vec::new()).unit();
    unit.service.check_agents(None);
    assert!(unit.service.panels.availability.blocked().is_empty());
    assert!(
        unit.rig.backend.calls().is_empty(),
        "{:?}",
        unit.rig.backend.calls()
    );
    // No project state: nothing can run.
    let unit = Rig::new(Vec::new()).without_state().unit();
    unit.service.check_agents(None);
    let blocked = unit.service.panels.availability.blocked();
    assert!(blocked.values().all(|why| why == crate::calls::NO_STATE));
}

#[test]
fn a_change_of_agents_or_models_and_a_press_check_again() {
    let unit = mesh_unit(ready());
    unit.service.start_panels();
    let checked = || {
        unit.service
            .panels
            .availability
            .blocked()
            .contains_key("mesh-checker")
    };
    // On open.
    wait_until("checked on open", &mut || checked());
    // The agents changed: checked again.
    lock(&unit.service.panels.availability.blocked).clear();
    unit.service.emit(Event::Agents(Vec::new()));
    wait_until("checked when the agents changed", &mut || checked());
    // The task runner was looked at.
    lock(&unit.service.panels.availability.blocked).clear();
    unit.service.report_setup();
    wait_until("checked when the task runner was looked at", &mut || {
        checked()
    });
    // The user asked.
    lock(&unit.service.panels.availability.blocked).clear();
    unit.service.panel(PanelCommand::CheckAgents {
        panel: "p".to_owned(),
        agents: vec!["mesh-checker".to_owned()],
    });
    wait_until("checked when asked", &mut || checked());
    unit.service.stop_panels();
}

/// Apply `mutation` to `unit`'s model, as the user.
fn apply(unit: &Unit, mutation: Mutation) {
    let envelope = Envelope::new(mutation, Actor::User, Origin::System);
    unit.service.model().apply(envelope).unwrap();
}

/// A command item `command/<id>` running `argv`.
fn command(unit: &Unit, id: &str, argv: &[&str]) {
    let fields = json!({"title": format!("Run {id}"), "argv": argv});
    apply(
        unit,
        Mutation::CreateItem {
            kind: polywright_core::kind::COMMAND.to_owned(),
            id: Some(id.to_owned()),
            fields: fields.as_object().cloned().unwrap(),
        },
    );
}

#[test]
fn a_command_whose_program_is_missing_is_published_with_why_and_nothing_runs() {
    let unit = Rig::new(Vec::new()).unit();
    command(
        &unit,
        "playtest",
        &["polywright-no-such-program", "--path", "."],
    );
    command(&unit, "list", &["ls"]);
    unit.link.drain();
    unit.service.check_agents(None);
    let blocked = unit.service.panels.availability.blocked();
    assert_eq!(
        blocked.get("command/playtest").map(String::as_str),
        Some("polywright-no-such-program isn't installed")
    );
    assert!(!blocked.contains_key("command/list"), "{blocked:?}");
    let sent = published(&unit);
    assert!(sent.last().unwrap().contains_key("command/playtest"));
    // A press is refused with why: no approval asked, nothing started.
    unit.service.panel(PanelCommand::Run {
        panel: "p".to_owned(),
        command: "command/playtest".to_owned(),
    });
    let refused = wait_for(&unit, "the refusal", |event| match event {
        Event::Panel(PanelEvent::Refused { errors, .. }) => Some(errors.clone()),
        Event::Panel(PanelEvent::Approval { .. }) => panic!("a missing program is never asked"),
        _ => None,
    });
    assert_eq!(
        refused[0].message,
        "“Run playtest” can't run: polywright-no-such-program isn't installed"
    );
    let items = unit.service.model().backend().load_all_items().unwrap();
    let mut kinds = items.iter().map(|item| item.kind.as_str());
    assert!(kinds.all(|kind| kind != polywright_core::kind::RUN));
}

#[test]
fn a_program_that_isnt_there_yet_names_the_command_that_may_build_it() {
    let unit = Rig::new(Vec::new()).unit();
    command(&unit, "play", &["./build/game"]);
    command(&unit, "playtest", &["polywright-no-such-program"]);
    let why = |key: &str| {
        unit.service.check_agents(None);
        unit.service.panels.availability.blocked().remove(key)
    };
    // No command builds the project: only that it isn't there yet.
    assert_eq!(
        why("command/play").as_deref(),
        Some("./build/game isn't there yet")
    );
    let fields = json!({"title": "Build", "argv": ["./tools/build.sh"], "category": "make"});
    apply(
        &unit,
        Mutation::CreateItem {
            kind: polywright_core::kind::COMMAND.to_owned(),
            id: Some("build".to_owned()),
            fields: fields.as_object().cloned().unwrap(),
        },
    );
    assert_eq!(
        why("command/play").as_deref(),
        Some("./build/game isn't there yet; if “Build” makes it, press that first")
    );
    // The build is not said to build itself, and a program that isn't
    // installed is not one a build makes.
    assert_eq!(
        why("command/build").as_deref(),
        Some("./tools/build.sh isn't there yet")
    );
    assert_eq!(
        why("command/playtest").as_deref(),
        Some("polywright-no-such-program isn't installed")
    );
}

#[test]
fn a_change_of_a_command_and_check_again_look_again() {
    let unit = Rig::new(Vec::new()).unit();
    command(&unit, "playtest", &["polywright-no-such-program"]);
    unit.service.start_panels();
    let blocked = || unit.service.panels.availability.blocked();
    // On open.
    wait_until("checked on open", &mut || {
        blocked().contains_key("command/playtest")
    });
    // Checking something else keeps what was found of it.
    unit.service.check_agents(Some(&["scout".to_owned()]));
    assert!(blocked().contains_key("command/playtest"));
    // Its program changed to one that is there: checked again.
    apply(
        &unit,
        Mutation::SetField {
            item: "command/playtest".to_owned(),
            path: "/argv".to_owned(),
            value: json!(["ls"]),
        },
    );
    wait_until("checked when it changed", &mut || blocked().is_empty());
    // Asked again, a deleted one is forgotten.
    lock(&unit.service.panels.availability.blocked)
        .insert("command/playtest".to_owned(), "stale".to_owned());
    apply(
        &unit,
        Mutation::DeleteItem {
            item: "command/playtest".to_owned(),
        },
    );
    lock(&unit.service.panels.availability.blocked)
        .insert("command/playtest".to_owned(), "stale".to_owned());
    unit.service.panel(PanelCommand::CheckAgents {
        panel: "p".to_owned(),
        agents: vec!["command/playtest".to_owned()],
    });
    wait_until("checked when asked", &mut || blocked().is_empty());
    unit.service.stop_panels();
}

#[test]
fn a_waiting_stage_says_what_it_needs_and_what_could_give_it() {
    let need = StageNeed {
        stage: "generate".to_owned(),
        reads: vec!["model/stl".to_owned()],
        writes: Vec::new(),
        tools: false,
        purpose: None,
        clarity: Default::default(),
    };
    let unknown = waiting(&need, &CapabilityStatus::Unknown);
    assert_eq!(
        unknown,
        "no model you set up handles model/stl for its generate stage; nothing PolyWright knows \
         of can yet"
    );
    let offer = ProviderOffer {
        provider: ProviderInfo {
            id: "chime".to_owned(),
            name: "Chime".to_owned(),
            auth: ProviderAuth::ApiKey,
            configured: false,
        },
        models: Vec::new(),
        how: ConnectHow::ApiKey {
            provider: "chime".to_owned(),
            get_key_url: None,
            steps: Vec::new(),
        },
    };
    let audio = StageNeed {
        writes: vec!["audio/*".to_owned()],
        ..need
    };
    let provider = waiting(&audio, &CapabilityStatus::NeedsProvider { offer });
    assert!(
        provider.starts_with("no model you set up handles audio/*"),
        "{provider}"
    );
    assert!(
        provider.ends_with("Chime has one once you connect it"),
        "{provider}"
    );
}
