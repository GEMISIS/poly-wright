//! What a plan keeps beyond the session and the conversation it was asked
//! in: the agents the user left out of it, known to everything that reads
//! the accepted work; a plan asked before PolyWright restarted, waiting
//! again; and the Project Agent's conversation the user had beside the
//! interview, carried on in once the interview ends.

use polywright_backend::TurnItem;
use polywright_backend::tools::{ASK_USER, PROPOSE_PROJECT};
use polywright_core::conversation::{
    Answer, ConversationKind, CreatorMode, Message, MessageContent, Question, Role,
};
use polywright_core::creation::AgentOutcome;
use polywright_core::plan::{LeftOut, PlanParts};
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::worker::{CreationStep, StepState};
use polywright_core::{ConversationId, Event};
use serde_json::{Value, json};

use super::creator::{progress, proposal};
use super::support::*;
use crate::conversation::{Conversation, Queued, new_message, tool_result};
use crate::creator::{Proposal, SET_UP, project_question};
use crate::planning::{NOT_WAITING, Planning, plan_parts, waiting_plan};
use crate::setup_agents::{NOT_FAILED, saved_notice};
use crate::turn::INTERRUPTED;

/// A plan with two agents, a step of its workflow for each, and a live
/// view of the app it scaffolds.
fn plan() -> Value {
    let mut plan = proposal();
    plan["agents"] = json!([
        {"id": "artist", "name": "Artist", "purpose": "Draws the icons.", "why": "It draws."},
        {"id": "writer", "name": "Writer", "purpose": "Writes the copy.", "why": "It writes."}
    ]);
    plan["workflow"] = json!([
        {"step": "draw the icons", "by": "agent", "who": "artist"},
        {"step": "write the copy", "by": "agent", "who": "writer"}
    ]);
    plan["live_view"] = json!("The app, run with `npm start`, in JavaScript.");
    plan
}

/// The plan without `agents` (by id) and without its starting files, so
/// the interview ends as soon as it is accepted.
fn without(agents: &[&str]) -> LeftOut {
    LeftOut {
        agents: agents.iter().map(|id| (*id).to_string()).collect(),
        starting_files: true,
        live_view: false,
    }
}

/// Start an interview and have it propose [`plan`]: the interview, the
/// plan's question, and its parts as they were posed.
fn planned(unit: &Unit) -> (ConversationId, Question, PlanParts) {
    unit.service.start_creator(CreatorMode::NewProject);
    let creator = unit.service.state().current.clone().unwrap();
    let said = "A todo app".to_string();
    unit.service.send_message(&creator, said, None, None);
    let events = unit.events();
    let question = events.iter().find_map(question_of).unwrap();
    (creator, question, posed(&events).remove(0))
}

/// The plans' parts sent among `events`, in order.
fn posed(events: &[Event]) -> Vec<PlanParts> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Plan(parts) => Some(parts.clone()),
            _ => None,
        })
        .collect()
}

/// The conversations shown among `events`, each with its messages.
fn shown(events: &[Event]) -> Vec<(ConversationId, Vec<Message>)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::ConversationOpened {
                conversation,
                messages,
                ..
            } => Some((conversation.clone(), messages.clone())),
            _ => None,
        })
        .collect()
}

/// How many turns started among `events`.
fn turns(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, Event::TurnStarted { .. }))
        .count()
}

/// What was refused among `events`, in words.
fn refusals(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Refused { message, .. } => Some(message.clone()),
            _ => None,
        })
        .collect()
}

/// The texts and notices among `messages`, in order.
fn words(messages: &[Message]) -> Vec<String> {
    messages
        .iter()
        .filter_map(|message| match &message.content {
            MessageContent::Text { text } | MessageContent::Notice { text, .. } => {
                Some(text.clone())
            }
            _ => None,
        })
        .collect()
}

/// The result the call `call` got in the saved conversation `id`.
fn result(unit: &Unit, id: &ConversationId, call: &str) -> Option<(String, bool)> {
    let history = crate::context::history(&unit.rig.store.transcript(id));
    history.into_iter().find_map(|item| match item {
        TurnItem::ToolResult {
            id,
            output,
            is_error,
        } if id == call => Some((output, is_error)),
        _ => None,
    })
}

/// Model items as a transcript keeps them.
fn kept(items: &[TurnItem]) -> TranscriptRecord {
    let items = items.iter().map(|item| serde_json::to_value(item).unwrap());
    TranscriptRecord::ModelItems {
        items: items.collect(),
    }
}

/// A message as a transcript keeps it.
fn message(role: Role, content: MessageContent) -> TranscriptRecord {
    TranscriptRecord::Message {
        message: new_message(role, content),
    }
}

#[test]
fn a_plan_accepted_without_an_agent_sets_up_the_others_and_says_it_is_not_wanted() {
    let unit = Rig::new(vec![calls(vec![call("p", PROPOSE_PROJECT, plan())])]).unit();
    let (creator, question, _) = planned(&unit);
    unit.service
        .accept_plan(&creator, &question.id, &without(&["artist"]));
    let events = unit.events();
    assert_eq!(refusals(&events), Vec::<String>::new());
    // Only the agent the user kept is designed.
    let started = unit.rig.backend.wait_started(1);
    let titles: Vec<&str> = started.iter().map(|task| task.title.as_str()).collect();
    assert_eq!(titles, ["Design the Writer agent"]);
    assert_eq!(unit.service.state().tasks.len(), 1);
    // The record keeps the one left out apart: it is no agent of setting
    // up, so the Agents step neither counts it nor offers to try it again.
    let record = unit.rig.store.load_creation().unwrap().unwrap();
    let work = record.accepted.clone().unwrap();
    assert_eq!(work.agents, ["writer"]);
    assert_eq!(work.left_out, ["artist"]);
    assert_eq!(work.steps.len(), 2, "its step is kept");
    assert_eq!(record.agents.keys().collect::<Vec<_>>(), ["writer"]);
    let agents = record.step(CreationStep::Agents).unwrap();
    assert_eq!(agents.state, StepState::Running);
    assert_eq!(
        agents.detail.as_deref(),
        Some("0 of 1 made; still designing Writer")
    );
    assert!(agents.retries.is_empty());
    // The words kept beside the work say so too, and whoever reads the
    // workflow hears it of the step it was to do.
    let said = "by the agent artist (not wanted: left out of the plan)";
    assert!(record.workflow.unwrap().contains(said));
    assert_eq!(
        unit.service.workflow_input(),
        "- draw the icons:  -> , by the agent artist (not wanted: left out of the plan)\n\
         - write the copy:  -> , by the agent writer\n\
         - writer (Writer): consumes none named; produces none named (being set up): Writes \
         the copy."
    );
    // Made, the other is the step's only agent: nothing failed.
    unit.service.agent_came_out("writer", AgentOutcome::Made);
    let events = unit.events();
    let agents = progress(&events);
    let agents = agents
        .iter()
        .rfind(|known| known.step == CreationStep::Agents)
        .unwrap();
    assert_eq!(agents.state, StepState::Done);
    assert_eq!(agents.detail.as_deref(), Some("1 agent"));
    assert!(agents.retries.is_empty());
    // There is nothing of the one left out to try again.
    unit.service.retry_setup_agent("artist");
    assert_eq!(refusals(&unit.events()), [NOT_FAILED]);
}

#[test]
fn a_plan_read_back_waits_only_when_what_is_saved_says_plainly_which() {
    let mode = CreatorMode::NewProject;
    let kind = ConversationKind::Creator(mode);
    let whole = Proposal::new(serde_json::from_value(plan()).unwrap(), mode);
    let question = project_question(&whole, "");
    let asked = message(Role::Agent, MessageContent::Question(question.clone()));
    let text = |text: &str| MessageContent::Text {
        text: text.to_string(),
    };
    let saved = vec![
        TranscriptRecord::opened(kind),
        message(Role::User, text("A todo app")),
        kept(&[call("p", PROPOSE_PROJECT, plan())]),
        asked.clone(),
    ];
    // The call has no result and its question no answer: it waits, with
    // the proposal the call made.
    let read = Conversation::reopened(saved.clone());
    assert_eq!(read.kind, kind);
    assert_eq!(read.plan(), Some(plan_parts(&question, &whole)));
    assert_eq!(read.outstanding[0].call, "p");
    let waits = read.outstanding[0].asked.as_ref().unwrap();
    assert_eq!(waits.from, None);
    assert!(read.running.is_none() && read.queue.is_empty() && !read.resume);
    // Asked from a panel, it is that panel's question again.
    let mut panel = saved.clone();
    panel[1] = TranscriptRecord::Message {
        message: Message {
            panel: Some("board".to_string()),
            ..new_message(Role::User, text("A todo app"))
        },
    };
    let read = waiting_plan(kind, &panel).unwrap();
    assert_eq!(read.asked.unwrap().from.as_deref(), Some("board"));
    // The existing-project creator's plan is its own.
    let existing = ConversationKind::Creator(CreatorMode::ExistingProject);
    let read = waiting_plan(existing, &saved).unwrap();
    assert!(!plan_parts(&question, &whole_of(&read)).starting_files);

    // No interview: the Project Agent's conversation waits on nothing.
    assert!(waiting_plan(ConversationKind::ProjectAgent, &saved).is_none());
    // Answered: accepted, its setup was under way, and is picked up there.
    let mut answered = saved.clone();
    answered.push(message(
        Role::User,
        MessageContent::Answer {
            question: question.id.clone(),
            answer: Answer::Option(0),
        },
    ));
    assert!(waiting_plan(kind, &answered).is_none());
    // Its call has its result: nothing is open.
    let mut closed = saved.clone();
    closed.push(kept(&[tool_result("p", "Changed.".to_string(), false)]));
    assert!(waiting_plan(kind, &closed).is_none());
    // Another call is open beside it: the next turn closes both.
    let mut beside = saved.clone();
    beside.insert(2, kept(&[call("q", ASK_USER, ask_args("Which?"))]));
    assert!(waiting_plan(kind, &beside).is_none());
    // The open call is another tool's.
    let mut other = saved.clone();
    other[2] = kept(&[call("p", ASK_USER, ask_args("Which?"))]);
    assert!(waiting_plan(kind, &other).is_none());
    // PolyWright closed before the question was shown.
    assert!(waiting_plan(kind, &saved[..3]).is_none());
    // Two questions wait after it: which is the plan's can't be told.
    let mut two = saved.clone();
    let second = project_question(&whole, "");
    two.push(message(Role::Agent, MessageContent::Question(second)));
    assert!(waiting_plan(kind, &two).is_none());
    // A question from before the call is not the plan's.
    let mut before = saved[..3].to_vec();
    before.insert(1, asked);
    assert!(waiting_plan(kind, &before).is_none());
    // Arguments that no longer read as a proposal.
    let mut unreadable = saved.clone();
    unreadable[2] = kept(&[call("p", PROPOSE_PROJECT, json!({"name": 1}))]);
    assert!(waiting_plan(kind, &unreadable).is_none());
    assert!(Conversation::reopened(unreadable).outstanding.is_empty());
}

/// The proposal the waiting call `read` holds.
fn whole_of(read: &crate::conversation::Outstanding) -> Proposal {
    match &read.asked.as_ref().unwrap().purpose {
        crate::conversation::Purpose::Create(proposal) => proposal.clone(),
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn a_plan_asked_before_a_restart_waits_again_and_is_accepted_with_a_part_left_out() {
    let unit = Rig::new(vec![calls(vec![call("p", PROPOSE_PROJECT, plan())])]).unit();
    let (creator, question, parts) = planned(&unit);

    // PolyWright restarts: the interview is read back from what was saved.
    let unit = unit.reopened();
    assert_eq!(unit.service.open_conversation(), creator);
    let events = unit.events();
    // Its plan waits as it did, with its parts; opening it started no
    // turn and no work.
    assert_eq!(shown(&events)[0].0, creator);
    assert_eq!(posed(&events), std::slice::from_ref(&parts));
    assert!(events.contains(&Event::Planning(true)), "{events:?}");
    assert_eq!(turns(&events), 0);
    assert_eq!(unit.rig.reasoner.request_count(), 1);
    assert!(unit.service.state().tasks.is_empty());
    assert_eq!(unit.rig.store.load_creation().unwrap(), None);
    assert_eq!(result(&unit, &creator, "p"), None);
    // Shown again, they come again.
    unit.service
        .show_conversation(polywright_core::plan::Side::Planning);
    assert_eq!(posed(&unit.events()), [parts]);

    // Accepted without one of its agents: set up as in the session that
    // asked, with no model turn to propose it again.
    unit.service
        .accept_plan(&creator, &question.id, &without(&["artist"]));
    let events = unit.events();
    assert_eq!(refusals(&events), Vec::<String>::new());
    assert_eq!(turns(&events), 0);
    assert_eq!(unit.rig.reasoner.request_count(), 1);
    let record = unit.rig.store.load_creation().unwrap().unwrap();
    assert_eq!(record.call, "p");
    let work = record.accepted.unwrap();
    assert_eq!(
        (work.agents, work.left_out),
        (vec!["writer".to_string()], vec!["artist".to_string()])
    );
    assert_eq!(unit.rig.backend.wait_started(1).len(), 1);
    // The call got the answer's result: it was never closed as interrupted.
    assert_eq!(
        result(&unit, &creator, "p"),
        Some((SET_UP.to_string(), false))
    );
    assert!(events.contains(&Event::Planning(false)), "{events:?}");
}

#[test]
fn a_plan_read_back_is_changed_or_answered_in_words_as_it_was_before() {
    let steps = vec![calls(vec![call("p", PROPOSE_PROJECT, plan())])];
    let unit = Rig::new(steps).unit();
    let (creator, question, _) = planned(&unit);
    let unit = unit.reopened();
    assert_eq!(unit.service.open_conversation(), creator);
    unit.events();
    // "Change something" answers the call, and the creator's turn follows.
    unit.rig.reasoner.push(reply("What should change?"));
    let change = Answer::Option(1);
    unit.service
        .answer_question(&creator, &question.id, &change);
    let events = unit.events();
    assert_eq!(turns(&events), 1);
    let (said, failed) = result(&unit, &creator, "p").unwrap();
    assert_eq!(said, "The user wants to change something: Change something");
    assert!(!failed);
    // Answered, it is no plan any more: parts can't be left out of it.
    unit.service
        .accept_plan(&creator, &question.id, &without(&[]));
    assert_eq!(refusals(&unit.events()), [NOT_WAITING]);

    // Words written while a plan read back waits answer it the same way.
    let steps = vec![calls(vec![call("p", PROPOSE_PROJECT, plan())])];
    let unit = Rig::new(steps).unit();
    let (creator, _, _) = planned(&unit);
    let unit = unit.reopened();
    assert_eq!(unit.service.open_conversation(), creator);
    unit.rig.reasoner.push(reply("Without it, then."));
    let said = "No live view, please".to_string();
    unit.service.send_message(&creator, said, None, None);
    unit.events();
    let (said, failed) = result(&unit, &creator, "p").unwrap();
    assert!(
        said.ends_with("wrote instead: No live view, please"),
        "{said}"
    );
    assert!(!failed);
    assert_ne!(said, INTERRUPTED);
}

#[test]
fn the_interview_ends_in_the_conversation_the_user_had_beside_it() {
    let unit = Rig::new(vec![
        reply("Hi."),
        calls(vec![call("p", PROPOSE_PROJECT, plan())]),
        reply("Dark mode: noted."),
    ])
    .unit();
    let agent = unit.service.open_conversation();
    unit.service
        .send_message(&agent, "Hello".to_string(), None, None);
    unit.events();
    let (creator, question, _) = planned(&unit);
    let beside = Planning {
        interview: creator.clone(),
        beside: Some(agent.clone()),
    };
    assert_eq!(unit.service.state().planning, Some(beside));
    // Words the user sent the interview that it never took up.
    let late = Queued::user("And a dark mode".to_string(), Vec::new());
    crate::turn::conversation(&mut unit.service.state(), &creator)
        .queue
        .push_back(late);

    unit.service
        .accept_plan(&creator, &question.id, &without(&["artist", "writer"]));
    let events = unit.events();
    // The conversation they had opens again, its history whole, with the
    // notice and the words carried from the interview after it.
    let (opened, messages) = shown(&events).remove(0);
    assert_eq!(opened, agent);
    assert_eq!(
        words(&messages),
        ["Hello", "Hi.", &saved_notice("Todo"), "And a dark mode"]
    );
    assert!(events.contains(&Event::Planning(false)), "{events:?}");
    let state = unit.service.state();
    assert_eq!(state.current, Some(agent.clone()));
    assert_eq!(state.planning, None);
    assert_eq!(state.conversations.len(), 2, "no third conversation");
    drop(state);
    // It is the setup's conversation: the record names it, setting up
    // ends in it, and what the interview queued is answered there, with
    // what was said before still in the model's history.
    let record = unit.rig.store.load_creation().unwrap().unwrap();
    assert_eq!(record.agent, Some(agent.clone()));
    let finished = events.iter().find_map(|event| match event {
        Event::CreationFinished { conversation, .. } => Some(conversation.clone()),
        _ => None,
    });
    assert_eq!(finished, Some(agent.clone()));
    let saved = unit.rig.store.list_conversations().unwrap();
    assert_eq!(saved.len(), 2, "{saved:?}");
    let request = unit.rig.reasoner.requests().pop().unwrap();
    let said: Vec<&str> = request
        .history
        .iter()
        .filter_map(|item| match item {
            TurnItem::User { text, .. } | TurnItem::Agent { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(said, ["Hello", "Hi.", "And a dark mode"]);
    let after = words(&crate::context::messages(
        &unit.rig.store.transcript(&agent),
    ));
    assert!(after.iter().any(|text| text == "Dark mode: noted."));
    let set_up = |text: &String| text.starts_with("Todo is set up.");
    assert!(after.iter().any(set_up), "{after:?}");
}

#[test]
fn the_interview_ends_in_a_fresh_conversation_when_the_one_beside_it_is_busy() {
    let unit = Rig::new(vec![
        calls(vec![call("q", ASK_USER, ask_args("Which?"))]),
        calls(vec![call("p", PROPOSE_PROJECT, plan())]),
        reply("Right."),
    ])
    .unit();
    let agent = unit.service.open_conversation();
    unit.service
        .send_message(&agent, "Hello".to_string(), None, None);
    let events = unit.events();
    let which = events.iter().find_map(question_of).unwrap();
    let (creator, question, _) = planned(&unit);
    // Another interview's end takes nothing from beside this one.
    let other = ConversationId("conv_other".to_string());
    let mut state = unit.service.state();
    assert!(unit.service.take_beside(&mut state, &other).is_none());
    assert_eq!(state.conversations.len(), 2);
    drop(state);

    unit.service
        .accept_plan(&creator, &question.id, &without(&["artist", "writer"]));
    let events = unit.events();
    // A question waits in the one beside it: it is left as it is.
    let (fresh, messages) = shown(&events).remove(0);
    assert_ne!(fresh, agent);
    assert_eq!(words(&messages), [saved_notice("Todo")]);
    let record = unit.rig.store.load_creation().unwrap().unwrap();
    assert_eq!(record.agent, Some(fresh.clone()));
    let state = unit.service.state();
    assert_eq!(state.current, Some(fresh));
    assert_eq!(state.conversations.len(), 3);
    assert_eq!(state.conversations[&agent].outstanding.len(), 1);
    assert!(state.conversations[&agent].generation.is_none());
    drop(state);
    // Its question is still its own to answer.
    unit.service
        .answer_question(&agent, &which.id, &Answer::Option(0));
    let events = unit.events();
    assert_eq!(turns(&events), 1);
    assert_eq!(refusals(&events), Vec::<String>::new());
}
