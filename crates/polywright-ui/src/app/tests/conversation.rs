//! The conversation in the drawer: messages, Markdown, the streaming turn,
//! the composer, questions and assumptions.

use eframe::egui::accesskit::Role;
use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::NodeT;
use polywright_core::conversation::{
    Answer, ConversationKind, CreatorMode, MessageContent, Role as Who,
};
use polywright_core::decision::{DecisionStatus, Door, Impact};
use polywright_core::{Command, ConversationId, DecisionId, Event, QuestionId, TurnId};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::{conv, decision, message, question, ready_report, text};
use crate::views::conversation::{EMPTY_TEXT, HISTORY_PAGE};

/// A rig whose conversation opened with `messages`.
pub(crate) fn rig_with(messages: Vec<polywright_core::conversation::Message>) -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(ready_report(), messages);
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig
}

fn turn() -> TurnId {
    TurnId("turn_1".to_string())
}

fn send(text: &str) -> Command {
    Command::SendMessage {
        conversation: conv(),
        text: text.to_string(),
        panel: None,
    }
}

impl Rig {
    pub(crate) fn compose(&mut self, text: &str) {
        self.type_into(Role::MultilineTextInput, "Message", text);
    }
}

#[test]
fn an_empty_conversation_invites_a_first_message() {
    let _trace = tracing_guard();
    let rig = rig_with(Vec::new());
    assert!(rig.has_label("Ask the Project Agent"));
    assert!(rig.has_label(EMPTY_TEXT));
    assert!(!rig.has_label("Stop"));
    assert!(
        rig.control("Send").accesskit_node().is_disabled(),
        "nothing to send"
    );
}

#[test]
fn messages_draw_with_markdown() {
    let _trace = tracing_guard();
    let reply = "# Plan\nI read `app.js` and **styles.css**.\n\n- add variables\n1. toggle\n\n```\nlet x = 1;\n```";
    let rig = rig_with(vec![
        text(Who::User, "Add a dark mode."),
        text(Who::Agent, reply),
        text(Who::System, "Conversation resumed."),
    ]);
    assert!(rig.has_label("Add a dark mode."));
    assert!(rig.has_label("You"));
    assert!(rig.has_label("Plan"));
    assert!(rig.has_label("I read app.js and styles.css."));
    assert!(rig.has_label("- add variables"));
    assert!(rig.has_label("1. toggle"));
    assert!(rig.has_label("let x = 1;"));
    assert!(rig.has_label("Conversation resumed."));
    assert!(!rig.has_label(EMPTY_TEXT));
}

#[test]
fn enter_sends_shows_it_pending_and_the_echo_settles_it() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.compose("  Add a footer  ");
    rig.harness.key_press(Key::Enter);
    rig.harness.step();
    rig.harness.step();
    assert_eq!(rig.commands(), [send("Add a footer")]);
    assert!(rig.played().is_empty(), "sending is silent");
    assert!(rig.has_label("Sending…"));
    assert_eq!(rig.project_screen().ui_state.composer, "");

    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: text(Who::User, "Add a footer"),
    });
    rig.harness.run();
    assert!(!rig.has_label("Sending…"));
    assert!(rig.has_label("Add a footer"));
}

#[test]
fn shift_enter_starts_a_line_and_send_sends_it_all() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.compose("one");
    rig.harness
        .key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    rig.harness.step();
    rig.compose("two");
    assert!(rig.commands().is_empty());
    rig.click("Send");
    assert_eq!(rig.commands(), [send("one\ntwo")]);
}

#[test]
fn an_empty_message_is_not_sent() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.compose("   ");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert!(rig.commands().is_empty());
}

#[test]
fn a_turn_shows_its_thinking_streams_its_reply_and_can_be_stopped() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.emit(Event::TurnStarted {
        conversation: conv(),
        turn: turn(),
    });
    rig.harness.step();
    assert!(rig.has_label("Thinking…"));
    assert!(!rig.has_label("Show reasoning"), "nothing to show yet");

    rig.emit(Event::ThinkingDelta {
        conversation: conv(),
        turn: turn(),
        text: "Reading app.js\nChecking the header".to_string(),
    });
    rig.emit(Event::ReplyDelta {
        conversation: conv(),
        turn: turn(),
        text: "While the coder works".to_string(),
    });
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label("Checking the header"));
    assert!(rig.has_label("While the coder works"));
    rig.click("Show reasoning");
    assert!(rig.has_label("Reading app.js\nChecking the header"));

    // Writing during a turn queues the message.
    rig.compose("And a footer");
    rig.harness.key_press(Key::Enter);
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label("Queued: sent when the Project Agent is ready"));

    rig.click("Stop");
    let commands = rig.commands();
    assert_eq!(commands, [send("And a footer"), Command::StopTurn(conv())]);
    assert_eq!(
        rig.label_count("Stopping…"),
        2,
        "in the list and the composer"
    );

    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: text(Who::Agent, "While the coder works, I will wait."),
    });
    rig.emit(Event::TurnFinished {
        conversation: conv(),
        turn: turn(),
    });
    rig.harness.run();
    assert!(rig.has_label("While the coder works, I will wait."));
    assert!(!rig.has_label("Stop"));
    assert!(!rig.has_label("Checking the header"));
}

#[test]
fn messages_written_before_the_conversation_opens_are_sent_when_it_does() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    assert!(rig.has_label("Opening the conversation…"));
    rig.compose("Hello");
    rig.click("Send");
    assert!(rig.has_label("Waiting for the conversation to open"));
    assert!(rig.commands().is_empty());

    rig.answer_startup(ready_report(), Vec::new());
    rig.harness.step();
    rig.harness.step();
    assert_eq!(rig.commands(), [send("Hello")]);
    assert!(rig.has_label("Sending…"));
}

#[test]
fn a_new_conversation_can_be_started_from_the_drawer_menu() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![text(Who::User, "old")]);
    rig.click("Conversation actions");
    rig.click("New conversation");
    assert_eq!(rig.commands(), [Command::NewConversation]);
    rig.emit(Event::ConversationOpened {
        conversation: ConversationId("conv_2".to_string()),
        messages: Vec::new(),
        kind: ConversationKind::ProjectAgent,
    });
    rig.harness.run();
    assert!(!rig.has_label("old"));
}

#[test]
fn the_project_creator_has_its_own_title() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: Vec::new(),
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    rig.harness.run();
    assert!(rig.has_label("Project Creator"));
}

#[test]
fn a_long_history_shows_its_latest_page_first() {
    let _trace = tracing_guard();
    let count = HISTORY_PAGE + 20;
    let messages = (0..count)
        .map(|i| text(Who::User, &format!("message {i}")))
        .collect();
    let mut rig = rig_with(messages);
    assert!(rig.has_label("Show earlier messages"));
    rig.reveal_and_click("Show earlier messages");
    rig.harness.run();
    assert!(!rig.has_label("Show earlier messages"));
    assert_eq!(rig.project_screen().ui_state.history, 1);
}

#[test]
fn notices_in_the_conversation_can_open_settings() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![
        message(
            Who::System,
            MessageContent::Notice {
                text: "Stopped after 24 steps; say 'continue' to keep going".to_string(),
            },
        ),
        message(
            Who::System,
            MessageContent::Notice {
                text: "No API key. Add one in Settings.".to_string(),
            },
        ),
    ]);
    assert!(rig.has_label("Stopped after 24 steps; say 'continue' to keep going"));
    assert_eq!(rig.label_count("Open Settings"), 1);
    rig.click("Open Settings");
    rig.harness.run();
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::Model));
}

#[test]
fn a_question_offers_its_options_with_the_recommendation_marked() {
    let _trace = tracing_guard();
    let asked = question("q1");
    let mut rig = rig_with(vec![message(
        Who::Agent,
        MessageContent::Question(asked.clone()),
    )]);
    assert!(rig.has_label("Which theme should it follow?"));
    assert!(rig.has_label("one-way door"));
    assert!(rig.has_label("high impact"));
    assert!(rig.has_label("design"));
    assert!(rig.has_label("recommended"));
    rig.control("Follow the system").hover();
    rig.harness.run_steps(4);
    assert!(rig.has_label("Uses the OS setting"), "the description");

    rig.click("Follow the system");
    assert_eq!(
        rig.commands(),
        [Command::AnswerQuestion {
            conversation: conv(),
            question: asked.id.clone(),
            answer: Answer::Option(0),
        }]
    );
    assert!(rig.has_label("Sending your answer: Follow the system"));
    assert!(!rig.has_label("Own toggle"));

    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: message(
            Who::User,
            MessageContent::Answer {
                question: asked.id.clone(),
                answer: Answer::Option(0),
            },
        ),
    });
    rig.harness.run();
    assert!(rig.has_label("Answered"));
    assert!(rig.has_label("Follow the system"));
}

#[test]
fn a_question_takes_an_answer_in_the_user_s_own_words() {
    let _trace = tracing_guard();
    let mut quiet = question("q2");
    quiet.door = Door::TwoWay;
    quiet.impact = Impact::Low;
    quiet.recommended = None;
    let mut rig = rig_with(vec![message(
        Who::Agent,
        MessageContent::Question(quiet.clone()),
    )]);
    assert!(!rig.has_label("one-way door"));
    assert!(!rig.has_label("high impact"));
    assert!(!rig.has_label("recommended"));
    assert!(rig.has_label("Waiting for you"), "the toolbar's pill");
    rig.type_into(Role::TextInput, "Your answer", " Match the logo ");
    rig.click("Send answer");
    assert_eq!(
        rig.commands(),
        [Command::AnswerQuestion {
            conversation: conv(),
            question: QuestionId("q2".to_string()),
            answer: Answer::Text("Match the logo".to_string()),
        }]
    );
    assert!(rig.has_label("Sending your answer: Match the logo"));
    assert!(rig.project_screen().ui_state.answer_drafts.is_empty());
}

#[test]
fn a_question_without_free_text_offers_only_its_options() {
    let _trace = tracing_guard();
    let mut closed = question("q3");
    closed.allow_free_text = false;
    let rig = rig_with(vec![message(Who::Agent, MessageContent::Question(closed))]);
    assert!(rig.has_label("Own toggle"));
    assert!(!rig.has_label("Send answer"));
}

#[test]
fn an_assumption_can_be_changed_inline() {
    let _trace = tracing_guard();
    let decision_id = DecisionId("d1".to_string());
    let assumed = MessageContent::Assumption {
        decision: decision_id.clone(),
        text: "Keep the accent color".to_string(),
    };
    let mut rig = rig_with(vec![message(Who::Agent, assumed)]);
    assert!(rig.has_label("Assumed: Keep the accent color"));

    rig.click("Change");
    assert!(!rig.has_label("Change"));
    rig.click("Cancel");
    assert_eq!(rig.project_screen().ui_state.assumption_edit, None);

    rig.click("Change");
    rig.type_into(Role::TextInput, "Correction", "Use orange");
    rig.click("Send change");
    assert_eq!(
        rig.commands(),
        [Command::ChangeAssumption {
            conversation: conv(),
            decision: decision_id.clone(),
            correction: "Use orange".to_string(),
        }]
    );
    assert!(rig.has_label("Change sent"));

    let mut superseded = decision("d1", "Accent", 1);
    superseded.status = DecisionStatus::Superseded;
    rig.emit(Event::DecisionRecorded(superseded));
    rig.harness.run();
    assert!(rig.has_label("(changed)"));
}

#[test]
fn messages_the_worker_never_got_say_so() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.endpoint().clear();
    rig.compose("Hello?");
    rig.click("Send");
    assert!(rig.has_label("Not sent: PolyWright's background worker has stopped"));
    assert!(rig.has_label(crate::views::notices::WORKER_GONE));
}

#[test]
fn a_task_finishing_posts_its_summary() {
    let _trace = tracing_guard();
    let rig = rig_with(vec![message(
        Who::System,
        MessageContent::TaskFinished {
            task: polywright_core::TaskId("t1".to_string()),
            status: polywright_core::TaskStatus::Succeeded,
            summary: "Added the footer.".to_string(),
        },
    )]);
    assert!(rig.has_label("Task finished: Succeeded"));
    assert!(rig.has_label("Added the footer."));
}
