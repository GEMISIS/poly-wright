//! Planning a project beside the Project Agent's conversation: the parts
//! of a plan the user can leave out, accepting it without them, and
//! showing either of the two conversations while the interview goes on.

use polywright_backend::tools::{ASK_USER, PROPOSE_PROJECT};
use polywright_core::conversation::{
    Answer, ConversationKind, CreatorMode, Message, MessageContent, Question, Role,
};
use polywright_core::decision::DecisionStatus;
use polywright_core::plan::{LeftOut, PlanAgent, PlanParts, Side};
use polywright_core::store::StateStore;
use polywright_core::worker::{CreationStep, StepState};
use polywright_core::{Command, ConversationId, Event, QuestionId, Subject};
use serde_json::{Value, json};

use super::creator::{progress, project_agent_opened, proposal, start_creator, step};
use super::support::*;
use crate::conversation::{Asked, Conversation, Outstanding, Purpose};
use crate::creator::{Proposal, project_question};
use crate::planning::{NO_INTERVIEW, NOT_WAITING, Planning, leave_out, plan_parts};
use crate::turn::NOT_OPEN;

/// A plan with two agents and a live view of the app it scaffolds.
fn plan() -> Value {
    let mut plan = proposal();
    plan["agents"] = json!([
        {"id": "artist", "name": "Artist", "purpose": "Draws the icons.", "why": "It draws."},
        {"id": "writer", "name": "Writer", "purpose": "Writes the copy.", "why": "It writes."}
    ]);
    plan["live_view"] = json!("The app, run with `npm start`, in JavaScript.");
    plan
}

/// `plan` as the creator of `mode` proposed it.
fn proposed(plan: Value, mode: CreatorMode) -> Proposal {
    Proposal::new(serde_json::from_value(plan).unwrap(), mode)
}

fn agent(id: &str, name: &str, purpose: &str) -> PlanAgent {
    PlanAgent {
        id: id.to_string(),
        name: name.to_string(),
        purpose: purpose.to_string(),
    }
}

/// A question waiting on `call` for `purpose`.
fn waiting(call: &str, question: &Question, purpose: Purpose) -> Outstanding {
    Outstanding {
        call: call.to_string(),
        asked: Some(Box::new(Asked {
            question: question.clone(),
            purpose,
            from: None,
        })),
    }
}

/// The next conversation shown: its id, its messages and its kind.
fn shown(h: &mut Harness) -> (ConversationId, Vec<Message>, ConversationKind) {
    match h.next("a conversation", &|e| {
        matches!(e, Event::ConversationOpened { .. })
    }) {
        Event::ConversationOpened {
            conversation,
            messages,
            kind,
        } => (conversation, messages, kind),
        other => unreachable!("{other:?}"),
    }
}

/// The next plan's parts.
fn parts(h: &mut Harness) -> PlanParts {
    match h.next("a plan's parts", &|e| matches!(e, Event::Plan(_))) {
        Event::Plan(parts) => parts,
        other => unreachable!("{other:?}"),
    }
}

/// Whether the project is being planned, as next said.
fn planning(h: &mut Harness) -> bool {
    match h.next("whether it is planned", &|e| {
        matches!(e, Event::Planning(_))
    }) {
        Event::Planning(planning) => planning,
        other => unreachable!("{other:?}"),
    }
}

/// The texts among `messages`, in order.
fn texts(messages: &[Message]) -> Vec<&str> {
    messages
        .iter()
        .filter_map(|message| match &message.content {
            MessageContent::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_plan_s_parts_are_its_agents_its_starting_files_and_its_live_view() {
    let whole = proposed(plan(), CreatorMode::NewProject);
    let question = project_question(&whole, "");
    assert_eq!(
        plan_parts(&question, &whole),
        PlanParts {
            question: question.id.clone(),
            agents: vec![
                agent("artist", "Artist", "Draws the icons."),
                agent("writer", "Writer", "Writes the copy."),
            ],
            starting_files: true,
            live_view: true,
        }
    );
    // An existing project gets no starting files, so no live view either;
    // nor does a plan that asked for none.
    let existing = proposed(plan(), CreatorMode::ExistingProject);
    let parts = plan_parts(&question, &existing);
    assert!(!parts.starting_files && !parts.live_view);
    let bare = proposed(proposal(), CreatorMode::NewProject);
    let parts = plan_parts(&question, &bare);
    assert!(parts.starting_files && !parts.live_view && parts.agents.is_empty());
}

#[test]
fn what_the_user_left_out_is_taken_out_of_the_plan() {
    let whole = proposed(plan(), CreatorMode::NewProject);
    // Nothing left out: the plan as proposed.
    let mut kept = whole.clone();
    leave_out(&mut kept, &LeftOut::default());
    assert_eq!(kept.args, whole.args);
    assert!(kept.left_out.is_empty());
    // An agent, by id; one the plan does not have leaves it as it is.
    let mut fewer = whole.clone();
    let left = LeftOut {
        agents: vec!["artist".to_string(), "nobody".to_string()],
        ..LeftOut::default()
    };
    leave_out(&mut fewer, &left);
    let ids: Vec<&str> = fewer.args.agents.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["writer"]);
    // The proposal remembers the one it had: its workflow may still name it.
    assert_eq!(fewer.left_out, ["artist"]);
    assert_eq!(fewer.args.workflow, whole.args.workflow);
    assert_eq!(fewer.args.starting_setup, whole.args.starting_setup);
    assert_eq!(fewer.args.live_view, whole.args.live_view);
    // The live view alone.
    let mut blind = whole.clone();
    let left = LeftOut {
        live_view: true,
        ..LeftOut::default()
    };
    leave_out(&mut blind, &left);
    assert!(blind.args.live_view.is_empty());
    assert_eq!(blind.args.starting_setup, whole.args.starting_setup);
    // The starting files take the live view with them.
    let mut empty = whole.clone();
    let left = LeftOut {
        starting_files: true,
        ..LeftOut::default()
    };
    leave_out(&mut empty, &left);
    assert!(empty.args.starting_setup.is_empty() && empty.args.live_view.is_empty());
    assert_eq!(empty.args.agents, whole.args.agents);
}

#[test]
fn a_conversation_s_plan_is_the_one_whose_question_still_waits() {
    let whole = proposed(plan(), CreatorMode::NewProject);
    let asked = project_question(&whole, "");
    let other = project_question(&whole, "");
    let mut conversation = Conversation::default();
    assert_eq!(conversation.plan(), None);
    conversation.outstanding = vec![
        // A task works on this one: nothing is asked.
        Outstanding {
            call: "t".to_string(),
            asked: None,
        },
        waiting("q", &other, Purpose::Ask),
        waiting("p", &asked, Purpose::Create(whole.clone())),
    ];
    assert_eq!(conversation.plan(), Some(plan_parts(&asked, &whole)));
    // Only the plan's own question finds it.
    assert!(conversation.plan_mut(&other.id).is_none());
    assert!(conversation.plan_mut(&QuestionId::generate()).is_none());
    let found = conversation.plan_mut(&asked.id).unwrap();
    assert_eq!(found.args, whole.args);
}

#[test]
fn a_plan_is_posed_with_its_parts_and_set_up_without_what_was_left_out() {
    let rig = Rig::new(vec![calls(vec![call("p", PROPOSE_PROJECT, plan())])]);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    // The project has its state: it is planned beside the Project Agent.
    assert!(planning(&mut h));
    h.say(&creator, "A todo app");
    let question = h.question();
    let posed = parts(&mut h);
    assert_eq!(posed.question, question.id);
    let names: Vec<&str> = posed.agents.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Artist", "Writer"]);
    assert!(posed.starting_files && posed.live_view);
    // The parts come right after the question.
    let all = h.all();
    let at = all
        .iter()
        .position(|event| question_of(event).is_some())
        .unwrap();
    assert_eq!(all[at + 1], Event::Plan(posed.clone()));
    // Opened again while the question waits, they come again.
    h.send(Command::OpenConversation);
    assert_eq!(shown(&mut h).0, creator);
    assert_eq!(parts(&mut h), posed);
    assert!(planning(&mut h));

    h.send(Command::AcceptPlan {
        conversation: creator.clone(),
        question: question.id.clone(),
        leave_out: LeftOut {
            agents: vec!["artist".to_string(), "writer".to_string()],
            starting_files: true,
            live_view: false,
        },
    });
    // It is the question's first answer, as picking it is.
    let answer = h.message("the answer", &|content| {
        matches!(content, MessageContent::Answer { .. })
    });
    assert_eq!(answer.role, Role::User);
    assert_eq!(
        answer.content,
        MessageContent::Answer {
            question: question.id.clone(),
            answer: Answer::Option(0),
        }
    );
    // With nothing to scaffold and no agent to design the interview ends,
    // and the project is planned no longer.
    let (fresh, _) = project_agent_opened(&mut h);
    assert!(!planning(&mut h));
    let all = h.all();
    assert!(
        progress(&all).contains(&step(CreationStep::Scaffold, StepState::Skipped, None)),
        "{all:?}"
    );
    let record = h.rig.store.load_creation().unwrap().unwrap();
    assert_eq!(record.accepted.unwrap().agents, Vec::<String>::new());
    assert_eq!(record.live_view, None);
    assert_eq!(record.agent, Some(fresh.clone()));
    let decisions = h.rig.store.load_decisions().unwrap();
    let decision = decisions.last().unwrap();
    assert_eq!(decision.status, DecisionStatus::Accepted);
    assert_eq!(decision.summary, "Create \"Todo\"?");
    assert!(h.rig.backend.started().is_empty());
    // No interview is under way now: its side can't be shown.
    h.send(Command::ShowConversation(Side::Planning));
    assert_eq!(h.refused(&Subject::Conversation(fresh)), NO_INTERVIEW);
    h.stop();
}

#[test]
fn a_plan_accepted_whole_is_the_question_s_first_answer() {
    let rig = Rig::new(vec![calls(vec![call("p", PROPOSE_PROJECT, plan())])]);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    let question = h.question();
    h.send(Command::AcceptPlan {
        conversation: creator.clone(),
        question: question.id.clone(),
        leave_out: LeftOut::default(),
    });
    h.next("the scaffold to start", &|e| {
        matches!(
            e,
            Event::CreationProgress(progress) if progress.step == CreationStep::Scaffold
        )
    });
    let record = h.rig.store.load_creation().unwrap().unwrap();
    assert_eq!(record.accepted.unwrap().agents, ["artist", "writer"]);
    assert_eq!(
        record.live_view.as_deref(),
        Some("The app, run with `npm start`, in JavaScript.")
    );
    h.stop();
}

#[test]
fn leaving_parts_out_of_what_is_not_a_waiting_plan_is_refused() {
    let rig = Rig::new(vec![
        calls(vec![call("q", ASK_USER, ask_args("Which?"))]),
        reply("Right."),
    ]);
    let mut h = rig.start();
    let open = h.open();
    h.say(&open, "Hello");
    let question = h.question();
    let left = LeftOut {
        starting_files: true,
        ..LeftOut::default()
    };
    // A conversation or a question that is not there: as answering it is.
    let gone = ConversationId("conv_gone".to_string());
    h.send(Command::AcceptPlan {
        conversation: gone,
        question: question.id.clone(),
        leave_out: left.clone(),
    });
    assert_eq!(h.refused(&Subject::Question(question.id.clone())), NOT_OPEN);
    let unknown = QuestionId("q_gone".to_string());
    h.send(Command::AcceptPlan {
        conversation: open.clone(),
        question: unknown.clone(),
        leave_out: left.clone(),
    });
    assert_eq!(
        h.refused(&Subject::Question(unknown)),
        "That question is not part of this conversation."
    );
    // A question that is no plan: nothing is answered for the user.
    h.send(Command::AcceptPlan {
        conversation: open.clone(),
        question: question.id.clone(),
        leave_out: left,
    });
    assert_eq!(
        h.refused(&Subject::Question(question.id.clone())),
        NOT_WAITING
    );
    // Shown again, a conversation waiting on another question has no plan.
    h.send(Command::OpenConversation);
    assert_eq!(shown(&mut h).0, open);
    assert!(!planning(&mut h));
    // The question still waits for its own answer.
    h.send(Command::AnswerQuestion {
        conversation: open,
        question: question.id,
        answer: Answer::Option(0),
    });
    h.turn_finished();
    let all = h.all();
    assert!(!all.iter().any(|event| matches!(event, Event::Plan(_))));
    h.stop();
}

#[test]
fn either_conversation_is_shown_while_the_interview_goes_on() {
    let rig = Rig::new(vec![
        gated(reply("What is it for?")),
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
    ]);
    let mut h = rig.start();
    let agent = h.open();
    assert!(!planning(&mut h));
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    assert!(planning(&mut h));
    h.say(&creator, "Plan it with me");
    h.next("the interview's turn", &|e| {
        matches!(e, Event::TurnStarted { .. })
    });
    // The Project Agent's conversation, as it was before planning: no turn
    // starts, and the interview's goes on.
    h.send(Command::ShowConversation(Side::Project));
    let (side, _, kind) = shown(&mut h);
    assert_eq!(
        (side, kind),
        (agent.clone(), ConversationKind::ProjectAgent)
    );
    h.rig.reasoner.release();
    h.turn_finished();
    // Back on the interview, what it said meanwhile is all there.
    h.send(Command::ShowConversation(Side::Planning));
    let (side, messages, kind) = shown(&mut h);
    assert_eq!(
        (side, kind),
        (
            creator.clone(),
            ConversationKind::Creator(CreatorMode::NewProject)
        )
    );
    assert_eq!(texts(&messages), ["Plan it with me", "What is it for?"]);
    // Shown twice, it is the same one; and so is the Project Agent's.
    h.send(Command::ShowConversation(Side::Planning));
    assert_eq!(shown(&mut h).0, creator);
    h.send(Command::ShowConversation(Side::Project));
    assert_eq!(shown(&mut h).0, agent);
    // A message for the interview while the other is shown is answered.
    h.say(&creator, "A todo app");
    let question = h.question();
    let posed = parts(&mut h);
    h.send(Command::ShowConversation(Side::Project));
    assert_eq!(shown(&mut h).0, agent);
    // The plan waits: back on it, its parts come with the conversation.
    h.send(Command::ShowConversation(Side::Planning));
    let (side, messages, _) = shown(&mut h);
    assert_eq!(side, creator);
    assert!(messages.iter().any(
        |message| matches!(&message.content, MessageContent::Question(asked) if asked.id == question.id)
    ));
    assert_eq!(parts(&mut h), posed);
    // Showing either started no turn: the interview's two were the user's.
    let all = h.all();
    let turns = all
        .iter()
        .filter(|event| matches!(event, Event::TurnStarted { .. }))
        .count();
    assert_eq!(turns, 2);
    assert_eq!(h.requests(2).len(), 2);
    h.stop();
}

#[test]
fn with_no_interview_the_project_agent_s_side_is_the_open_or_a_fresh_conversation() {
    let unit = Rig::new(Vec::new()).unit();
    // Nothing is open, and nothing is planned.
    unit.service.show_conversation(Side::Planning);
    let events = unit.events();
    assert!(
        matches!(
            events.as_slice(),
            [Event::Refused { subject: Subject::Conversation(_), message }]
                if message == NO_INTERVIEW
        ),
        "{events:?}"
    );
    // Nothing saved either: a fresh conversation with the Project Agent.
    unit.service.show_conversation(Side::Project);
    let opened = |events: &[Event]| match events {
        [
            Event::ConversationOpened {
                conversation,
                kind: ConversationKind::ProjectAgent,
                ..
            },
        ] => conversation.clone(),
        other => unreachable!("{other:?}"),
    };
    let fresh = opened(&unit.events());
    assert_eq!(unit.service.state().current, Some(fresh.clone()));
    // Asked for again, it is the one open.
    unit.service.show_conversation(Side::Project);
    assert_eq!(opened(&unit.events()), fresh);
    assert_eq!(unit.service.state().planning, None);
}

#[test]
fn an_interview_read_back_is_planned_beside_the_latest_project_agent_conversation() {
    let unit = Rig::new(Vec::new()).unit();
    let agent = unit.service.open_conversation();
    unit.service.start_creator(CreatorMode::NewProject);
    let interview = unit.service.state().current.clone().unwrap();
    assert_eq!(
        unit.service.state().planning,
        Some(Planning {
            interview: interview.clone(),
            beside: Some(agent.clone()),
        })
    );
    // A second interview takes its place, beside the same conversation.
    unit.service.start_creator(CreatorMode::NewProject);
    let second = unit.service.state().current.clone().unwrap();
    assert_ne!(second, interview);
    assert_eq!(
        unit.service.state().planning,
        Some(Planning {
            interview: second.clone(),
            beside: Some(agent.clone()),
        })
    );
    unit.events();

    // PolyWright restarts: the interview is the latest conversation.
    let unit = unit.reopened();
    assert_eq!(unit.service.open_conversation(), second);
    let events = unit.events();
    assert!(events.contains(&Event::Planning(true)), "{events:?}");
    assert_eq!(
        unit.service.state().planning,
        Some(Planning {
            interview: second.clone(),
            beside: None,
        })
    );
    // The Project Agent's side is its latest saved conversation, read back.
    unit.service.show_conversation(Side::Project);
    let events = unit.events();
    assert!(
        matches!(
            events.as_slice(),
            [Event::ConversationOpened { conversation, kind: ConversationKind::ProjectAgent, .. }]
                if *conversation == agent
        ),
        "{events:?}"
    );
    assert_eq!(unit.service.state().current, Some(agent.clone()));
    unit.service.show_conversation(Side::Planning);
    assert_eq!(unit.service.state().current, Some(second.clone()));
    assert_eq!(
        unit.service.state().planning,
        Some(Planning {
            interview: second,
            beside: Some(agent),
        })
    );
}
