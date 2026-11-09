//! Installed agents, held to what PolyWright can actually do: text inputs
//! only, no names it sends itself, no arguments an installed agent takes
//! no part of, follow-ups that carry their inputs, removal only of the
//! revision PolyWright saved, a saved copy repaired as a launch repairs it
//! (or refused), and Leviath read once per command and never waited on by
//! a turn.

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{DispatchArgs, FollowUpTaskArgs};
use polywright_core::agent_page::{AgentPageCommand, AgentPageEvent};
use polywright_core::blueprints;
use polywright_core::kind::{KindId, KindRef};
use polywright_core::saved_agents::SavedAgent;
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::store::StateStore;
use polywright_core::{Command, Event};
use serde_json::{Value, json};

use super::blueprints::ready;
use super::routing::mine;
use super::support::*;
use crate::leviath_agents::listing::Installed;
use crate::leviath_agents::save::NOT_SAVED;
use polywright_testkit::wait_until;

fn lint_graph() -> Value {
    json!({
        "stages": [{ "name": "look", "tools": ["read_file"] }],
        "inputs": [
            { "name": "task", "required": true },
            { "name": "topic", "required": true },
            { "name": "strict", "type": { "kind": "bool" } },
        ],
    })
}

/// A rig on a backend that keeps blueprints, with the project agent
/// `tidy` and `lint` installed; `lint`'s digest.
fn rig() -> (Rig, String) {
    let rig = Rig::with(Vec::new(), Vec::new(), ready());
    rig.backend.inner.keep_blueprints();
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), true))
        .unwrap();
    let manifest = blueprints::saved_manifest("lint", "1", "Lints.", &lint_graph()).unwrap();
    let lint = rig.backend.inner.seed_blueprint("lint", &manifest);
    (rig, lint.digest)
}

fn args(specialist: &str, inputs: &[(&str, &str)]) -> DispatchArgs {
    let mut args: DispatchArgs = serde_json::from_value(dispatch_args(specialist)).unwrap();
    args.inputs = inputs
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    args
}

fn reads(rig: &Rig) -> usize {
    let calls = rig.backend.calls().into_iter();
    calls
        .filter(|call| matches!(call, FakeBackendCall::InstalledAgents))
        .count()
}

fn settings_saving(rig: &Rig, digest: &str) -> UserSettings {
    let mut settings = UserSettings::default();
    settings.saved_agents.insert(
        "lint".to_string(),
        SavedAgent {
            digest: digest.to_string(),
            project: rig.project.root.display().to_string(),
            agent: "tidy".to_string(),
        },
    );
    settings
}

fn page_news(h: &mut Harness) -> AgentPageEvent {
    match h.next("the page", &|e| matches!(e, Event::AgentPage(_))) {
        Event::AgentPage(event) => event,
        other => unreachable!("{other:?}"),
    }
}

fn refused(h: &mut Harness) -> String {
    match page_news(h) {
        AgentPageEvent::Refused { problems, .. } => problems.join(" "),
        other => unreachable!("{other:?}"),
    }
}

fn install(agent: &str, name: &str) -> Command {
    Command::AgentPage(AgentPageCommand::Install {
        agent: agent.to_string(),
        name: name.to_string(),
        replace: None,
    })
}

/// The manifest the last install sent.
fn installed_manifest(rig: &Rig) -> Value {
    let manifest = rig
        .backend
        .calls()
        .into_iter()
        .rev()
        .find_map(|call| match call {
            FakeBackendCall::InstallBlueprint { manifest, .. } => Some(manifest),
            _ => None,
        })
        .expect("installed");
    blueprints::read_manifest(&manifest).unwrap().1
}

#[test]
fn a_typed_input_is_refused_before_it_reaches_leviath() {
    let (rig, _) = rig();
    let graph = json!({ "inputs": [
        { "name": "task" },
        { "name": "depth", "required": true, "type": { "kind": "int" } },
    ] });
    let manifest = blueprints::saved_manifest("deep", "1", "Deep.", &graph).unwrap();
    rig.backend.inner.seed_blueprint("deep", &manifest);
    let bare = blueprints::saved_manifest("bare", "1", "Bare.", &json!({})).unwrap();
    rig.backend.inner.seed_blueprint("bare", &bare);
    let unit = rig.unit();
    let problem = |args: DispatchArgs| unit.service.inputs_problem(&args).unwrap();
    let typed = problem(args("lint", &[("topic", "x"), ("strict", "true")]));
    assert!(typed.contains("strict input takes bool values"), "{typed}");
    assert!(problem(args("deep", &[])).contains("can't start \"deep\""));
    assert!(problem(args("bare", &[])).contains("declares no inputs"));
}

#[test]
fn inputs_never_name_what_polywright_sends_itself() {
    let (rig, _) = rig();
    let unit = rig.unit();
    for name in ["project", "request", "constraints", "acceptance", "task"] {
        let given = args("lint", &[(name, "x"), ("topic", "y")]);
        let problem = unit.service.inputs_problem(&given).unwrap();
        assert!(
            problem.contains(&format!("Don't name \"{name}\"")),
            "{problem}"
        );
    }
}

#[test]
fn every_argument_an_installed_agent_takes_no_part_of_is_refused() {
    let (rig, _) = rig();
    let unit = rig.unit();
    let mut given = args("lint", &[("topic", "y")]);
    given.live_view = true;
    given.count = Some(2);
    given.missing = true;
    given.focus = Some("the menu".to_string());
    given.ambiguous = true;
    let problem = unit.service.inputs_problem(&given).unwrap();
    assert!(
        problem.contains("not live_view, count, missing, focus, ambiguous"),
        "{problem}"
    );
}

#[test]
fn a_follow_up_carries_its_inputs_and_takes_none_of_the_rest() {
    let (rig, _) = rig();
    let earlier: polywright_core::task::TaskRecord = serde_json::from_value(json!({
        "id": "task_lint",
        "specialist": "lint",
        "title": "Lint it",
        "instructions": "Lint it",
        "workdir": "/p",
        "created_at": "2026-11-09T09:00:00Z",
        "status": { "state": "succeeded" },
        "disposition": "pending",
        "ambiguous": true,
        "inputs": { "topic": "naming", "strict": "no" },
        "landing": { "files": [], "items": {
            "agent": "lint", "produces": [], "from": [{ "kind": "shot", "id": "opening" }],
            "target": { "kind": "shot", "id": "opening" } } },
    }))
    .unwrap();
    rig.store.inner.save_task(&earlier).unwrap();
    let unit = rig.unit();
    let follow = FollowUpTaskArgs {
        from: "task_lint".to_string(),
        specialist: None,
        title: "Again".to_string(),
        task: "Lint it again".to_string(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        live_view: false,
        new_panels: Vec::new(),
        inputs: [("topic".to_string(), "spacing".to_string())].into(),
    };
    let conversation = unit
        .service
        .new_conversation(polywright_core::conversation::ConversationKind::ProjectAgent);
    // The earlier task's bool input is carried too, and refused for it.
    let refused = unit
        .service
        .follow_up(&conversation, "f", follow.clone())
        .unwrap_err();
    assert!(refused.contains("strict input takes bool"), "{refused}");
    let mut fixed = earlier.clone();
    fixed.inputs.remove("strict");
    unit.rig.store.inner.save_task(&fixed).unwrap();
    unit.service.follow_up(&conversation, "g", follow).unwrap();
    let started = &unit.rig.backend.wait_started(1)[0];
    let topic = started.context.iter().find(|(name, _)| name == "topic");
    assert_eq!(topic.map(|(_, v)| v.as_str()), Some("spacing"));
    assert!(started.attachments.is_empty());
    let record = unit.rig.store.inner.load_tasks().unwrap();
    let again = record.iter().find(|r| r.title == "Again").unwrap();
    assert_eq!(again.inputs["topic"], "spacing");
    assert!(!again.ambiguous);
}

#[test]
fn only_the_revision_polywright_saved_counts_as_saved_and_a_stale_record_goes() {
    let (rig, digest) = rig();
    let stale = settings_saving(&rig, "an-older-one");
    let rig = rig.settings(stale);
    let mut h = rig.start();
    h.send(Command::LoadAgents);
    let list = match h.next("the agents", &|e| matches!(e, Event::Agents(_))) {
        Event::Agents(list) => list,
        other => unreachable!("{other:?}"),
    };
    let lint = list.iter().find(|a| a.id == "lint").unwrap();
    assert!(!lint.installed.as_ref().unwrap().saved);
    // Removing it is refused, and the stale record dropped.
    h.send(Command::AgentPage(AgentPageCommand::Uninstall {
        agent: "lint".to_string(),
        name: "lint".to_string(),
        digest: digest.clone(),
    }));
    assert_eq!(refused(&mut h), NOT_SAVED);
    let rig = h.stop();
    assert!(rig.settings.inner.load().unwrap().saved_agents.is_empty());
    // And a name taken by another revision than the one saved asks as
    // someone else's, dropping its record.
    let stale = settings_saving(&rig, "an-older-one");
    let rig = rig.settings(stale);
    let mut h = rig.start();
    h.send(install("tidy", "lint"));
    match page_news(&mut h) {
        AgentPageEvent::NameTaken { taken, .. } => assert!(!taken.saved),
        other => unreachable!("{other:?}"),
    }
    let rig = h.stop();
    assert!(rig.settings.inner.load().unwrap().saved_agents.is_empty());
}

#[test]
fn a_saved_copy_is_repaired_as_a_launch_repairs_it() {
    let (rig, _) = rig();
    // A media stage, which a launch briefs.
    let region = |name: &str| json!({"name": name, "kind": "pinned"});
    let mut music = mine("music", Vec::new(), true);
    music.graph = json!({
        "layout": {"regions": [region("task"), region("brief"),
            {"name": "clip", "kind": "pinned", "accepts": ["audio/*"]}]},
        "inputs": [{"name": "task", "binds": [{"region": "task"}]}],
        "edges": [
            {"name": "done", "from": "plan", "to": "render",
             "gate": {"require_regions": ["brief"], "message": "m"}},
            {"name": "failed", "from": "plan", "to": "render", "when": "error"},
        ],
        "stages": [
            {"name": "plan", "tools": ["context_write"]},
            {"name": "render", "mode": "output", "tools": ["submit_output"],
             "require_output": true, "allow_complete": true,
             "output_routing": {"audio/*": "clip"}},
        ],
        "entry": "plan",
    });
    rig.store.inner.save_specialist(&music).unwrap();
    let mut h = rig.start();
    h.send(install("music", "music"));
    let news = page_news(&mut h);
    assert!(matches!(news, AgentPageEvent::Loaded(_)), "{news:?}");
    let graph = installed_manifest(&h.rig);
    assert_eq!(graph["stages"][1]["prompt_regions"], json!(["brief"]));
    let edges: Vec<&str> = graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|edge| edge["name"].as_str())
        .collect();
    assert!(!edges.contains(&"failed"), "{edges:?}");
    // Regions it never declared, for what PolyWright sends: declared now.
    h.send(install("tidy", "tidy"));
    assert!(matches!(page_news(&mut h), AgentPageEvent::Loaded(_)));
    let graph = installed_manifest(&h.rig);
    let regions: Vec<&str> = graph["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|region| region["name"].as_str())
        .collect();
    let inputs = polywright_core::graph_inputs::names(&graph);
    for given in ["autonomy", "focus", "project", "request"] {
        assert!(regions.contains(&given), "{given} in {regions:?}");
        assert!(inputs.contains(given), "{given} in {inputs:?}");
    }
    h.stop();
}

#[test]
fn an_agent_bound_to_the_project_or_with_a_broken_workflow_is_not_saved() {
    let (rig, _) = rig();
    let kind = |id: &str| KindRef {
        kind: KindId::new(id).unwrap(),
        slot: None,
    };
    let mut artist = mine("artist", Vec::new(), true);
    artist.consumes = vec![kind("shot"), kind("shot")];
    artist.produces = vec![kind("sprite")];
    rig.store.inner.save_specialist(&artist).unwrap();
    let mut broken = mine("broken", Vec::new(), true);
    broken.graph["stages"] = json!([{ "name": "only", "mode": "output" }]);
    rig.store.inner.save_specialist(&broken).unwrap();
    let mut h = rig.start();
    h.send(install("artist", "artist"));
    let why = refused(&mut h);
    assert!(why.contains("this project's shot, sprite items"), "{why}");
    h.send(install("broken", "broken"));
    let why = refused(&mut h);
    assert!(why.contains("output workflow is invalid"), "{why}");
    h.stop();
}

#[test]
fn a_page_reads_leviath_once_and_a_turn_never_waits_on_it() {
    let (rig, _) = rig();
    let mut h = rig.start();
    h.send(Command::AgentPage(AgentPageCommand::Load(
        "tidy".to_string(),
    )));
    assert!(matches!(page_news(&mut h), AgentPageEvent::Loaded(_)));
    assert_eq!(reads(&h.rig), 1);
    let rig = h.stop();
    // A turn takes the last list, and asks for a fresh one in the
    // background when it is old; Leviath slow, it doesn't wait.
    rig.backend.fail.set("gate_installed");
    let unit = rig.unit();
    unit.rig.backend.probes.add_permits(1);
    assert_eq!(unit.service.leviath_agents()[0].name, "lint");
    let before = reads(&unit.rig);
    unit.service.forget_leviath();
    assert_eq!(listed(&unit), ["lint"]);
    assert_eq!(listed(&unit), ["lint"], "one read at a time");
    unit.rig.backend.probes.add_permits(1);
    wait_until("the background read", &mut || {
        !lock(&unit).refreshing && lock(&unit).read_at.is_some()
    });
    assert_eq!(reads(&unit.rig), before + 1);
}

/// The names of the agents a turn of `unit` is told are installed.
fn listed(unit: &Unit) -> Vec<String> {
    let Installed::Listed(agents) = unit.service.turn_leviath_agents() else {
        panic!("not listed");
    };
    agents.into_iter().map(|agent| agent.name).collect()
}

/// `unit`'s last list of what Leviath has installed, locked.
fn lock(unit: &Unit) -> std::sync::MutexGuard<'_, crate::leviath_agents::listing::Known> {
    unit.service.leviath_listing.known.lock().unwrap()
}

#[test]
fn a_turn_s_background_read_that_fails_keeps_the_last_list() {
    let (rig, _) = rig();
    rig.backend
        .inner
        .on_installed_agents(Err(polywright_backend::BackendError::Unavailable(
            "down".to_string(),
        )));
    let unit = rig.unit();
    // The first read failed: what is installed couldn't be read, which is
    // never "still reading".
    assert_eq!(unit.service.turn_leviath_agents(), Installed::Unreadable);
    wait_until("the background read to give up", &mut || {
        !lock(&unit).refreshing
    });
    {
        let known = lock(&unit);
        assert!(known.agents.is_empty() && known.read_at.is_none() && !known.loaded);
    }
    // A later turn reads again, in the background; once it reads, it lists.
    unit.rig.backend.inner.on_installed_agents(Ok(Vec::new()));
    wait_until("a read after the failure", &mut || {
        unit.service.turn_leviath_agents() == Installed::Listed(Vec::new())
    });
    // A command's read that fails says so too, and keeps the list.
    unit.rig
        .backend
        .inner
        .on_installed_agents(Err(polywright_backend::BackendError::Unavailable(
            "down".to_string(),
        )));
    for _ in 0..2 {
        unit.service.forget_leviath();
        assert!(unit.service.leviath_agents().is_empty());
    }
    assert!(lock(&unit).failed && lock(&unit).loaded);
}

#[test]
fn the_first_read_starts_when_the_session_opens_and_the_first_turn_waits_for_it() {
    // Live run C's first turn was told of no installed agent, and said
    // none existed.
    let (rig, _) = rig();
    let unit = rig.unit();
    unit.service.first_leviath_read();
    unit.service.first_leviath_read();
    assert_eq!(listed(&unit), ["lint"]);
    assert_eq!(reads(&unit.rig), 1, "one read");
    // Read once, the session opening again reads nothing more.
    unit.service.first_leviath_read();
    assert_eq!(reads(&unit.rig), 1);
}

#[test]
fn a_first_turn_with_leviath_slow_waits_briefly_then_says_not_loaded_yet() {
    let (rig, _) = rig();
    rig.backend.fail.set("gate_installed");
    let unit = rig.unit();
    unit.service.first_leviath_read();
    let started = std::time::Instant::now();
    assert_eq!(unit.service.turn_leviath_agents(), Installed::NotLoaded);
    let waited = started.elapsed();
    assert!(
        waited >= crate::leviath_agents::listing::FIRST_WAIT,
        "{waited:?}"
    );
    // The next turn never waits.
    let started = std::time::Instant::now();
    assert_eq!(unit.service.turn_leviath_agents(), Installed::NotLoaded);
    assert!(started.elapsed() < crate::leviath_agents::listing::FIRST_WAIT);
    unit.rig.backend.probes.add_permits(1);
    wait_until("the first read", &mut || {
        matches!(unit.service.turn_leviath_agents(), Installed::Listed(_))
    });
}

#[test]
fn a_backend_that_keeps_no_blueprints_says_nothing_of_installed_agents() {
    let rig = Rig::with(Vec::new(), Vec::new(), ready());
    let unit = rig.unit();
    // Before the setup's probe, whether it keeps any isn't known: not
    // loaded yet, never none.
    assert_eq!(unit.service.turn_leviath_agents(), Installed::NotLoaded);
    unit.service.probe_backend();
    unit.service.first_leviath_read();
    assert_eq!(
        unit.service.turn_leviath_agents(),
        Installed::Listed(Vec::new())
    );
    assert_eq!(reads(&unit.rig), 0);
}

#[test]
fn opening_the_session_reads_what_leviath_has_installed() {
    let (rig, _) = rig();
    let h = rig.start();
    h.send(Command::LoadSetup);
    wait_until("the first read", &mut || reads(&h.rig) == 1);
    h.stop();
}
