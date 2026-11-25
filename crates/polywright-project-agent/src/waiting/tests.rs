//! What waits on the user kept across a close: setting up's agents keep waiting, an
//! answer before the conversation opens or from another one, a file that
//! can't be read, and an agent saved meanwhile.

use polywright_backend::TurnItem;
use polywright_backend::tools::ProposedAgent;
use polywright_core::conversation::{ConversationKind, CreatorMode, Question};
use polywright_core::creation::{AgentOutcome, CreationRecord};
use polywright_core::decision::{DecisionCategory, Door, Impact};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::worker::{CreationProgress, CreationStep, Event, StepState};
use polywright_core::{ConversationId, QuestionId, SpecialistProposalId};
use polywright_testkit::wait_until;
use serde_json::json;

use super::*;
use crate::conversation::{Asked, Outstanding, Purpose};
use crate::tests::support::*;

/// An agent the project starts with, by id and name.
fn starting(id: &str, name: &str) -> ProposedAgent {
    serde_json::from_value(json!({"id": id, "name": name, "purpose": "p", "why": "w"})).unwrap()
}

/// A design of the agent `id`, which changes files.
fn design(id: &str, name: &str) -> ProjectSpecialist {
    ProjectSpecialist {
        id: id.to_string(),
        name: name.to_string(),
        read_only: false,
        ..crate::tests::kinds::artist()
    }
}

/// The proposals among `events`, by id.
fn shown(events: &[Event]) -> Vec<SpecialistProposalId> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::SpecialistProposed { proposal, .. } => Some(proposal.clone()),
            _ => None,
        })
        .collect()
}

/// The texts of the notices among `events`.
fn warned(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Notice { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The one proposal `unit` has open.
fn only_proposal(unit: &Unit) -> SpecialistProposalId {
    let state = unit.service.state();
    let ids: Vec<_> = state.proposals.keys().cloned().collect();
    assert_eq!(ids.len(), 1, "{ids:?}");
    ids[0].clone()
}

/// Propose the design of `id`, asked for in the conversation `home`.
fn asked_for(unit: &Unit, home: &ConversationId, id: &str) {
    let caller = Caller {
        conversation: home.clone(),
        call: format!("call_{id}"),
        after: After::Report,
    };
    crate::tests::support::propose(
        &unit.service,
        &caller,
        design(id, "Spell author"),
        String::new(),
    );
}

/// Whether the transcript of `id` holds a user item saying `text`.
fn told(unit: &Unit, id: &ConversationId, text: &str) -> bool {
    unit.rig
        .store
        .transcript(id)
        .iter()
        .any(|record| match record {
            TranscriptRecord::ModelItems { items } => items.iter().any(|item| {
                matches!(
                    serde_json::from_value::<TurnItem>(item.clone()),
                    Ok(TurnItem::User { text: said, .. }) if said.contains(text)
                )
            }),
            _ => false,
        })
}

#[test]
fn a_setup_agents_design_still_waits_after_a_close_and_accepting_it_makes_the_agent() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    let interview = ConversationId("conv_i".to_string());
    let mut record =
        CreationRecord::started(CreatorMode::NewProject, "magic-demo", &interview, "call_p");
    record.agent = Some(home.clone());
    // Scaffolded; the panels wait for the agents.
    let scaffolded = CreationProgress::new(CreationStep::Scaffold, StepState::Done, None);
    record.progressed(scaffolded);
    unit.service.begin_record(record);
    let composer = starting("composer", "Composer");
    unit.service
        .agents_starting(std::slice::from_ref(&composer));
    let caller = Caller {
        conversation: home.clone(),
        call: "call_p".to_string(),
        after: After::Starting(Box::new(composer)),
    };
    crate::tests::support::propose(
        &unit.service,
        &caller,
        design("composer", "Composer"),
        "on brush-1".to_string(),
    );
    let proposal = only_proposal(&unit);
    // One the Project Agent asked for waits beside it.
    asked_for(&unit, &home, "spell-author");
    unit.events();
    // The design waiting for the user holds setting up open.
    assert!(!unit.service.creation_record().unwrap().finished);
    // Reopened: the design still waits for the user's OK, and it is shown
    // again, under its own id.
    let unit = unit.reopened();
    assert_eq!(unit.service.open_conversation(), home);
    let events = unit.events();
    assert!(shown(&events).contains(&proposal), "{events:?}");
    assert_eq!(shown(&events).len(), 2);
    let outcome = |unit: &Unit| {
        unit.service.creation_record().unwrap().agents["composer"]
            .outcome
            .clone()
    };
    assert_eq!(outcome(&unit), AgentOutcome::AwaitingApproval);
    assert!(
        unit.service.not_ready("composer").is_some(),
        "still being set up"
    );
    // A second open shows what still waits again.
    unit.service.open_conversation();
    assert_eq!(shown(&unit.events()).len(), 2);
    // Accepting it saves the agent and marks it made.
    unit.service.accept_specialist(&proposal);
    unit.events();
    assert_eq!(outcome(&unit), AgentOutcome::Made);
    let saved = unit.rig.store.inner.load_hookups().unwrap();
    assert!(saved.iter().any(|agent| agent.id == "composer"));
    assert!(unit.service.not_ready("composer").is_none());
    // Answered, it is kept no more.
    let unit = unit.reopened();
    unit.service.open_conversation();
    assert_eq!(shown(&unit.events()).len(), 1);
    assert_eq!(unit.service.state().proposals.len(), 1);
}

#[test]
fn answers_given_before_any_conversation_opens_are_recorded_and_told_once_one_does() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    asked_for(&unit, &home, "spell-author");
    asked_for(&unit, &home, "spell-checker");
    unit.events();
    let unit = unit.reopened();
    unit.service.resume_tasks();
    let ids: Vec<_> = unit.service.state().proposals.keys().cloned().collect();
    assert_eq!(ids.len(), 2);
    // Nothing is open to tell: each answer is recorded, and its news kept.
    unit.service.accept_specialist(&ids[0]);
    unit.service.decline_specialist(&ids[1]);
    let events = unit.events();
    let decisions = events
        .iter()
        .filter(|event| matches!(event, Event::DecisionRecorded(_)))
        .count();
    assert_eq!(decisions, 2);
    assert_eq!(unit.rig.store.inner.load_hookups().unwrap().len(), 1);
    // Kept across a close too, and told once the conversation opens.
    let unit = unit.reopened();
    assert_eq!(unit.service.open_conversation(), home);
    assert!(shown(&unit.events()).is_empty());
    assert!(told(&unit, &home, "The user accepted it"));
    assert!(told(&unit, &home, "The user declined the specialist"));
}

#[test]
fn news_goes_only_to_a_project_agent_conversation_the_user_has_open() {
    let unit = Rig::new(Vec::new()).unit();
    let interview = unit
        .service
        .new_conversation(ConversationKind::Creator(CreatorMode::NewProject));
    unit.service.tell_later("News of the proposal.".to_string());
    unit.events();
    assert!(!told(&unit, &interview, "News of the proposal."));
    assert_eq!(unit.rig.reasoner.request_count(), 0, "no turn unseen");
    let open = unit
        .service
        .new_conversation(ConversationKind::ProjectAgent);
    unit.service.deliver_news();
    unit.events();
    assert!(told(&unit, &open, "News of the proposal."));
}

#[test]
fn an_accept_saved_before_the_close_was_recorded_is_told_not_proposed_again() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    asked_for(&unit, &home, "spell-author");
    unit.events();
    let saved = crate::tests::support::hookup_of(&design("spell-author", "Spell author"));
    unit.rig.store.inner.save_hookup(&saved).unwrap();
    let unit = unit.reopened();
    unit.service.open_conversation();
    let events = unit.events();
    assert!(shown(&events).is_empty());
    assert!(warned(&events).is_empty(), "{events:?}");
    assert!(told(&unit, &home, "The user accepted it"));
}

#[test]
fn a_kept_proposal_from_another_conversation_is_answered_in_the_open_one() {
    let unit = Rig::new(Vec::new()).unit();
    let first = unit.service.open_conversation();
    asked_for(&unit, &first, "spell-author");
    unit.events();
    let unit = unit.reopened();
    unit.service.resume_tasks();
    let open = unit
        .service
        .new_conversation(ConversationKind::ProjectAgent);
    let proposal = only_proposal(&unit);
    unit.service.accept_specialist(&proposal);
    unit.events();
    assert!(told(&unit, &open, "The user accepted it"));
    assert!(!told(&unit, &first, "The user accepted it"));
}

#[test]
fn a_kept_proposal_whose_agent_changed_meanwhile_is_let_go_saying_so() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    asked_for(&unit, &home, "spell-author");
    unit.events();
    let saved = ProjectSpecialist {
        description: "Someone else's".to_string(),
        ..design("spell-author", "Spell author")
    };
    unit.rig.store.inner.save_specialist(&saved).unwrap();
    let unit = unit.reopened();
    unit.service.open_conversation();
    let events = unit.events();
    assert!(shown(&events).is_empty());
    assert!(
        warned(&events).contains(
            &"The design of the Spell author agent that waited for your answer isn't proposed \
              again: the project's agent with its id changed since it was proposed."
                .to_string()
        ),
        "{events:?}"
    );
    let unit = unit.reopened();
    unit.service.open_conversation();
    assert!(warned(&unit.events()).is_empty(), "let go for good");
}

#[test]
fn what_was_kept_that_cannot_be_read_are_said_and_set_aside() {
    let rig = Rig::new(Vec::new());
    let file = rig
        .project
        .root
        .join(polywright_core::MARKER_DIR)
        .join(WAITING_FILE);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{not json").unwrap();
    let unit = rig.unit();
    unit.service.open_conversation();
    let events = unit.events();
    assert!(warned(&events).contains(&UNREAD.to_string()), "{events:?}");
    assert!(shown(&events).is_empty());
}

#[test]
fn news_for_the_project_agent_never_answers_a_question_that_waits() {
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
    crate::turn::conversation(&mut unit.service.state(), &id)
        .outstanding
        .push(Outstanding {
            call: "q".to_string(),
            asked: Some(Box::new(Asked {
                question,
                purpose: Purpose::Ask,
                from: None,
            })),
        });
    unit.service.tell_later("News of the proposal.".to_string());
    unit.events();
    assert_eq!(
        unit.rig.reasoner.request_count(),
        0,
        "the question still waits"
    );
    // The user's own words answer it; the news follows in a turn of its own.
    unit.service
        .send_message(&id, "Use JSON".to_string(), None, None);
    let reasoner = unit.rig.reasoner.clone();
    wait_until("both turns", &mut || reasoner.request_count() >= 2);
    let requests = reasoner.requests();
    assert_eq!(
        result_of(&requests[0], "q").0,
        "The user did not pick an answer and wrote instead: Use JSON"
    );
    assert!(told(&unit, &id, "News of the proposal."));
}

#[test]
fn work_held_for_a_model_by_an_earlier_polywright_is_told_once_and_never_started() {
    let rig = Rig::new(Vec::new());
    let file = rig.project.root.join(".polywright").join(WAITING_FILE);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let held = json!({"held": {
        "cap_1": {"for_what": "Composer", "specialist": {"name": "Composer"}, "call": "c"},
        "cap_2": {"for_what": "Painter"},
        "cap_3": {},
    }, "news": ["Kept news."]});
    std::fs::write(&file, held.to_string()).unwrap();
    let unit = rig.unit();
    unit.service.open_conversation();
    let said = warned(&unit.events());
    for name in [Some("Composer"), Some("Painter"), None] {
        assert_eq!(
            said.iter()
                .filter(|text| **text == held_words(name))
                .count(),
            1,
            "{said:?}"
        );
    }
    assert!(held_words(None).contains("Work for an agent waited"));
    assert!(unit.rig.backend.started().is_empty());
    // What else was kept stays, and the held work is not told again.
    let kept: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(kept.get("held"), None);
    let unit = unit.reopened();
    unit.service.open_conversation();
    let said = warned(&unit.events());
    assert!(!said.contains(&held_words(Some("Composer"))), "{said:?}");
}

#[test]
fn a_design_kept_from_before_every_agent_was_a_hookup_is_let_go_saying_so() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    asked_for(&unit, &home, "spell-author");
    unit.events();
    let file = unit.rig.project.root.join(".polywright").join(WAITING_FILE);
    let text = std::fs::read_to_string(&file).unwrap();
    let mut kept: serde_json::Value = serde_json::from_str(&text).unwrap();
    for proposal in kept["proposals"].as_object_mut().unwrap().values_mut() {
        proposal.as_object_mut().unwrap().remove("hookup");
    }
    std::fs::write(&file, kept.to_string()).unwrap();
    let unit = unit.reopened();
    unit.service.open_conversation();
    let events = unit.events();
    assert!(shown(&events).is_empty());
    assert!(warned(&events).contains(&old_design("Spell author")));
}

#[test]
fn a_setup_agent_s_design_accepted_before_the_close_is_not_proposed_again() {
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    let caller = Caller {
        conversation: home.clone(),
        call: "call_p".to_string(),
        after: After::Starting(Box::new(starting("composer", "Composer"))),
    };
    let composer = design("composer", "Composer");
    propose(&unit.service, &caller, composer.clone(), String::new());
    unit.events();
    unit.rig
        .store
        .inner
        .save_hookup(&hookup_of(&composer))
        .unwrap();
    let unit = unit.reopened();
    unit.service.open_conversation();
    assert!(shown(&unit.events()).is_empty());
    assert!(!told(&unit, &home, "The user accepted it"));
}
