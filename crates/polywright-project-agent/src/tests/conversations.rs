//! Conversations: opening, reopening, answering, changing assumptions, view
//! actions, the ledger and the workspace.

use polywright_backend::TurnItem;
use polywright_backend::tools::ASK_USER;
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{
    Answer, ConversationKind, CreatorMode, MessageContent, Question, Role,
};
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{Command, ConversationId, DecisionId, Event, QuestionId, Subject};
use serde_json::json;

use super::support::*;
use crate::conversation::{ALREADY_SET_UP, new_message};
use crate::service::fold;
use crate::turn::{INTERRUPTED, NO_SUCH_OPTION, NOT_OPEN};

fn opened(
    h: &mut Harness,
) -> (
    ConversationId,
    Vec<polywright_core::conversation::Message>,
    ConversationKind,
) {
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

fn assumption(id: &str, choice: &str) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId(id.to_string()),
        at: Timestamp::now(),
        conversation: None,
        task: None,
        summary: "Test runner".to_string(),
        choice: choice.to_string(),
        rationale: "Built in".to_string(),
        door: Door::TwoWay,
        category: DecisionCategory::Testing,
        impact: Impact::Low,
        decided_by: DecidedBy::Agent,
        status: DecisionStatus::Accepted,
        revert: None,
    }
}

#[test]
fn opening_starts_or_returns_the_open_conversation() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::OpenConversation);
    let (first, messages, kind) = opened(&mut h);
    assert!(messages.is_empty());
    assert_eq!(kind, ConversationKind::ProjectAgent);
    h.send(Command::OpenConversation);
    assert_eq!(opened(&mut h).0, first);
    h.send(Command::NewConversation);
    let (second, _, kind) = opened(&mut h);
    assert_ne!(second, first);
    assert_eq!(kind, ConversationKind::ProjectAgent);
    h.send(Command::OpenConversation);
    assert_eq!(opened(&mut h).0, second);
    h.stop();
}

#[test]
fn a_saved_conversation_reopens_and_an_old_question_can_still_be_answered() {
    let rig = Rig::new(vec![reply("Blue, then.")]);
    let id = ConversationId("conv_saved".to_string());
    let question = Question {
        id: QuestionId("q_old".to_string()),
        prompt: "Which colour?".to_string(),
        options: Vec::new(),
        recommended: None,
        allow_free_text: true,
        long_answer: false,
        door: Door::TwoWay,
        category: DecisionCategory::Design,
        impact: Impact::Low,
    };
    let user = TurnItem::user("Make it pretty".to_string());
    let asked = call("c_old", ASK_USER, json!({}));
    for record in [
        TranscriptRecord::Message {
            message: new_message(
                Role::User,
                MessageContent::Text {
                    text: "Make it pretty".to_string(),
                },
            ),
        },
        TranscriptRecord::ModelItems {
            items: vec![
                serde_json::to_value(&user).unwrap(),
                serde_json::to_value(&asked).unwrap(),
            ],
        },
        TranscriptRecord::Message {
            message: new_message(Role::Agent, MessageContent::Question(question.clone())),
        },
    ] {
        rig.store.inner.append_transcript(&id, &record).unwrap();
    }
    let mut h = rig.start();
    h.send(Command::OpenConversation);
    let (conversation, messages, _) = opened(&mut h);
    assert_eq!(conversation, id);
    assert_eq!(messages.len(), 2);
    h.send(Command::AnswerQuestion {
        conversation: id.clone(),
        question: question.id.clone(),
        answer: Answer::Text("Blue".to_string()),
    });
    h.message("the answer", &|c| {
        matches!(c, MessageContent::Answer { .. })
    });
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Blue, then.".to_string(),
        }
    });
    let history = &h.requests(1)[0].history;
    assert_eq!(
        history,
        &vec![
            user,
            asked,
            TurnItem::ToolResult {
                id: "c_old".to_string(),
                output: INTERRUPTED.to_string(),
                is_error: true
            },
            TurnItem::user("About your earlier question \"Which colour?\": Blue".to_string()),
        ]
    );
    h.stop();
}

#[test]
fn an_unreadable_last_conversation_starts_a_new_one() {
    let rig = Rig::new(Vec::new());
    let old = ConversationId("conv_old".to_string());
    let record = TranscriptRecord::Message {
        message: new_message(
            Role::User,
            MessageContent::Text {
                text: "hi".to_string(),
            },
        ),
    };
    rig.store.inner.append_transcript(&old, &record).unwrap();
    rig.store.fail.set("load_transcript");
    let mut h = rig.start();
    h.send(Command::OpenConversation);
    assert!(
        h.notice()
            .starts_with("Could not read the last conversation (")
    );
    let (conversation, messages, _) = opened(&mut h);
    assert_ne!(conversation, old);
    assert!(messages.is_empty());
    h.stop();
}

#[test]
fn commands_for_conversations_and_questions_that_are_not_there_are_refused() {
    let mut h = Rig::new(vec![calls(vec![call("q", ASK_USER, ask_args("Which?"))])]).start();
    let gone = ConversationId("conv_gone".to_string());
    h.say(&gone, "hello?");
    assert_eq!(h.notice(), NOT_OPEN);
    assert_eq!(h.refused(&Subject::Conversation(gone.clone())), NOT_OPEN);
    let asked = QuestionId("q".to_string());
    h.send(Command::AnswerQuestion {
        conversation: gone.clone(),
        question: asked.clone(),
        answer: Answer::Option(0),
    });
    assert_eq!(h.notice(), NOT_OPEN);
    assert_eq!(h.refused(&Subject::Question(asked)), NOT_OPEN);
    let conversation = h.open();
    let nope = QuestionId("q_nope".to_string());
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: nope.clone(),
        answer: Answer::Option(0),
    });
    assert_eq!(
        h.notice(),
        "That question is not part of this conversation."
    );
    assert_eq!(
        h.refused(&Subject::Question(nope)),
        "That question is not part of this conversation."
    );
    h.say(&conversation, "Ask me");
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id.clone(),
        answer: Answer::Option(5),
    });
    assert_eq!(h.notice(), NO_SUCH_OPTION);
    assert_eq!(h.refused(&Subject::Question(question.id)), NO_SUCH_OPTION);
    // An assumption changed in a conversation that is not open is refused
    // before anything is superseded.
    let decision = DecisionId("dec_1".to_string());
    h.send(Command::ChangeAssumption {
        conversation: gone,
        decision: decision.clone(),
        correction: "x".to_string(),
    });
    assert_eq!(h.notice(), NOT_OPEN);
    assert_eq!(h.refused(&Subject::Decision(decision)), NOT_OPEN);
    assert_eq!(h.count(&|e| matches!(e, Event::DecisionRecorded(_))), 0);
    h.stop();
}

#[test]
fn every_conversation_starts_by_saying_whether_it_is_the_creators() {
    let mut h = Rig::new(Vec::new()).start();
    let first = h.open();
    h.send(Command::NewConversation);
    let (second, _, _) = opened(&mut h);
    for id in [&first, &second] {
        assert_eq!(
            h.rig.store.transcript(id),
            vec![TranscriptRecord::opened(ConversationKind::ProjectAgent)]
        );
    }
    h.stop();
}

#[test]
fn reopening_the_creators_interview_restores_it() {
    let rig = Rig::new(vec![reply("Tell me more.")]);
    let id = ConversationId("conv_interview".to_string());
    for record in [
        // Written before the creator had modes.
        TranscriptRecord::Opened {
            creator: true,
            mode: None,
            proposal: false,
        },
        TranscriptRecord::Message {
            message: new_message(
                Role::User,
                MessageContent::Text {
                    text: "A todo app".to_string(),
                },
            ),
        },
    ] {
        rig.store.inner.append_transcript(&id, &record).unwrap();
    }
    let mut h = rig.start();
    h.send(Command::OpenConversation);
    let (conversation, messages, kind) = opened(&mut h);
    assert_eq!(
        (conversation.clone(), messages.len(), kind),
        (id, 1, ConversationKind::Creator(CreatorMode::NewProject))
    );
    h.say(&conversation, "With tags");
    h.turn_finished();
    assert!(
        h.requests(1)[0]
            .instructions
            .starts_with("You are the Project Creator.")
    );
    h.stop();
}

#[test]
fn the_creator_is_refused_once_the_project_is_set_up() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::StartCreator(CreatorMode::ExistingProject));
    let (conversation, _, kind) = opened(&mut h);
    assert_eq!(kind, ConversationKind::ProjectAgent);
    assert_eq!(
        h.refused(&Subject::Conversation(conversation)),
        ALREADY_SET_UP
    );
    h.stop();
}

#[test]
fn a_new_project_with_its_state_can_be_planned_once() {
    // A project made a moment ago has its `.polywright/` from the start.
    let unit = Rig::new(Vec::new()).unit();
    unit.service.start_creator(CreatorMode::NewProject);
    let opened = |events: &[Event]| -> Vec<ConversationKind> {
        events
            .iter()
            .filter_map(|event| match event {
                Event::ConversationOpened { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        opened(&unit.events()),
        [ConversationKind::Creator(CreatorMode::NewProject)]
    );
    // Once it was planned, it is set up: the Project Agent's it is.
    let record = super::resume::record(CreatorMode::NewProject, &[]);
    unit.service.begin_record(record);
    unit.service.start_creator(CreatorMode::NewProject);
    let events = unit.events();
    assert_eq!(
        opened(&events).last(),
        Some(&ConversationKind::Creator(CreatorMode::NewProject))
    );
    assert!(
        events.iter().any(
            |event| matches!(event, Event::Refused { message, .. } if message == ALREADY_SET_UP)
        )
    );
}

#[test]
fn changing_an_assumption_supersedes_it_and_tells_the_agent() {
    let rig = Rig::new(vec![reply("Switching to vitest.")]);
    rig.store
        .inner
        .append_decision(&assumption("dec_1", "Use node:test"))
        .unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.send(Command::ChangeAssumption {
        conversation: conversation.clone(),
        decision: DecisionId("dec_1".to_string()),
        correction: "use vitest".to_string(),
    });
    match h.next("the superseded record", &|e| {
        matches!(e, Event::DecisionRecorded(_))
    }) {
        Event::DecisionRecorded(record) => {
            assert_eq!(
                (record.id.0.as_str(), record.status),
                ("dec_1", DecisionStatus::Superseded)
            );
        }
        other => unreachable!("{other:?}"),
    }
    h.message("the change", &|c| {
        *c == MessageContent::Text {
            text: "Change to the assumption \"Use node:test\": use vitest".to_string(),
        }
    });
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Switching to vitest.".to_string(),
        }
    });
    h.send(Command::LoadDecisions);
    match h.next("the ledger", &|e| matches!(e, Event::Decisions(_))) {
        Event::Decisions(ledger) => {
            assert_eq!(ledger.len(), 1);
            assert_eq!(ledger[0].status, DecisionStatus::Superseded);
        }
        other => unreachable!("{other:?}"),
    }
    let nope = DecisionId("dec_nope".to_string());
    h.send(Command::ChangeAssumption {
        conversation,
        decision: nope.clone(),
        correction: "x".to_string(),
    });
    assert_eq!(h.notice(), "That assumption is not in the decision ledger.");
    assert_eq!(
        h.refused(&Subject::Decision(nope)),
        "That assumption is not in the decision ledger."
    );
    h.rig.store.fail.set("load_decisions");
    h.send(Command::LoadDecisions);
    assert!(
        h.notice()
            .starts_with("Could not read the decision ledger: ")
    );
    assert_eq!(
        h.next("an empty ledger", &|e| matches!(e, Event::Decisions(_))),
        Event::Decisions(Vec::new())
    );
    h.stop();
}

#[test]
fn the_ledger_folds_to_each_decisions_latest_record() {
    let mut changed = assumption("a", "second");
    changed.status = DecisionStatus::Superseded;
    let other = assumption("b", "other");
    let folded = fold(vec![
        assumption("a", "first"),
        other.clone(),
        changed.clone(),
    ]);
    assert_eq!(folded, vec![changed, other]);
}

fn view(id: &str, accepted: bool) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: format!("{id} view"),
        description: String::new(),
        doc: json!({"components": []}),
        accepted,
        storage: Default::default(),
        error: None,
    }
}

#[test]
fn views_are_accepted_and_removed() {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest {
            views: vec![view("a", false), view("b", false)],
        })
        .unwrap();
    let mut h = rig.start();
    let workspace =
        |h: &mut Harness| match h.next("the workspace", &|e| matches!(e, Event::Workspace(_))) {
            Event::Workspace(workspace) => workspace,
            other => unreachable!("{other:?}"),
        };
    h.send(Command::LoadWorkspace);
    assert_eq!(workspace(&mut h).views.len(), 2);
    h.send(Command::AcceptView("a".to_string()));
    assert_eq!(
        workspace(&mut h).views,
        vec![view("a", true), view("b", false)]
    );
    h.send(Command::RemoveView("b".to_string()));
    assert_eq!(workspace(&mut h).views, vec![view("a", true)]);
    let zzz = Subject::View("zzz".to_string());
    h.send(Command::AcceptView("zzz".to_string()));
    // The workspace as it stands comes first, so the refusal is never read
    // as the view waiting again.
    assert_eq!(workspace(&mut h).views, vec![view("a", true)]);
    assert_eq!(h.notice(), "There is no view called \"zzz\".");
    assert_eq!(h.refused(&zzz), "There is no view called \"zzz\".");
    h.send(Command::RemoveView("zzz".to_string()));
    assert_eq!(h.notice(), "There is no view called \"zzz\".");
    assert_eq!(h.refused(&zzz), "There is no view called \"zzz\".");
    let a = Subject::View("a".to_string());
    h.rig.store.fail.set("save_workspace");
    h.send(Command::RemoveView("a".to_string()));
    assert!(h.notice().starts_with("Could not save the workspace: "));
    assert!(h.refused(&a).starts_with("Could not save the workspace: "));
    h.rig.store.fail.set("load_workspace");
    h.send(Command::AcceptView("a".to_string()));
    assert!(h.notice().starts_with("Could not read the workspace: "));
    assert!(h.refused(&a).starts_with("Could not read the workspace: "));
    h.send(Command::LoadWorkspace);
    assert!(h.notice().starts_with("Could not read the workspace: "));
    assert_eq!(
        h.rig.store.inner.load_workspace().unwrap().views,
        vec![view("a", true)]
    );
    h.stop();
}
