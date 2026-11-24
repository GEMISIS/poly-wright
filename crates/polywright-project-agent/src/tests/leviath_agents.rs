//! Agents installed in Leviath: listed in every project beside its own and
//! the built-ins, shown read-only, dispatched by name with their inputs;
//! and project agents saved there, and removed, from the agent's page.

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{DISPATCH_SPECIALIST, DispatchArgs, FOLLOW_UP_TASK};
use polywright_backend::{BackendError, BlueprintRef};
use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::blueprints;
use polywright_core::saved_agents::{NameTaken, Origin, SavedAgent};
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::specialist::{AgentSummary, ProjectSpecialist};
use polywright_core::store::StateStore;
use polywright_core::{Command, Event};
use serde_json::{Value, json};

use super::blueprints::ready;
use super::routing::mine;
use super::support::*;
use crate::leviath_agents::save::{BUILT_IN_NAME, NO_SAVING, NOT_SAVED};

/// An installed linter's graph: it reads, takes the task, the project and
/// a required topic, and an optional strictness.
fn lint_graph() -> Value {
    json!({
        "stages": [{ "name": "look", "tools": ["read_file"], "model": { "models": ["m1"] } }],
        "inputs": [
            { "name": "task", "required": true },
            { "name": "project", "required": false },
            { "name": "topic", "required": true, "description": "What to lint for." },
            { "name": "strict", "required": false, "type": { "kind": "bool" } },
        ],
    })
}

/// `graph` installed as `name`, as Leviath keeps a manifest.
fn manifest(name: &str, graph: &Value) -> String {
    blueprints::saved_manifest(name, "1", "Lints.", graph).unwrap()
}

/// A rig on a backend that keeps blueprints, with the project agent
/// `tidy`, and `lint` installed; plus PolyWright's own coder, one named
/// as the coder, and one named as `tidy`, none of them listed as
/// installed.
fn rig_with(steps: Vec<Step>) -> (Rig, ProjectSpecialist, String) {
    let rig = Rig::with(steps, Vec::new(), ready());
    rig.backend.inner.keep_blueprints();
    let tidy = mine("tidy", Vec::new(), true);
    rig.store.inner.save_specialist(&tidy).unwrap();
    let fake = &rig.backend.inner;
    let lint = fake.seed_blueprint("lint", &manifest("lint", &lint_graph()));
    fake.seed_blueprint("polywright-coder", "[graph]");
    fake.seed_blueprint("coder", "[graph]");
    fake.seed_blueprint("tidy", "[graph]");
    (rig, tidy, lint.digest)
}

fn rig() -> (Rig, ProjectSpecialist, String) {
    rig_with(Vec::new())
}

fn page_command(command: AgentPageCommand) -> Command {
    Command::AgentPage(command)
}

fn install(agent: &str, name: &str, replace: Option<&str>) -> Command {
    page_command(AgentPageCommand::Install {
        agent: agent.to_string(),
        name: name.to_string(),
        replace: replace.map(str::to_string),
    })
}

fn uninstall(agent: &str, name: &str, digest: &str) -> Command {
    page_command(AgentPageCommand::Uninstall {
        agent: agent.to_string(),
        name: name.to_string(),
        digest: digest.to_string(),
    })
}

fn page_news(h: &mut Harness) -> AgentPageEvent {
    match h.next("the page", &|e| matches!(e, Event::AgentPage(_))) {
        Event::AgentPage(event) => event,
        other => unreachable!("{other:?}"),
    }
}

fn page(h: &mut Harness) -> AgentPage {
    match page_news(h) {
        AgentPageEvent::Loaded(page) => *page,
        other => unreachable!("{other:?}"),
    }
}

fn refused(h: &mut Harness) -> String {
    match page_news(h) {
        AgentPageEvent::Refused { problems, .. } => problems.join(" "),
        other => unreachable!("{other:?}"),
    }
}

fn agents(h: &mut Harness) -> Vec<AgentSummary> {
    match h.next("the agents", &|e| matches!(e, Event::Agents(_))) {
        Event::Agents(list) => list,
        other => unreachable!("{other:?}"),
    }
}

fn settings(rig: &Rig) -> UserSettings {
    rig.settings.inner.load().unwrap()
}

/// `settings` recording that the user saved `name` from `agent` here.
fn saved_here(rig: &Rig, name: &str, agent: &str, digest: &str) -> UserSettings {
    let mut settings = UserSettings::default();
    let saved = SavedAgent {
        digest: digest.to_string(),
        project: rig.project.root.display().to_string(),
        agent: agent.to_string(),
    };
    settings.saved_agents.insert(name.to_string(), saved);
    settings
}

fn args(specialist: &str, inputs: &[(&str, &str)]) -> DispatchArgs {
    let mut args: DispatchArgs = serde_json::from_value(dispatch_args(specialist)).unwrap();
    args.inputs = inputs
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    args
}

#[test]
fn every_installed_agent_is_listed_once_beside_the_project_s_and_the_built_ins() {
    let (rig, _, digest) = rig();
    let mut h = rig.start();
    h.send(Command::LoadAgents);
    let list = agents(&mut h);
    let installed: Vec<&AgentSummary> = list.iter().filter(|a| a.installed.is_some()).collect();
    assert_eq!(installed.len(), 1, "{list:#?}");
    let lint = installed[0];
    assert_eq!(lint.id, "lint");
    assert_eq!(lint.name, "Lint");
    assert_eq!(lint.description, "Lints.");
    assert!(lint.read_only);
    assert_eq!(lint.origin(), Origin::Installed);
    let copy = lint.installed.clone().unwrap();
    assert_eq!(
        (copy.digest, copy.version, copy.saved),
        (digest, "1".to_string(), false)
    );
    let origins = |id: &str| -> Vec<Origin> {
        let named = list.iter().filter(|a| a.id == id);
        named.map(AgentSummary::origin).collect()
    };
    assert_eq!(origins("coder"), [Origin::BuiltIn]);
    assert_eq!(origins("tidy"), [Origin::Project]);
    assert!(list.iter().all(|a| !a.id.starts_with("polywright-")));
    h.stop();
}

#[test]
fn nothing_installed_is_listed_or_offered_without_the_blueprint_api_or_leviath() {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), true))
        .unwrap();
    rig.backend.inner.seed_blueprint("lint", "[graph]");
    let unit = rig.unit();
    assert!(unit.service.installed_agents().is_empty());
    assert!(unit.service.installed_agent("lint").is_none());
    let page = unit.service.agent_page_now("tidy").unwrap();
    assert!(!page.can_save && page.saved_as.is_none());
    // Kept, but unreadable: nothing either.
    unit.rig.backend.inner.keep_blueprints();
    unit.rig
        .backend
        .inner
        .on_installed_agents(Err(BackendError::Unavailable("down".to_string())));
    assert!(unit.service.installed_agents().is_empty());
}

#[test]
fn an_installed_agent_s_page_shows_how_it_works_and_that_it_is_installed() {
    let (rig, _, digest) = rig();
    let mut h = rig.start();
    h.send(page_command(AgentPageCommand::Load("lint".to_string())));
    let shown = page(&mut h);
    assert!(!shown.built_in && !shown.can_save && shown.saved_as.is_none());
    let copy = shown.installed.unwrap();
    assert_eq!((copy.name.as_str(), copy.digest), ("lint", digest));
    assert_eq!(shown.specialist.name, "Lint");
    assert_eq!(shown.specialist.graph["stages"][0]["name"], "look");
    assert_eq!(shown.summary.origin(), Origin::Installed);
    assert!(shown.versions.is_empty() && shown.stages.is_empty());
    h.stop();
}

#[test]
fn a_project_agent_is_saved_for_every_project_under_the_name_chosen() {
    let (rig, tidy, _) = rig();
    let mut h = rig.start();
    h.send(page_command(AgentPageCommand::Load("tidy".to_string())));
    let before = page(&mut h);
    assert!(before.can_save && before.saved_as.is_none());
    h.send(install("tidy", " tidy-shared ", None));
    let after = page(&mut h);
    let saved = after.saved_as.clone().expect("saved");
    assert_eq!(saved.name, "tidy-shared");
    assert!(saved.saved);
    let manifest = h
        .rig
        .backend
        .calls()
        .into_iter()
        .find_map(|call| match call {
            FakeBackendCall::InstallBlueprint { name, manifest } if name == "tidy-shared" => {
                Some(manifest)
            }
            _ => None,
        })
        .expect("installed");
    assert!(manifest.starts_with(blueprints::SAVED_HEADER), "{manifest}");
    let (description, graph) = blueprints::read_manifest(&manifest).unwrap();
    assert_eq!(description, tidy.description);
    let names: Vec<&str> = graph["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|input| input["name"].as_str())
        .collect();
    for given in ["project", "request", "constraints", "acceptance"] {
        assert!(names.contains(&given), "{given} in {names:?}");
    }
    let rig = h.stop();
    let recorded = settings(&rig).saved_agents["tidy-shared"].clone();
    assert_eq!(recorded.agent, "tidy");
    assert_eq!(recorded.digest, saved.digest);
    let ledger = rig.store.inner.load_decisions().unwrap();
    assert!(
        ledger
            .iter()
            .any(|d| d.summary.contains("for every project"))
    );
}

#[test]
fn a_name_taken_is_asked_about_and_replaced_only_at_the_revision_seen() {
    let (rig, _, digest) = rig();
    let mut h = rig.start();
    h.send(install("tidy", "lint", None));
    let taken = match page_news(&mut h) {
        AgentPageEvent::NameTaken { agent, taken } => {
            assert_eq!(agent, "tidy");
            taken
        }
        other => unreachable!("{other:?}"),
    };
    assert_eq!(
        taken,
        NameTaken {
            name: "lint".to_string(),
            digest: digest.clone(),
            saved: false
        }
    );
    h.send(install("tidy", "lint", Some("stale")));
    assert!(refused(&mut h).contains("changed since you looked"));
    h.send(install("tidy", "lint", Some(&digest)));
    assert_eq!(page(&mut h).saved_as.unwrap().name, "lint");
    let replaced = h.rig.backend.calls().into_iter().any(|call| {
        matches!(call, FakeBackendCall::UpdateBlueprint { name, digest: pin, .. }
            if name == "lint" && pin == digest)
    });
    assert!(replaced);
    let rig = h.stop();
    let ledger = rig.store.inner.load_decisions().unwrap();
    assert!(ledger.iter().any(|d| d.choice.contains("Replace")));
}

#[test]
fn a_save_is_refused_with_why_and_nothing_is_written() {
    let (rig, _, _) = rig();
    let mut odd = mine("odd", Vec::new(), true);
    odd.graph["stages"][0]["weight"] = Value::Null;
    rig.store.inner.save_specialist(&odd).unwrap();
    rig.backend
        .inner
        .on_install_blueprint(Err(BackendError::Rejected("invalid".to_string())));
    let mut h = rig.start();
    h.send(install("tidy", "polywright-tidy", None));
    assert!(refused(&mut h).contains("PolyWright’s own agents"));
    h.send(install("tidy", "coder", None));
    assert_eq!(refused(&mut h), BUILT_IN_NAME);
    h.send(install("gone", "gone", None));
    assert!(refused(&mut h).contains("any more"));
    h.send(install("odd", "odd", None));
    assert!(refused(&mut h).contains("couldn't write this agent"));
    h.send(install("tidy", "fresh", None));
    assert!(refused(&mut h).contains("couldn't save this agent"));
    let rig = h.stop();
    assert!(settings(&rig).saved_agents.is_empty());
}

#[test]
fn saving_needs_a_task_runner_that_keeps_installed_agents() {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), true))
        .unwrap();
    let mut h = rig.start();
    h.send(install("tidy", "tidy", None));
    assert_eq!(refused(&mut h), NO_SAVING);
    h.stop();
}

#[test]
fn a_saved_agent_is_removed_from_its_project_s_page_or_its_own() {
    let (rig, _, digest) = rig();
    let recorded = saved_here(&rig, "lint", "elsewhere", &digest);
    let rig = rig.settings(recorded);
    let mut h = rig.start();
    h.send(install("tidy", "tidy-shared", None));
    let saved = page(&mut h).saved_as.unwrap();
    h.send(uninstall("tidy", "tidy-shared", &saved.digest));
    assert!(page(&mut h).saved_as.is_none());
    h.send(uninstall("lint", "lint", &digest));
    match page_news(&mut h) {
        AgentPageEvent::Removed { agent } => assert_eq!(agent, "lint"),
        other => unreachable!("{other:?}"),
    }
    let rig = h.stop();
    assert!(settings(&rig).saved_agents.is_empty());
    assert!(
        rig.backend
            .inner
            .installed_blueprints()
            .iter()
            .all(|b| b.name != "lint" && b.name != "tidy-shared")
    );
    let ledger = rig.store.inner.load_decisions().unwrap();
    assert!(ledger.iter().any(|d| d.summary.contains("from Leviath")));
}

#[test]
fn only_what_the_user_saved_is_removed_and_a_refusal_says_why() {
    let (rig, _, digest) = rig();
    let mut recorded = saved_here(&rig, "lint", "tidy", &digest);
    recorded.saved_agents.insert(
        "ghost".to_string(),
        SavedAgent {
            digest: "g".to_string(),
            project: "/elsewhere".to_string(),
            agent: "ghost".to_string(),
        },
    );
    let rig = rig.settings(recorded);
    rig.backend
        .inner
        .on_remove_blueprint(Err(BackendError::Rejected("changed".to_string())))
        .on_remove_blueprint(Err(BackendError::NotFound("ghost".to_string())));
    let mut h = rig.start();
    h.send(uninstall("coder", "polywright-coder", "d"));
    assert_eq!(refused(&mut h), NOT_SAVED);
    h.send(uninstall("lint", "lint", &digest));
    assert!(refused(&mut h).contains("couldn't remove"));
    // One Leviath no longer has is gone already.
    h.send(uninstall("ghost", "ghost", "g"));
    assert!(matches!(page_news(&mut h), AgentPageEvent::Removed { .. }));
    let rig = h.stop();
    assert!(!settings(&rig).saved_agents.contains_key("ghost"));
    assert!(settings(&rig).saved_agents.contains_key("lint"));
}

#[test]
fn a_project_agent_s_page_shows_the_copy_it_was_saved_as() {
    let (rig, _, digest) = rig();
    let mut recorded = saved_here(&rig, "lint", "tidy", &digest);
    recorded.saved_agents.insert(
        "gone".to_string(),
        SavedAgent {
            digest: "g".to_string(),
            project: "/elsewhere".to_string(),
            agent: "tidy".to_string(),
        },
    );
    let unit = rig.settings(recorded).unit();
    let listed = unit.service.leviath_agents();
    let saved = unit.service.saved_as("tidy", &listed).unwrap();
    assert_eq!((saved.name.as_str(), saved.saved), ("lint", true));
    assert!(unit.service.saved_as("other", &listed).is_none());
}

#[test]
fn an_installed_agent_takes_only_the_inputs_it_declares() {
    let (rig, _, _) = rig();
    let unit = rig.unit();
    let service = &unit.service;
    let problem = |args: DispatchArgs| service.inputs_problem(&args);
    assert_eq!(problem(args("lint", &[("topic", "naming")])), None);
    assert!(
        problem(args("tidy", &[("topic", "x")]))
            .unwrap()
            .contains("Only an agent installed in Leviath")
    );
    assert_eq!(problem(args("tidy", &[])), None);
    assert!(
        problem(args("lint", &[("task", "x"), ("topic", "y")]))
            .unwrap()
            .contains("Put the work in task")
    );
    assert!(
        problem(args("lint", &[("colour", "x"), ("topic", "y")]))
            .unwrap()
            .contains("no input named \"colour\". It takes: task, project, topic, strict.")
    );
    assert!(
        problem(args("lint", &[]))
            .unwrap()
            .contains("needs its topic input given in inputs")
    );
    let mut with_items = args("lint", &[("topic", "y")]);
    with_items.items = vec!["shot/opening".to_string()];
    assert!(problem(with_items).unwrap().contains("not items"));
    assert!(service.knows_agent("lint") && service.knows_agent("tidy"));
    assert!(!service.knows_agent("polywright-coder"));
    let known = service.known_agents();
    assert!(
        known.ends_with(&["tidy".to_string(), "lint".to_string()]),
        "{known:?}"
    );
}

#[test]
fn a_brief_an_installed_agent_requires_must_be_in_the_task() {
    let (rig, _, _) = rig();
    let graph = json!({ "inputs": [
        { "name": "task", "required": true },
        { "name": "constraints", "required": true },
        { "name": "acceptance", "required": true },
    ] });
    rig.backend
        .inner
        .seed_blueprint("brief", &manifest("brief", &graph));
    let unit = rig.unit();
    let mut bare = args("brief", &[]);
    assert_eq!(unit.service.inputs_problem(&bare), None);
    bare.constraints.clear();
    bare.acceptance.clear();
    assert!(
        unit.service
            .inputs_problem(&bare)
            .unwrap()
            .contains("needs its constraints, acceptance inputs")
    );
}

#[test]
fn an_installed_agent_is_dispatched_by_name_with_its_inputs_as_installed() {
    let mut dispatched = dispatch_args("lint");
    dispatched["inputs"] = json!({ "topic": "naming" });
    let steps = vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatched)]),
        reply("Started it."),
    ];
    let (mut rig, _, digest) = rig_with(steps);
    // The Project Agent's own dispatching tools, with their schemas.
    let real = polywright_agents::catalog().project_agent.tools;
    for spec in rig.catalog.project_agent.tools.iter_mut() {
        if let Some(own) = real.iter().find(|own| {
            own.name == spec.name
                && [DISPATCH_SPECIALIST, FOLLOW_UP_TASK].contains(&own.name.as_str())
        }) {
            *spec = own.clone();
        }
    }
    let mut h = rig.start();
    // Listed once, the turn knows it without asking Leviath, and its
    // tools may name it.
    h.send(Command::LoadAgents);
    agents(&mut h);
    let conversation = h.open();
    h.say(&conversation, "Lint it");
    let task = h.task_started();
    let turn = &h.requests(1)[0];
    for tool in [DISPATCH_SPECIALIST, FOLLOW_UP_TASK] {
        let spec = turn.tools.iter().find(|t| t.name == tool).unwrap();
        let named = spec.parameters["properties"]["specialist"]["enum"]
            .as_array()
            .unwrap();
        assert!(named.contains(&json!("lint")), "{tool}: {named:?}");
        assert!(
            spec.parameters["properties"]["inputs"].is_object(),
            "{tool}"
        );
    }
    let region = turn
        .context
        .iter()
        .find(|r| r.name == "specialists")
        .unwrap();
    let listed = format!("{region:?}");
    assert!(
        listed.contains("topic (required: What to lint for.)"),
        "{listed}"
    );
    assert!(
        !listed.contains("strict"),
        "a bool input isn't offered: {listed}"
    );
    let request = h.rig.backend.started_task(&task);
    assert_eq!(
        request.blueprint,
        Some(BlueprintRef {
            name: "lint".to_string(),
            digest: digest.clone()
        })
    );
    let names: Vec<&str> = request.context.iter().map(|(n, _)| n.as_str()).collect();
    assert!(
        names.contains(&"topic") && names.contains(&"project"),
        "{names:?}"
    );
    assert!(!names.contains(&"request"), "{names:?}");
    assert!(request.constraints.is_empty() && request.acceptance.is_empty());
    assert!(
        request
            .graph
            .get(crate::leviath_agents::dispatch::INSTALLED_KEY)
            .is_none()
    );
    let record = h.next(
        "how it runs",
        &|e| matches!(e, Event::TaskUpdated(record) if record.runs_as.is_some()),
    );
    let Event::TaskUpdated(record) = record else {
        unreachable!()
    };
    assert_eq!(
        record.runs_as.as_deref(),
        Some(blueprints::by_name_words("lint", &digest).as_str())
    );
    h.stop();
}

#[test]
fn an_installed_agent_leviath_refuses_to_start_fails_and_never_goes_inline() {
    let (rig, _, _) = rig();
    let unit = rig.unit();
    let request = polywright_backend::TaskRequest {
        inputs: Vec::new(),
        task: polywright_core::TaskId::generate(),
        specialist: "lint".to_string(),
        title: "Lint".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        workdir: unit.rig.project.root.clone(),
        graph: lint_graph(),
        context: Vec::new(),
        metadata: Default::default(),
        unattended: false,
        run_without_asking: false,
        allow: Vec::new(),
        attachments: Vec::new(),
        blueprint: Some(BlueprintRef {
            name: "lint".to_string(),
            digest: "d".to_string(),
        }),
    };
    let error = BackendError::Blueprint("gone".to_string());
    assert!(
        unit.service
            .inline_instead(&request.task, &request, &error)
            .is_none()
    );
    // One gone since it was dispatched is no longer known, and its start
    // says so.
    unit.rig.backend.inner.on_installed_agents(Ok(Vec::new()));
    assert!(!unit.service.knows_agent("lint"));
    let conversation = polywright_core::ConversationId::generate();
    let started = unit.service.begin_installed(
        &conversation,
        "d",
        args("lint", &[]),
        crate::tasks::After::Report,
    );
    assert!(started.unwrap_err().contains("any more"));
}
