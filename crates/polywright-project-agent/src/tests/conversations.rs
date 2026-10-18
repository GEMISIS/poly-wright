//! Conversations: opening, reopening, answering, changing assumptions, view
//! actions, the ledger and the workspace.

use chrono::Utc;
use polywright_backend::TurnItem;
use polywright_backend::tools::ASK_USER;
use polywright_core::conversation::{Answer, MessageContent, Question, Role};
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{Command, ConversationId, DecisionId, Event, QuestionId};
use serde_json::json;

use super::support::*;
use crate::conversation::new_message;
use crate::service::fold;
use crate::turn::INTERRUPTED;

fn opened(
    h: &mut Harness,
) -> (
    ConversationId,
    Vec<polywright_core::conversation::Message>,
    bool,
) {
    match h.next("a conversation", &|e| {
        matches!(e, Event::ConversationOpened { .. })
    }) {
        Event::ConversationOpened {
            conversation,
            messages,
            creator,
        } => (conversation, messages, creator),
        other => unreachable!("{other:?}"),
    }
}

fn assumption(id: &str, choice: &str) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId(id.to_string()),
        at: Utc::now(),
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
    let (first, messages, creator) = opened(&mut h);
    assert!(messages.is_empty());
    assert!(!creator);
    h.send(Command::OpenConversation);
    assert_eq!(opened(&mut h).0, first);
    h.send(Command::NewConversation);
    let (second, _, creator) = opened(&mut h);
    assert_ne!(second, first);
    assert!(!creator);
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
        door: Door::TwoWay,
        category: DecisionCategory::Design,
        impact: Impact::Low,
    };
    let user = TurnItem::User {
        text: "Make it pretty".to_string(),
    };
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
            TurnItem::User {
                text: "About your earlier question \"Which colour?\": Blue".to_string()
            },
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
    assert_eq!(h.notice(), "That conversation is not open.");
    h.send(Command::AnswerQuestion {
        conversation: gone,
        question: QuestionId("q".to_string()),
        answer: Answer::Option(0),
    });
    assert_eq!(h.notice(), "That conversation is not open.");
    let conversation = h.open();
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: QuestionId("q_nope".to_string()),
        answer: Answer::Option(0),
    });
    assert_eq!(
        h.notice(),
        "That question is not part of this conversation."
    );
    h.say(&conversation, "Ask me");
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id,
        answer: Answer::Option(5),
    });
    assert_eq!(
        h.notice(),
        "That option does not exist; pick one of the options shown, or answer in your own words."
    );
    h.stop();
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
    h.send(Command::ChangeAssumption {
        conversation,
        decision: DecisionId("dec_nope".to_string()),
        correction: "x".to_string(),
    });
    assert_eq!(h.notice(), "That assumption is not in the decision ledger.");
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
        a2ui: json!({"components": []}),
        accepted,
    }
}

#[test]
fn view_actions_reach_the_open_conversation() {
    let rig = Rig::new(vec![reply("Marked done."), reply("Unknown view.")]);
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest {
            views: vec![view("todos", true)],
        })
        .unwrap();
    let mut h = rig.start();
    h.send(Command::ViewAction {
        view: "todos".to_string(),
        action: "done".to_string(),
        context: json!({}),
    });
    assert_eq!(h.notice(), "Open a conversation before using a view.");
    h.open();
    h.send(Command::ViewAction {
        view: "todos".to_string(),
        action: "done".to_string(),
        context: json!({"id": 3}),
    });
    h.message("the action", &|c| {
        *c == MessageContent::Text {
            text: "[view \"todos view\"] done {\"id\":3}".to_string(),
        }
    });
    h.turn_finished();
    h.send(Command::ViewAction {
        view: "gone".to_string(),
        action: "open".to_string(),
        context: json!(null),
    });
    h.message("the other action", &|c| {
        *c == MessageContent::Text {
            text: "[view \"gone\"] open null".to_string(),
        }
    });
    h.stop();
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
    h.send(Command::AcceptView("zzz".to_string()));
    assert_eq!(h.notice(), "There is no view called \"zzz\".");
    h.send(Command::RemoveView("zzz".to_string()));
    assert_eq!(h.notice(), "There is no view called \"zzz\".");
    h.rig.store.fail.set("save_workspace");
    h.send(Command::RemoveView("a".to_string()));
    assert!(h.notice().starts_with("Could not save the workspace: "));
    h.rig.store.fail.set("load_workspace");
    h.send(Command::AcceptView("a".to_string()));
    assert!(h.notice().starts_with("Could not read the workspace: "));
    h.send(Command::LoadWorkspace);
    assert!(h.notice().starts_with("Could not read the workspace: "));
    assert_eq!(
        h.rig.store.inner.load_workspace().unwrap().views,
        vec![view("a", true)]
    );
    h.stop();
}
