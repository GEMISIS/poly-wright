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
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, SpecialistProposalId, Subject};
use polywright_testkit::wait_until;
use serde_json::json;

use super::kinds::muse;
use super::routing::*;
use super::support::*;
use crate::specialists::{ANSWERED, BUILT_IN};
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

/// Live run 7, the first at the default settings, had Leviath refuse every
/// agent creator: its model tools were left at ask, its validator among
/// them. The creator's launch names all four in its allow, and the spawn's
/// launch sends them.
#[test]
fn guide_me_proposes_even_a_reader_and_a_decline_says_so() {
    let rig = create(creating(true, vec![obj_json()])).settings(guide_me());
    let mut h = asked_for(rig);
    let (proposal, specialist, _) = proposed(&mut h);
    assert!(specialist.read_only);
    assert_eq!(specialist.route, None, "it picks no model of its own");
    h.rig.reasoner.push(reply("Noted."));
    h.send(Command::DeclineSpecialist(proposal));
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(decision.status, DecisionStatus::Rejected);
    assert_eq!(
        later(&mut h, "Noted."),
        format!(
            "{ANSWERED} The user declined the specialist \"Check the game's meshes\", so it was \
             not saved. Don't dispatch it; ask what they want instead."
        )
    );
    assert!(h.rig.store.inner.load_hookups().unwrap().is_empty());
    h.stop();
}

/// Start `rig` and ask for an agent that makes no piece, which PolyWright
/// hooks up itself, with no task.
fn asked_for(rig: Rig) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Check my meshes");
    h
}

#[test]
fn a_proposal_that_cannot_be_saved_stays_open() {
    let rig = create(creating(false, vec![])).settings(guide_me());
    rig.store.fail.set("save_hookup");
    let mut h = asked_for(rig);
    let (proposal, _, _) = proposed(&mut h);
    h.send(Command::AcceptSpecialist(proposal.clone()));
    let message = h.refused(&Subject::Specialist(proposal.clone()));
    assert!(
        message.starts_with("Couldn't save the specialist: "),
        "{message}"
    );
    h.rig.store.fail.clear("save_hookup");
    h.rig.reasoner.push(reply("Noted."));
    h.send(Command::AcceptSpecialist(proposal));
    let text = later(&mut h, "Noted.");
    assert!(text.contains("The user accepted it"), "{text}");
    h.stop();
}

/// What the Project Agent was told, as a message of its own, before it
/// said `text`: the user's answer to a proposal comes this way.
fn later(h: &mut Harness, text: &str) -> String {
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text: t } if t == text),
    );
    match last_item(h.rig.reasoner.requests().last().unwrap()) {
        polywright_backend::TurnItem::User { text, .. } => text,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_assumed_agent_that_cannot_be_saved_is_an_error() {
    let rig = create(creating(true, vec![]));
    rig.store.fail.set("save_hookup");
    let mut h = asked_for(rig);
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert!(
        text.starts_with("Could not save the new specialist: "),
        "{text}"
    );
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
    let mut mesh_need = obj();
    mesh_need.mime = "model/x-mesh".to_string();
    let mut mesh_checker = mine("mesh-checker", vec![mesh_need], true);
    mesh_checker.graph["stages"][0]["model"]["models"] =
        json!([{"provider": "acme", "model": "mesh-1"}]);
    mesh_checker.graph["layout"]["regions"] = json!([taking("meshes", "model/x-mesh")]);
    mesh_checker.graph["stages"][0]["layout"] = mesh_checker.graph["layout"].clone();
    let mut tidy = mine("tidy", Vec::new(), false);
    tidy.route = Some(mesh_route());
    rig.store.inner.save_specialist(&mesh_checker).unwrap();
    rig.store.inner.save_specialist(&tidy).unwrap();
    let mut mesh_model = mesh_model(true);
    mesh_model.input_types.push("model/x-mesh".to_string());
    rig.backend
        .inner
        .on_models(Ok(vec![mesh_model, muse()]))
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
    // Each stage stands on the models it declares: the report stage sees
    // the meshes too, and its Muse Spark reads them as text standing in.
    let stages: Vec<(&str, &[String])> = list[3]
        .stages
        .iter()
        .map(|stage| (stage.stage.as_str(), stage.stand_in_reads.as_slice()))
        .collect();
    assert_eq!(
        stages,
        [
            ("inspect", &[][..]),
            ("report", &["model/x-mesh".to_string()][..])
        ]
    );
    assert_eq!(list[3].blocked(), None);
    assert_eq!(
        (list[4].status.clone(), list[4].route.clone()),
        (None, None)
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
    // Its report is held to the verdict's fields, what the launch sends is
    // declared on it (an input and a region each), and nothing else
    // changes.
    let mut sent = started[0].graph.clone();
    let declared: Vec<String> = sent["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|input| input["name"].as_str().unwrap().to_string())
        .collect();
    let regions: Vec<String> = sent["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|region| region["name"].as_str().unwrap().to_string())
        .collect();
    let context = started[0].context.iter().map(|(name, _)| name.clone());
    for name in ["task", "constraints", "acceptance"]
        .map(str::to_string)
        .into_iter()
        .chain(context)
    {
        assert!(declared.contains(&name), "{name} declared: {declared:?}");
        assert!(regions.contains(&name), "{name} has a region: {regions:?}");
    }
    let mut asked = saved_graph(&["read_file"]);
    crate::self_check::hold(&mut asked);
    for graph in [&mut sent, &mut asked] {
        let graph = graph.as_object_mut().unwrap();
        graph.remove("inputs");
        graph.remove("layout");
    }
    assert_eq!(sent, asked);
    assert!(started[0].unattended, "it may change files");
    // The Project Agent was offered it, and told what it is.
    let request = &h.requests(1)[0];
    assert!(
        block(request, "specialists")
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
