//! What waits on the user keeps its promise: a held dispatch kept across a
//! close starts once a model is connected, an answer given before any
//! conversation opens still reaches the Project Agent, a failure to start
//! is shown to the user, a proposal that redesigns an agent survives a
//! reopen, a setup agent whose accept was saved is made, a setup proposal
//! with no setting up to go back to is an ordinary one, every open shows
//! what still waits, and nothing PolyWright writes answers a question.

use polywright_backend::TurnItem;
use polywright_backend::tools::{CREATE_SPECIALIST, DISPATCH_SPECIALIST};
use polywright_core::capability::ConnectHow;
use polywright_core::conversation::{
    ConversationKind, CreatorMode, MessageContent, NoticeTone, Question,
};
use polywright_core::creation::{AgentOutcome, CreationRecord};
use polywright_core::decision::{AutonomyLevel, DecisionCategory, Door, Impact};
use polywright_core::settings::UserSettings;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::task::TaskStatus;
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Command, ConversationId, Event, QuestionId, Secret, SpecialistProposalId};
use serde_json::json;

use super::routing::*;
use super::support::*;
use crate::conversation::{Asked, Outstanding, Purpose, Queued};
use crate::tasks::{After, Caller};

fn guide_me() -> UserSettings {
    UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    }
}

/// Wait for the next proposal.
fn proposed(h: &mut Harness) -> SpecialistProposalId {
    match h.next("a proposal", &|e| {
        matches!(e, Event::SpecialistProposed { .. })
    }) {
        Event::SpecialistProposed { proposal, .. } => proposal,
        other => unreachable!("{other:?}"),
    }
}

/// Wait for the Project Agent to say `text`, and return what it was told
/// last before it did, as a message of its own.
fn told_before(h: &mut Harness, text: &str) -> String {
    h.message(
        text,
        &|c| matches!(c, MessageContent::Text { text: t } if t == text),
    );
    match last_item(h.rig.reasoner.requests().last().unwrap()) {
        TurnItem::User { text, .. } => text,
        other => panic!("{other:?}"),
    }
}

/// A rig whose Project Agent asks for a mesh fixer under Guide me, then
/// says each of `replies`.
fn asking(replies: &[&str]) -> Rig {
    let mut steps = vec![calls(vec![call(
        "c",
        CREATE_SPECIALIST,
        creating(false, vec![]),
    )])];
    steps.extend(replies.iter().map(|text| reply(text)));
    Rig::new(steps).settings(guide_me())
}

/// Ask for the fixer and finish its design: the harness and the proposal.
fn proposing(rig: Rig) -> (Harness, ConversationId, SpecialistProposalId) {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Fix my meshes");
    let task = h.task_started();
    let design = draft("mesh-fixer", false, &["read_file", "write_file"]);
    answer(&h, &task, TaskStatus::Succeeded, &design);
    let proposal = proposed(&mut h);
    (h, conversation, proposal)
}

/// A rig whose Project Agent dispatches the saved mesh checker, which
/// needs a model that reads meshes, then says each of `replies`.
fn holding(replies: &[&str]) -> Rig {
    let mut steps = vec![calls(vec![call(
        "d",
        DISPATCH_SPECIALIST,
        dispatch_args("mesh-checker"),
    )])];
    steps.extend(replies.iter().map(|text| reply(text)));
    let rig = Rig::new(steps);
    let mut specialist = mine("mesh-checker", vec![obj()], true);
    for stage in specialist.graph["stages"].as_array_mut().unwrap() {
        stage["model"]["models"] = json!([{"provider": "acme", "model": "mesh-1"}]);
    }
    specialist.graph["stages"][0]["layout"] = layout(vec![taking("meshes", "model/stl")]);
    rig.store.inner.save_specialist(&specialist).unwrap();
    rig
}

fn connect(request: polywright_core::CapabilityRequestId) -> Command {
    Command::ConnectProvider {
        request,
        how: ConnectHow::ApiKey {
            provider: "acme".to_string(),
            get_key_url: None,
            steps: Vec::new(),
        },
        key: Some(Secret::new("sk-acme".to_string())),
    }
}

#[test]
fn a_held_dispatch_is_kept_across_a_close_and_starts_once_a_model_is_connected() {
    let rig = holding(&["It waits for a model.", "It started."]);
    rig.backend
        .inner
        .on_models(Ok(Vec::new()))
        .on_models(Ok(Vec::new()))
        .on_models(Ok(vec![mesh_model(true)]));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Look at my meshes");
    let (request, _) = needed(&mut h);
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "It waits for a model."),
    );
    let rig = h.stop();
    // Reopened: its request is shown again, and nothing starts by itself.
    let mut h = rig.start();
    assert_eq!(h.open(), conversation);
    let (again, _) = needed(&mut h);
    assert_eq!(again, request);
    h.sync();
    assert!(h.rig.backend.started().is_empty());
    // Connecting a model starts it, as its call was told.
    h.send(connect(again));
    let task = h.task_started();
    let note = told_before(&mut h, "It started.");
    assert_eq!(
        note,
        format!(
            "About “Make it blue”, which waited for a model: Started “Make it blue” (task {})",
            task.0
        )
    );
    h.stop();
}

#[test]
fn an_answer_given_before_any_conversation_opens_reaches_the_project_agent_once_one_does() {
    let rig = asking(&["It waits for your answer.", "Dispatching it now."]);
    let (mut h, conversation, proposal) = proposing(rig);
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "It waits for your answer."),
    );
    let rig = h.stop();
    let mut h = rig.start();
    // What was left is picked up before a conversation opens (LoadTasks),
    // and the user answers then, from the card they still have.
    h.send(Command::LoadTasks);
    h.send(Command::AcceptSpecialist(proposal));
    h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_)));
    h.sync();
    // No conversation is open: nothing runs unseen meanwhile.
    assert_eq!(h.rig.reasoner.request_count(), 2);
    assert_eq!(h.open(), conversation);
    let note = told_before(&mut h, "Dispatching it now.");
    assert!(note.contains("The user accepted it"), "{note}");
    h.stop();
}

#[test]
fn a_held_dispatch_that_cannot_start_once_resolved_says_so_in_the_conversation() {
    let rig = holding(&["Reported.", "It couldn't start."]);
    rig.backend
        .inner
        .on_models(Ok(Vec::new()))
        .on_models(Ok(Vec::new()))
        .on_models(Ok(vec![mesh_model(true)]));
    rig.lander.fail("open");
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Look at my meshes");
    let (request, _) = needed(&mut h);
    h.send(connect(request));
    let notice = h.message("the notice", &|c| {
        matches!(c, MessageContent::Notice { text, .. } if text.starts_with("“Make it blue” couldn't start: "))
    });
    let MessageContent::Notice { text, tone } = notice.content else {
        unreachable!()
    };
    assert_eq!(tone, NoticeTone::Warning);
    assert!(text.contains(crate::tasks::NO_COPY), "{text}");
    h.stop();
}

#[test]
fn a_proposal_that_redesigns_an_agent_survives_a_reopen() {
    let rig = asking(&["It waits for your answer."]);
    rig.store
        .inner
        .save_specialist(&mine("mesh-fixer", vec![], false))
        .unwrap();
    let (h, conversation, proposal) = proposing(rig);
    let rig = h.stop();
    let mut h = rig.start();
    assert_eq!(h.open(), conversation);
    assert_eq!(proposed(&mut h), proposal);
    h.stop();
}

#[test]
fn every_open_shows_each_proposal_still_waiting() {
    let rig = asking(&["It waits for your answer."]);
    let (mut h, _, proposal) = proposing(rig);
    h.open();
    assert_eq!(proposed(&mut h), proposal);
    h.send(Command::NewConversation);
    assert_eq!(proposed(&mut h), proposal);
    h.stop();
}

/// A record of setting up "magic-demo", scaffolded, in `home`, whose
/// Composer waits for the user's OK on its design, and that design.
pub(crate) fn composer_waiting(unit: &Unit, home: &ConversationId) -> ProjectSpecialist {
    let interview = ConversationId("conv_i".to_string());
    let mut record =
        CreationRecord::started(CreatorMode::NewProject, "magic-demo", &interview, "call_p");
    record.agent = Some(home.clone());
    let scaffolded = CreationProgress::new(CreationStep::Scaffold, StepState::Done, None);
    record.progressed(scaffolded);
    unit.service.begin_record(record);
    let composer: polywright_backend::tools::ProposedAgent = serde_json::from_value(
        json!({"id": "composer", "name": "Composer", "purpose": "p", "why": "w"}),
    )
    .unwrap();
    unit.service
        .agents_starting(std::slice::from_ref(&composer));
    let caller = Caller {
        conversation: home.clone(),
        call: "call_p".to_string(),
        after: After::Starting(Box::new(composer)),
    };
    let design = ProjectSpecialist {
        id: "composer".to_string(),
        name: "Composer".to_string(),
        read_only: false,
        ..crate::tests::kinds::artist()
    };
    unit.service.propose(&caller, design.clone(), String::new());
    unit.events();
    design
}

#[test]
fn a_setup_agent_whose_accept_was_saved_before_the_close_is_made() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    let design = composer_waiting(&unit, &home);
    // Saved as accepting saves it, and PolyWright closed before the rest.
    let saved = ProjectSpecialist {
        stages: Vec::new(),
        ..design
    };
    unit.rig.store.inner.save_specialist(&saved).unwrap();
    let unit = unit.reopened();
    unit.service.open_conversation();
    unit.events();
    let record = unit.service.creation_record().unwrap();
    assert_eq!(record.agents["composer"].outcome, AgentOutcome::Made);
}

#[test]
fn a_setup_proposal_with_no_setting_up_to_go_back_to_is_an_ordinary_one() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    composer_waiting(&unit, &home);
    // Setting up's record is gone: there is nothing to pick up.
    unit.rig
        .store
        .inner
        .save_creation(&CreationRecord {
            finished: true,
            ..unit.service.creation_record().unwrap()
        })
        .unwrap();
    let unit = unit.reopened();
    unit.service.open_conversation();
    unit.events();
    assert!(
        unit.service.not_ready("composer").is_none(),
        "not held as being set up for ever"
    );
}

#[test]
fn nothing_polywright_writes_answers_a_question_that_waits() {
    let unit = Rig::new(Vec::new()).unit();
    let id = unit.service.open_conversation();
    let question = Question {
        id: QuestionId("q_1".to_string()),
        prompt: "Which format?".to_string(),
        options: Vec::new(),
        recommended: None,
        allow_free_text: true,
        long_answer: false,
        door: Door::TwoWay,
        category: DecisionCategory::Code,
        impact: Impact::Low,
    };
    let mut state = unit.service.state();
    let conversation = crate::turn::conversation(&mut state, &id);
    conversation.outstanding.push(Outstanding {
        call: "q".to_string(),
        asked: Some(Box::new(Asked {
            question,
            purpose: Purpose::Ask,
            from: None,
        })),
    });
    // A repair's report, the explorer's map: written by PolyWright.
    conversation
        .queue
        .push_back(Queued::from("A repair's report.".to_string()));
    assert!(unit.service.decide(&mut state, &id).is_none());
    let conversation = crate::turn::conversation(&mut state, &id);
    assert_eq!(conversation.queue.len(), 1);
    assert_eq!(conversation.outstanding.len(), 1);
}

#[test]
fn what_polywright_wrote_for_the_interview_is_carried_but_never_shown_as_the_users() {
    let unit = Rig::new(Vec::new()).unit();
    let interview = unit
        .service
        .new_conversation(ConversationKind::Creator(CreatorMode::NewProject));
    let mut state = unit.service.state();
    crate::turn::conversation(&mut state, &interview)
        .queue
        .push_back(Queued::from(crate::creator::READ_FIRST.to_string()));
    let notice = ("Set up.".to_string(), NoticeTone::Success);
    let fresh = unit.service.end_creator(&mut state, &interview, notice);
    drop(state);
    let shown_as_users = unit.rig.store.transcript(&fresh).iter().any(|record| {
        matches!(record, TranscriptRecord::Message { message }
            if message.role == polywright_core::conversation::Role::User)
    });
    assert!(!shown_as_users);
}
