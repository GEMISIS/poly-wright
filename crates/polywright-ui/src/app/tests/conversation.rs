//! The conversation in the drawer: the empty chat, messages and their
//! Markdown, the streaming turn, the composer, questions and assumptions.

use eframe::egui::accesskit::Role;
use eframe::egui::{Key, Modifiers, OutputCommand};
use egui_kittest::kittest::NodeT;
use polywright_core::conversation::{
    Answer, ConversationKind, CreatorMode, MessageContent, NoticeTone, Role as Who,
};
use polywright_core::decision::{DecisionStatus, Door, Impact};
use polywright_core::manifest::ProjectManifest;
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{
    Command, ConversationId, DecisionId, Event, QuestionId, Subject, TaskId, TaskStatus, TurnId,
};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::screens::project::drawer::SHOW_REASONING;
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::{
    TODO_VIEW, conv, decision, message, missing_report, question, ready_report, task, text, view,
};
use crate::views::conversation::composer::{COMPOSER_KEYS, CONNECT, CONNECT_TEXT};
use crate::views::conversation::empty::{HELP_LINES, STARTERS};
use crate::views::conversation::{HISTORY_PAGE, NOT_SENT, QUEUED, SENDING, WAITING_TO_OPEN};
use crate::views::messages::{ANSWER, CHANGE_SENT, SUBMIT};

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
        attachments: Vec::new(),
    }
}

impl Rig {
    pub(crate) fn compose(&mut self, text: &str) {
        self.type_into(Role::MultilineTextInput, "Message", text);
    }

    /// The links the last frame asked the platform to open.
    fn opened_urls(&self) -> Vec<String> {
        self.harness
            .output()
            .platform_output
            .commands
            .iter()
            .filter_map(|command| match command {
                OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn an_empty_conversation_shows_the_project_and_what_to_ask() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    assert!(rig.has_label("todo-web"));
    assert!(rig.has_label("project conversation"), "no kind or stack");
    assert!(rig.has_label("WHAT I CAN HELP WITH"));
    for (_, line) in HELP_LINES {
        assert!(rig.has_label(line));
    }
    assert!(rig.has_label(COMPOSER_KEYS));
    assert!(!rig.has_label("Stop"));
    assert!(
        rig.control("Send").accesskit_node().is_disabled(),
        "nothing to send"
    );
    rig.click(STARTERS[0]);
    assert_eq!(rig.commands(), [send(STARTERS[0])]);
    assert!(rig.has_label(SENDING));
}

#[test]
fn the_empty_chat_shows_the_project_s_kind_tools_and_description() {
    let _trace = tracing_guard();
    let rig = rig_with(Vec::new());
    rig.emit(Event::ProjectConfig(Some(ProjectManifest {
        description: "A small todo app.".to_string(),
        kind: Some("web app".to_string()),
        tools: vec!["HTML".to_string(), "CSS".to_string()],
        ..ProjectManifest::named("Todos")
    })));
    let mut rig = rig;
    rig.harness.run();
    assert!(rig.has_label("Todos"));
    assert!(rig.has_label("web app · HTML, CSS"));
    assert!(rig.has_label("A small todo app."));
}

#[test]
fn the_empty_chat_names_the_folder_until_the_project_is_known() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.answer_startup(ready_report(), Vec::new());
    rig.emit(Event::ProjectConfig(None));
    rig.harness.run();
    assert!(
        !rig.has_label("project conversation"),
        "nothing to show yet"
    );
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    assert!(rig.has_label("todo-web"));
    assert!(rig.has_label("project conversation"));
}

#[test]
fn without_a_model_the_composer_offers_to_connect_one() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.answer_startup(
        polywright_core::setup::SetupReport {
            project_state: true,
            ..missing_report()
        },
        Vec::new(),
    );
    rig.harness.run();
    assert!(rig.has_label(CONNECT_TEXT));
    assert!(!rig.has_label("Message"), "no composer");
    assert!(!rig.has_label(STARTERS[0]), "nothing to send yet");
    rig.click(CONNECT);
    rig.harness.run();
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::Model));
}

#[test]
fn messages_draw_with_markdown() {
    let _trace = tracing_guard();
    let reply = "# Plan\nI read `app.js` and **styles.css**.\n\n- add variables\n1. toggle\n\n\
                 ### Then\n```\nlet x = 1;\n```";
    let rig = rig_with(vec![
        text(Who::User, "Add a dark mode."),
        text(Who::Agent, reply),
        text(Who::System, "Conversation resumed."),
    ]);
    assert!(rig.has_label("Add a dark mode."));
    assert!(rig.has_label("You"));
    assert!(rig.has_label("Plan"));
    assert!(rig.has_label("I read app.js and styles.css."));
    assert!(rig.has_label("add variables"));
    assert!(rig.has_label("toggle"));
    assert!(rig.has_label("Then"));
    assert!(rig.has_label("let x = 1;"));
    assert!(rig.has_label("Conversation resumed."));
    assert!(!rig.has_label(HELP_LINES[0].1), "not empty any more");
}

#[test]
fn replies_in_a_row_carry_the_agent_s_name_once() {
    let _trace = tracing_guard();
    let names = |messages| rig_with(messages).label_count("Project Agent");
    let one = names(vec![text(Who::Agent, "First.")]);
    let run = names(vec![
        text(Who::Agent, "First."),
        text(Who::Agent, "Second."),
    ]);
    assert_eq!(run, one, "a run of replies is named once");
    let split = names(vec![
        text(Who::Agent, "First."),
        text(Who::User, "Ok."),
        text(Who::Agent, "Third."),
    ]);
    assert_eq!(split, one + 1, "each run is named");
}

#[test]
fn web_links_open_and_other_links_stay_text() {
    let _trace = tracing_guard();
    let reply = "See [the docs](https://example.com/docs) or [a file](file:///etc/hosts).";
    let mut rig = rig_with(vec![text(Who::Agent, reply)]);
    assert!(rig.has_label("See "));
    assert!(rig.has_label(" or a file."), "an unsafe link is plain text");
    rig.control("the docs").click();
    rig.harness.step();
    assert_eq!(rig.opened_urls(), ["https://example.com/docs"]);
    let only_unsafe = rig_with(vec![text(Who::Agent, "[x](javascript:alert)")]);
    assert!(only_unsafe.has_label("x"));
    let ends = rig_with(vec![text(
        Who::Agent,
        "[first](https://a.example) then [last](mailto:sam@example.com)",
    )]);
    assert!(ends.has_label("first"));
    assert!(ends.has_label(" then "));
    assert!(ends.has_label("last"));
}

#[test]
fn a_message_asked_from_a_panel_says_which() {
    let _trace = tracing_guard();
    let mut asked = text(Who::User, "Is this done?");
    asked.panel = Some("todos".to_string());
    let mut gone = text(Who::User, "And this?");
    gone.panel = Some("old".to_string());
    let mut rig = rig_with(vec![asked, gone]);
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("todos", "Todos", TODO_VIEW, true)],
    }));
    rig.harness.run();
    assert!(rig.has_label("from Todos"));
    assert!(rig.has_label("from old"), "a removed panel by its id");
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
    assert!(rig.has_label(SENDING));
    assert_eq!(rig.project_screen().ui_state.composer, "");

    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: text(Who::User, "Add a footer"),
    });
    rig.harness.run();
    assert!(!rig.has_label(SENDING));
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
    let mut rig = rig_with(vec![text(Who::User, "Add a footer")]);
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
    assert!(rig.has_label(QUEUED));

    rig.click("Stop");
    let commands = rig.commands();
    assert_eq!(commands, [send("And a footer"), Command::StopTurn(conv())]);
    assert!(rig.has_label("Stopping…"), "the thinking line says so");
    assert!(!rig.has_label("Stop"), "a spinner in its place");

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
fn a_turn_after_a_reply_continues_under_its_name() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![text(Who::Agent, "Looking.")]);
    let before = rig.label_count("Project Agent");
    rig.emit(Event::TurnStarted {
        conversation: conv(),
        turn: turn(),
    });
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label("Thinking…"));
    assert_eq!(rig.label_count("Project Agent"), before);
}

#[test]
fn the_drawer_menu_keeps_the_reasoning_open() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.click("Conversation actions");
    rig.click(SHOW_REASONING);
    assert!(rig.project_screen().ui_state.chat.show_reasoning);
    rig.emit(Event::ThinkingDelta {
        conversation: conv(),
        turn: turn(),
        text: "Reading app.js".to_string(),
    });
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label("Reading app.js"));
    assert!(
        !rig.has_label("Show reasoning"),
        "open, without a disclosure"
    );
    rig.click("Conversation actions");
    rig.click(SHOW_REASONING);
    assert!(!rig.project_screen().ui_state.chat.show_reasoning);
}

#[test]
fn messages_written_before_the_conversation_opens_are_sent_when_it_does() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    assert!(rig.has_label("Opening the conversation…"));
    rig.compose("Hello");
    rig.click("Send");
    assert!(rig.has_label(WAITING_TO_OPEN));
    assert!(rig.commands().is_empty());

    rig.answer_startup(ready_report(), Vec::new());
    rig.harness.step();
    rig.harness.step();
    assert_eq!(rig.commands(), [send("Hello")]);
    assert!(rig.has_label(SENDING));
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
fn the_project_creator_has_its_own_title_and_a_quiet_start() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: vec![text(Who::Agent, "What are you building?")],
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    rig.harness.run();
    assert!(rig.has_label("Project Creator"));
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: Vec::new(),
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    rig.harness.run();
    assert!(
        !rig.has_label(HELP_LINES[0].1),
        "the interview starts itself"
    );
    let field = rig.control("Message").accesskit_node();
    assert_eq!(field.placeholder(), Some("Reply to the Project Creator…"));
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
                text: "Todo is set up. Its starting setup is in your project.".to_string(),
                tone: NoticeTone::Success,
            },
        ),
        message(
            Who::System,
            MessageContent::Notice {
                text: "Stopped after 24 steps; say 'continue' to keep going".to_string(),
                tone: NoticeTone::Warning,
            },
        ),
        message(
            Who::System,
            MessageContent::Notice {
                text: "No API key. Add one in Settings.".to_string(),
                tone: NoticeTone::Warning,
            },
        ),
    ]);
    assert!(rig.has_label("Todo is set up. Its starting setup is in your project."));
    assert!(rig.has_label("Stopped after 24 steps; say 'continue' to keep going"));
    assert_eq!(rig.label_count("Open Settings"), 1);
    rig.click("Open Settings");
    rig.harness.run();
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::Model));
}

/// The command answering question `q1` with `answer`.
fn answering(id: &str, answer: Answer) -> Command {
    Command::AnswerQuestion {
        conversation: conv(),
        question: QuestionId(id.to_string()),
        answer,
    }
}

#[test]
fn a_question_s_option_is_chosen_then_sent_with_answer() {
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
    assert!(rig.control(ANSWER).accesskit_node().is_disabled());
    rig.control("Follow the system").hover();
    rig.harness.run_steps(4);
    assert!(rig.has_label("Uses the OS setting"), "the description");

    rig.click("Follow the system");
    assert!(rig.commands().is_empty(), "choosing is not answering");
    let chosen = rig.project_screen().ui_state.chat.choices.get(&asked.id);
    assert_eq!(chosen, Some(&0));
    assert!(rig.has_label("Uses the OS setting"), "what it means, shown");
    rig.click("Follow the system");
    assert!(
        rig.control(ANSWER).accesskit_node().is_disabled(),
        "unchosen"
    );

    rig.click("Own toggle");
    rig.click(ANSWER);
    assert_eq!(rig.commands(), [answering("q1", Answer::Option(1))]);
    assert!(rig.has_label("Sending your answer: Own toggle"));
    assert!(rig.project_screen().ui_state.chat.choices.is_empty());

    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: message(
            Who::User,
            MessageContent::Answer {
                question: asked.id.clone(),
                answer: Answer::Option(1),
            },
        ),
    });
    rig.harness.run();
    assert!(rig.has_label("Own toggle"), "folded to the answer");
    assert!(!rig.has_label("recommended"));
    assert!(!rig.has_label("You"), "no second bubble for the answer");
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
    rig.click("Own toggle");
    rig.type_into(Role::MultilineTextInput, "Your answer", " Match the logo ");
    assert!(
        rig.project_screen().ui_state.chat.choices.is_empty(),
        "writing replaces the chosen option"
    );
    rig.click(ANSWER);
    assert_eq!(
        rig.commands(),
        [answering("q2", Answer::Text("Match the logo".to_string()))]
    );
    assert!(rig.has_label("Sending your answer: Match the logo"));
    assert!(rig.project_screen().ui_state.answer_drafts.is_empty());
}

/// An open question (no options) with `id`.
fn open_question(id: &str, long: bool) -> polywright_core::conversation::Question {
    let mut open = question(id);
    open.options.clear();
    open.recommended = None;
    open.long_answer = long;
    open
}

#[test]
fn enter_sends_a_short_answer_and_shift_enter_adds_a_line() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![message(
        Who::Agent,
        MessageContent::Question(open_question("q5", false)),
    )]);
    rig.type_into(Role::MultilineTextInput, "Your answer", "   ");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert!(rig.commands().is_empty(), "an empty answer is not sent");

    rig.type_into(Role::MultilineTextInput, "Your answer", "one");
    rig.harness
        .key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    rig.harness.step();
    rig.type_into(Role::MultilineTextInput, "Your answer", "two");
    assert!(rig.commands().is_empty(), "Shift+Enter is a new line");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.commands(),
        [answering("q5", Answer::Text("one\ntwo".to_string()))]
    );
}

#[test]
fn a_long_answer_takes_enter_as_a_line_and_the_submit_button_sends() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![message(
        Who::Agent,
        MessageContent::Question(open_question("q6", true)),
    )]);
    assert!(!rig.has_label(ANSWER), "the button reads Submit");
    assert!(rig.control(SUBMIT).accesskit_node().is_disabled());
    rig.type_into(Role::MultilineTextInput, "Your answer", "A magician");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert!(rig.commands().is_empty(), "Enter is a new line here");
    rig.type_into(Role::MultilineTextInput, "Your answer", "wins");
    rig.click(SUBMIT);
    assert_eq!(
        rig.commands(),
        [answering(
            "q6",
            Answer::Text("A magician\nwins".to_string())
        )]
    );
}

#[test]
fn a_question_without_free_text_or_options_offers_only_what_it_has() {
    let _trace = tracing_guard();
    let mut closed = question("q3");
    closed.allow_free_text = false;
    let mut open = question("q4");
    open.options.clear();
    open.prompt = "Anything else?".to_string();
    let rig = rig_with(vec![
        message(Who::Agent, MessageContent::Question(closed)),
        message(Who::Agent, MessageContent::Question(open)),
    ]);
    assert!(rig.has_label("Own toggle"));
    assert_eq!(rig.label_count("Your answer"), 1, "only the open question");
}

#[test]
fn an_answer_to_a_question_not_shown_reads_as_a_message() {
    let _trace = tracing_guard();
    let rig = rig_with(vec![message(
        Who::User,
        MessageContent::Answer {
            question: QuestionId("gone".to_string()),
            answer: Answer::Option(2),
        },
    )]);
    assert!(rig.has_label("Option 3"));
    assert!(rig.has_label("You"));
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
    assert!(rig.has_label(CHANGE_SENT));

    let mut superseded = decision("d1", "Accent", 1);
    superseded.status = DecisionStatus::Superseded;
    rig.emit(Event::DecisionRecorded(superseded));
    rig.harness.run();
    assert!(rig.has_label("changed"));
}

#[test]
fn messages_the_worker_never_got_say_so() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.endpoint().clear();
    rig.compose("Hello?");
    rig.click("Send");
    assert!(rig.has_label(NOT_SENT));
    assert!(rig.has_label(crate::views::notices::WORKER_GONE));
}

/// A task's result, posted in the conversation.
fn finished(status: TaskStatus) -> polywright_core::conversation::Message {
    message(
        Who::System,
        MessageContent::TaskFinished {
            task: TaskId("t1".to_string()),
            status,
            summary: "Added the footer.".to_string(),
            details: None,
        },
    )
}

#[test]
fn a_task_finishing_posts_how_it_ended_and_its_summary() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![finished(TaskStatus::Succeeded)]);
    assert!(rig.has_label("Done: A task"), "before its record arrives");
    assert!(rig.has_label("Added the footer."));
    rig.emit(Event::Tasks(vec![task(
        "t1",
        "Add a footer",
        TaskStatus::Succeeded,
    )]));
    rig.harness.run();
    assert!(rig.has_label("Done: Add a footer"));

    let failed = TaskStatus::Failed {
        message: "tests fail".to_string(),
    };
    let rig = rig_with(vec![finished(failed), finished(TaskStatus::Cancelled)]);
    assert!(rig.has_label("Failed: A task"));
    assert!(rig.has_label("Stopped: A task"));
    let mut quiet = finished(TaskStatus::Succeeded);
    quiet.content = MessageContent::TaskFinished {
        task: TaskId("t1".to_string()),
        status: TaskStatus::Succeeded,
        summary: "  ".to_string(),
        details: None,
    };
    let rig = rig_with(vec![quiet]);
    assert!(rig.has_label("Done: A task"));
}

#[test]
fn an_agent_s_json_answer_shows_as_a_line_with_its_json_behind_details() {
    let _trace = tracing_guard();
    let mut split = finished(TaskStatus::Succeeded);
    split.content = MessageContent::TaskFinished {
        task: TaskId("t1".to_string()),
        status: TaskStatus::Succeeded,
        summary: "Designed the Sprite artist agent.".to_string(),
        details: Some("{\n  \"id\": \"sprite-artist\"\n}".to_string()),
    };
    let mut rig = rig_with(vec![split]);
    assert!(rig.has_label("Designed the Sprite artist agent."));
    assert!(!rig.has_label_containing("\"id\""));
    rig.reveal_and_click("Details");
    assert!(rig.has_label_containing("\"id\": \"sprite-artist\""));

    // A transcript saved before answers were split never shows raw JSON.
    let mut old = finished(TaskStatus::Succeeded);
    old.content = MessageContent::TaskFinished {
        task: TaskId("t1".to_string()),
        status: TaskStatus::Succeeded,
        summary: r#"{"summary": "Google's Veo makes video."}"#.to_string(),
        details: None,
    };
    let mut rig = rig_with(vec![old]);
    assert!(rig.has_label("Google's Veo makes video."));
    assert!(!rig.has_label_containing("{\"summary\""));
    rig.reveal_and_click("Details");
    assert!(rig.has_label_containing("\"summary\": \"Google's Veo makes video.\""));
}

#[test]
fn a_refused_conversation_command_shows_with_its_mark() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.emit(Event::Refused {
        subject: Subject::Conversation(conv()),
        message: "That conversation is not open.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("That conversation is not open."));
}
