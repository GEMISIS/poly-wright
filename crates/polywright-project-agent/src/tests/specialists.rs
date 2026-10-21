//! The agent creator end to end: create_specialist, the design's checks and
//! routing, the proposal and the user's answer, and the Agents list.

use polywright_backend::BackendError;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{CREATE_SPECIALIST, DISPATCH_SPECIALIST};
use polywright_core::capability::CapabilityStatus;
use polywright_core::conversation::MessageContent;
use polywright_core::decision::{AutonomyLevel, DecisionStatus};
use polywright_core::settings::UserSettings;
use polywright_core::setup::BackendStatus;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, SpecialistProposalId, Subject};
use polywright_testkit::wait_until;
use serde_json::json;

use super::routing::*;
use super::support::*;
use crate::specialists::{BUILT_IN, CANNOT_RUN, NO_PROPOSAL, NOT_READ_ONLY};
use crate::turn::STOPPED;

fn guide_me() -> UserSettings {
    UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    }
}

/// A rig whose Project Agent calls create_specialist with `args`, then
/// says "Done.".
fn create(args: serde_json::Value) -> Rig {
    Rig::new(vec![
        calls(vec![call("c", CREATE_SPECIALIST, args)]),
        reply("Done."),
    ])
}

/// Start `rig`, ask for a specialist, and finish the agent creator's task
/// with `answer_text`.
fn designed(rig: Rig, answer_text: &str) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Check my meshes");
    let task = h.task_started();
    answer(&h, &task, TaskStatus::Succeeded, answer_text);
    h
}

/// The create_specialist call's result.
fn result(h: &mut Harness) -> (String, bool) {
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Done.".to_string(),
        }
    });
    result_of(&h.requests(2)[1], "c")
}

/// Wait for the next proposal.
fn proposed(h: &mut Harness) -> (SpecialistProposalId, ProjectSpecialist, Vec<String>) {
    match h.next("a proposal", &|e| {
        matches!(e, Event::SpecialistProposed { .. })
    }) {
        Event::SpecialistProposed {
            proposal,
            specialist,
            issues,
        } => (proposal, specialist, issues),
        other => unreachable!("{other:?}"),
    }
}

fn agents(h: &mut Harness) -> Vec<polywright_core::specialist::AgentSummary> {
    match h.next("the agents", &|e| matches!(e, Event::Agents(_))) {
        Event::Agents(list) => list,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn a_read_only_design_is_saved_as_an_assumption_under_balanced() {
    let mut h = designed(
        create(creating(true, vec![])),
        &draft("mesh-checker", true, &["read_file"]),
    );
    let request = &h.rig.backend.started()[0];
    assert_eq!(request.specialist, "agent-creator");
    assert!(!request.unattended);
    assert_eq!(request.graph, catalog().agent_creator.graph);
    assert!(
        request
            .instructions
            .starts_with("Design a specialist for this purpose:\nCheck the game's meshes"),
        "{}",
        request.instructions
    );
    let names: Vec<&str> = request
        .context
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["project", "request", "kinds", "models", "autonomy"]);
    h.message("the assumption", &|c| {
        matches!(c, MessageContent::Assumption { text, .. } if text == "Save the read-only specialist \"Mesh checker\" for this project")
    });
    let list = agents(&mut h);
    assert_eq!(list.len(), 4);
    assert_eq!(
        (list[3].id.as_str(), list[3].built_in),
        ("mesh-checker", false)
    );
    let (text, is_error) = result(&mut h);
    assert!(!is_error);
    assert!(text.starts_with("Saved it as an assumption, since it only reads: the specialist \"Mesh checker\" is saved"), "{text}");
    assert!(
        text.contains("dispatch_specialist and the id \"mesh-checker\""),
        "{text}"
    );
    assert!(
        text.ends_with("the user's own provider order picks its models."),
        "{text}"
    );
    let saved = h.rig.store.inner.load_specialists().unwrap();
    assert_eq!(saved.len(), 1);
    // The shell the design tried to allow asks, both checked and saved.
    assert_eq!(saved[0].graph["tool_permissions"]["shell"], "ask");
    let checked = h.rig.backend.calls().into_iter().find_map(|c| match c {
        FakeBackendCall::ValidateGraph(graph) => Some(graph),
        _ => None,
    });
    assert_eq!(checked, Some(saved[0].graph.clone()));
    h.stop();
}

#[test]
fn a_design_that_changes_files_is_proposed_routed_and_accepted() {
    let rig = create(creating(false, vec![obj_json()]));
    rig.backend.inner.on_models(Ok(vec![mesh_model(true)]));
    let mut h = designed(
        rig,
        &draft("mesh-fixer", false, &["read_file", "write_file"]),
    );
    let (proposal, specialist, issues) = proposed(&mut h);
    assert_eq!(issues, Vec::<String>::new());
    assert!(!specialist.read_only);
    assert_eq!(specialist.needs, vec![obj()]);
    assert_eq!(specialist.route, Some(mesh_route()));
    assert_eq!(
        specialist.graph["stages"][0]["model"]["models"][0],
        json!({"provider": "acme", "model": "mesh-1"})
    );
    // Nothing is saved before the user answers.
    h.sync();
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.send(Command::AcceptSpecialist(proposal.clone()));
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(decision.summary, "Add the specialist \"Mesh checker\"");
    assert_eq!(decision.status, DecisionStatus::Accepted);
    let list = agents(&mut h);
    assert_eq!(list[3].route, Some(mesh_route()));
    let (text, is_error) = result(&mut h);
    assert!(!is_error);
    assert!(text.starts_with("The user accepted it: "), "{text}");
    assert!(
        text.ends_with("Its stages try acme/mesh-1 first, which handles its content."),
        "{text}"
    );
    assert_eq!(
        h.rig.store.inner.load_specialists().unwrap()[0].id,
        "mesh-fixer"
    );
    h.send(Command::AcceptSpecialist(proposal.clone()));
    assert_eq!(
        h.refused(&Subject::Specialist(proposal.clone())),
        NO_PROPOSAL
    );
    h.send(Command::DeclineSpecialist(proposal.clone()));
    assert_eq!(h.refused(&Subject::Specialist(proposal)), NO_PROPOSAL);
    h.stop();
}

#[test]
fn guide_me_proposes_even_a_read_only_design_and_a_decline_says_so() {
    let rig = create(creating(true, vec![obj_json()])).settings(guide_me());
    let mut h = designed(rig, &draft("mesh-checker", true, &["read_file"]));
    let (proposal, specialist, _) = proposed(&mut h);
    assert!(specialist.read_only);
    assert_eq!(specialist.route, None, "no model reads meshes yet");
    h.send(Command::DeclineSpecialist(proposal));
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(decision.status, DecisionStatus::Rejected);
    let (text, is_error) = result(&mut h);
    assert!(!is_error);
    assert_eq!(
        text,
        "The user declined the specialist \"Mesh checker\", so it was not saved. Don't dispatch \
         it; ask what they want instead."
    );
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.stop();
}

#[test]
fn a_design_with_problems_is_shown_but_cannot_be_accepted() {
    let rig = create(creating(true, vec![]));
    rig.backend
        .inner
        .on_validate_graph(Ok(vec!["stages.0: no usable provider".to_string()]));
    let mut h = designed(rig, &draft("mesh-checker", false, &["shell"]));
    let (proposal, _, issues) = proposed(&mut h);
    assert_eq!(
        issues,
        vec![
            "stages.0: no usable provider".to_string(),
            NOT_READ_ONLY.to_string()
        ]
    );
    h.send(Command::AcceptSpecialist(proposal.clone()));
    assert_eq!(
        h.refused(&Subject::Specialist(proposal.clone())),
        CANNOT_RUN
    );
    h.send(Command::DeclineSpecialist(proposal));
    let (text, _) = result(&mut h);
    assert!(
        text.ends_with(&format!(
            "The task runner found problems with its design: stages.0: no usable provider; {NOT_READ_ONLY}"
        )),
        "{text}"
    );
    h.stop();
}

/// A design whose working stage runs on `models`, with `reason` for it.
fn on_models(models: serde_json::Value, reason: &str) -> String {
    let mut design: serde_json::Value =
        serde_json::from_str(&draft("mesh-checker", true, &["read_file"])).unwrap();
    design["graph"]["stages"][0]["model"] = json!({"models": models});
    design["model_reason"] = json!(reason);
    design.to_string()
}

#[test]
fn a_created_specialist_runs_on_muse_unless_it_says_why_not() {
    // Another vendor's model, with no reason: shown with the problem, and
    // it can only be declined.
    let models = json!([{"model": "muse-spark-1.3"}, {"model": "gpt-5.5"}]);
    let mut h = designed(create(creating(true, vec![])), &on_models(models, ""));
    let (proposal, specialist, issues) = proposed(&mut h);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(
        issues[0].starts_with("Its stage \"inspect\" names gpt-5.5, not Meta's Muse Spark"),
        "{issues:?}"
    );
    assert_eq!(specialist.model_reason, "");
    // Leviath is never asked to put the user's own model behind Muse.
    for stage in specialist.graph["stages"].as_array().unwrap() {
        assert_eq!(stage["model"]["allow_user_default"], false);
    }
    h.send(Command::AcceptSpecialist(proposal.clone()));
    assert_eq!(h.refused(&Subject::Specialist(proposal)), CANNOT_RUN);
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.stop();

    // The user asked for it: the reason travels with the saved specialist.
    let reason = "The user asked for GPT-5.5 for its long context.";
    let models = json!([{"model": "gpt-5.5"}]);
    let mut h = designed(create(creating(true, vec![])), &on_models(models, reason));
    let (text, is_error) = result(&mut h);
    assert!(!is_error, "{text}");
    let saved = h.rig.store.inner.load_specialists().unwrap();
    assert_eq!(saved[0].model_reason, reason);
    assert_eq!(
        saved[0].graph["stages"][0]["model"]["allow_user_default"],
        false
    );
    h.stop();
}

#[test]
fn a_proposal_that_cannot_be_saved_stays_open() {
    let rig = create(creating(false, vec![])).settings(guide_me());
    rig.store.fail.set("save_specialist");
    let mut h = designed(rig, &draft("mesh-checker", false, &["write_file"]));
    let (proposal, _, _) = proposed(&mut h);
    h.send(Command::AcceptSpecialist(proposal.clone()));
    let message = h.refused(&Subject::Specialist(proposal.clone()));
    assert!(
        message.starts_with("Couldn't save the specialist: "),
        "{message}"
    );
    h.rig.store.fail.clear("save_specialist");
    h.send(Command::AcceptSpecialist(proposal));
    let (text, _) = result(&mut h);
    assert!(text.starts_with("The user accepted it"), "{text}");
    h.stop();
}

#[test]
fn an_assumed_design_that_cannot_be_saved_is_an_error() {
    let rig = create(creating(true, vec![]));
    rig.store.fail.set("save_specialist");
    let mut h = designed(rig, &draft("mesh-checker", true, &["read_file"]));
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert!(
        text.starts_with("Could not save the new specialist: "),
        "{text}"
    );
    h.stop();
}

#[test]
fn routing_says_when_no_model_can_handle_the_content_or_the_catalog_is_unreadable() {
    let mut h = designed(
        create(creating(true, vec![obj_json()])),
        &draft("mesh-checker", true, &["read_file"]),
    );
    let (text, _) = result(&mut h);
    assert!(
        text.ends_with(
            "Nothing PolyWright knows of can read model/obj (it reads the meshes). PolyWright is \
             asking the user whether its provider scout may search the web for a model that can. \
             The user is asked to connect one when it is dispatched."
        ),
        "{text}"
    );
    h.stop();
    let rig = create(creating(true, vec![obj_json()]));
    rig.backend
        .inner
        .on_models(Err(BackendError::Transport("reset".to_string())));
    let mut h = designed(rig, &draft("mesh-checker", true, &["read_file"]));
    let (text, _) = result(&mut h);
    assert!(
        text.ends_with("Could not read which models the task runner can use (could not reach the backend: reset)."),
        "{text}"
    );
    h.stop();
}

#[test]
fn a_design_that_cannot_be_used_goes_back_as_an_error() {
    let ids = ["c1", "c2", "c3", "c4", "c5", "c6"];
    let mut steps: Vec<Step> = ids
        .iter()
        .map(|id| calls(vec![call(id, CREATE_SPECIALIST, creating(true, vec![]))]))
        .collect();
    steps.push(reply("Done."));
    let mut h = Rig::new(steps).start();
    let conversation = h.open();
    h.say(&conversation, "Check my meshes");
    let long = "m".repeat(41);
    let answers: [(TaskStatus, String); 5] = [
        (
            TaskStatus::Failed {
                message: "out of turns".to_string(),
            },
            String::new(),
        ),
        (
            TaskStatus::Succeeded,
            "Here is a nice specialist.".to_string(),
        ),
        (TaskStatus::Succeeded, draft("Mesh Checker!", true, &[])),
        (TaskStatus::Succeeded, draft(&long, true, &[])),
        (TaskStatus::Succeeded, draft("coder", true, &[])),
    ];
    for (status, text) in answers {
        let task = h.task_started();
        answer(&h, &task, status, &text);
    }
    let task = h.task_started();
    h.rig
        .backend
        .inner
        .on_validate_graph(Err(BackendError::Unavailable("lev".to_string())));
    answer(
        &h,
        &task,
        TaskStatus::Succeeded,
        &draft("mesh-checker", true, &[]),
    );
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Done.".to_string(),
        }
    });
    let request = &h.requests(7)[6];
    let expected = [
        "The agent creator failed: out of turns, so there is no new specialist.",
        "The agent creator's answer was not a specialist definition (",
        "The agent creator's design cannot be used: its id \"Mesh Checker!\" is not kebab-case",
        "The agent creator's design cannot be used: its id \"mmmm",
        "The agent creator's design cannot be used: its id \"coder\" is a built-in specialist's.",
        "Could not check the design with the task runner (the backend is unavailable: lev).",
    ];
    for (id, start) in ids.iter().zip(expected) {
        let (text, is_error) = result_of(request, id);
        assert!(is_error, "{id}");
        assert!(text.starts_with(start), "{id}: {text}");
    }
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.stop();
}

#[test]
fn create_specialist_needs_what_any_task_needs() {
    let rig = Rig::with(
        vec![
            calls(vec![call("c", CREATE_SPECIALIST, creating(true, vec![]))]),
            reply("Done."),
        ],
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_string(),
        },
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Check my meshes");
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert!(
        text.starts_with("Leviath, which runs specialists, is not installed"),
        "{text}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_stop_while_checking_starts_no_creator() {
    let rig = create(creating(true, vec![]));
    rig.backend.fail.set("gate_probe");
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Check my meshes");
    let backend = h.rig.backend.clone();
    wait_until("the probe", &mut || {
        backend.calls().contains(&FakeBackendCall::Probe)
    });
    h.send(Command::StopTurn(conversation.clone()));
    h.sync();
    h.rig.backend.probes.add_permits(1);
    h.turn_finished();
    h.say(&conversation, "Never mind");
    let (text, is_error) = result(&mut h);
    assert_eq!((text.as_str(), is_error), (STOPPED, true));
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn the_agents_list_has_routes_and_statuses() {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_specialist(&mine("mesh-checker", vec![obj()], true))
        .unwrap();
    let mut routed = mine("tidy", Vec::new(), false);
    routed.route = Some(mesh_route());
    rig.store.inner.save_specialist(&routed).unwrap();
    rig.backend
        .inner
        .on_models(Ok(vec![mesh_model(true)]))
        .on_models(Err(BackendError::Transport("reset".to_string())));
    let mut h = rig.start();
    h.send(Command::LoadAgents);
    let list = agents(&mut h);
    let ids: Vec<(&str, bool)> = list.iter().map(|a| (a.id.as_str(), a.built_in)).collect();
    assert_eq!(
        ids,
        [
            ("coder", true),
            ("investigator", true),
            ("scaffolder", true),
            ("mesh-checker", false),
            ("tidy", false)
        ]
    );
    assert!(list[1].read_only);
    assert_eq!(list[0].needs, vec![]);
    assert_eq!(
        list[3].status,
        Some(CapabilityStatus::Available {
            route: mesh_route()
        })
    );
    assert_eq!(list[3].route, Some(mesh_route()));
    assert_eq!(
        (list[4].status.clone(), list[4].route.clone()),
        (None, Some(mesh_route()))
    );
    // The catalog cannot be read: no status, the saved route.
    h.send(Command::LoadAgents);
    let list = agents(&mut h);
    assert_eq!(
        (list[3].status.clone(), list[3].route.clone()),
        (None, None)
    );
    h.rig.store.fail.set("load_specialists");
    h.send(Command::LoadAgents);
    let list = agents(&mut h);
    assert_eq!(list.len(), 3);
    // Told before the list came.
    let warned = h.all().into_iter().any(|e| {
        matches!(e, Event::Notice { text, .. } if text.starts_with("Could not read this project's specialists: "))
    });
    assert!(warned);
    h.stop();
}

#[test]
fn without_project_state_only_the_built_in_agents_are_listed() {
    let mut h = Rig::new(Vec::new()).without_state().start();
    h.send(Command::LoadAgents);
    assert_eq!(agents(&mut h).len(), 3);
    h.stop();
}

#[test]
fn a_project_specialist_can_be_removed_and_a_built_in_one_cannot() {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), false))
        .unwrap();
    let mut h = rig.start();
    h.send(Command::RemoveSpecialist("coder".to_string()));
    assert_eq!(h.refused(&Subject::Settings), BUILT_IN);
    h.send(Command::RemoveSpecialist("nobody".to_string()));
    assert_eq!(
        h.refused(&Subject::Settings),
        "There's no specialist called \"nobody\" in this project."
    );
    h.rig.store.fail.set("remove_specialist");
    h.send(Command::RemoveSpecialist("tidy".to_string()));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Couldn't remove the specialist: ")
    );
    h.rig.store.fail.clear("remove_specialist");
    h.send(Command::RemoveSpecialist("tidy".to_string()));
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(decision.summary, "Removed the specialist \"tidy name\"");
    assert_eq!(agents(&mut h).len(), 3);
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    let notices = h.count(&|e| {
        matches!(
            e,
            Event::Notice {
                level: NoticeLevel::Warning,
                ..
            }
        )
    });
    assert_eq!(
        notices, 2,
        "a refusal's notice each, and none for the error"
    );
    h.stop();
}

#[test]
fn a_project_specialist_is_dispatched_with_its_own_graph() {
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("tidy"))]),
        reply("Reported."),
    ]);
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), false))
        .unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Tidy up");
    let started = h.rig.backend.wait_started(1);
    assert_eq!(started[0].specialist, "tidy");
    assert_eq!(started[0].graph, graph(&["read_file"]));
    assert!(started[0].unattended, "it may change files");
    // The Project Agent was offered it, and told what it is.
    let request = &h.requests(1)[0];
    assert!(
        request
            .instructions
            .contains("- tidy: does tidy work (designed for this project)")
    );
    h.stop();
}

#[test]
fn a_dispatch_names_the_projects_specialists_when_it_names_none_that_exist() {
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("poet"))]),
        reply("Reported."),
    ]);
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), false))
        .unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Write a poem");
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Reported."),
    );
    let (text, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(is_error);
    assert_eq!(
        text,
        "There is no specialist called \"poet\". Choose one of: coder, investigator, scaffolder, tidy."
    );
    h.stop();
}

#[test]
fn a_project_specialist_removed_before_its_dispatch_is_confirmed_does_not_run() {
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("tidy"))]),
        reply("Reported."),
    ])
    .settings(guide_me());
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), false))
        .unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Tidy up");
    let question = h.question();
    h.rig.store.inner.remove_specialist("tidy").unwrap();
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: polywright_core::conversation::Answer::Option(0),
    });
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Reported."),
    );
    let (text, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(is_error);
    assert_eq!(text, "There is no specialist called \"tidy\" any more.");
    h.stop();
}
