//! Refused commands: each clears exactly the pending state it showed and
//! says why where the command was given, silently.

use eframe::egui::Key;
use eframe::egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::conversation::{Message, MessageContent, Role as Who};
use polywright_core::decision::Door;
use polywright_core::task::TaskRecord;
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{
    ActivityId, ActivityKind, Command, ConversationId, DecisionId, Event, Subject, TaskId,
    TaskStatus, TurnId,
};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::{
    TODO_VIEW, conv, land_record, landed_task, message, missing_report, question, ready_report,
    task, text, view,
};
use crate::views::diff_view::DIFF_FAILED;
use crate::views::landing::{UNDO, UNDO_BUTTON};
use polywright_core::worker::with_details;

/// A rig whose conversation opened with `messages` and whose report is
/// `report`.
fn rig_with(report: polywright_core::setup::SetupReport, messages: Vec<Message>) -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(report, messages);
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig.cues.take();
    rig
}

fn refuse(rig: &mut Rig, subject: Subject, message: &str) {
    rig.emit(Event::Refused {
        subject,
        message: message.to_string(),
    });
    rig.harness.run();
}

fn t1() -> TaskId {
    TaskId("t1".to_string())
}

fn task_started() -> Message {
    message(
        Who::System,
        MessageContent::TaskStarted {
            task: t1(),
            specialist: "coder".to_string(),
            title: "Add a footer".to_string(),
        },
    )
}

fn running() -> TaskRecord {
    task("t1", "Add a footer", TaskStatus::Running { stage: None })
}

/// Stop the running task, confirming it.
fn confirm_stop(rig: &mut Rig) {
    rig.reveal_and_click(&crate::views::task_card::stop_name("Add a footer"));
    rig.harness
        .query_all_by_label(crate::views::task_card::STOP)
        .rfind(|node| node.accesskit_node().role() == Role::Button)
        .expect("the confirmation")
        .click();
    rig.harness.step();
    rig.harness.step();
}

#[test]
fn a_refused_stop_of_a_task_shows_on_its_card_until_tried_again() {
    let _trace = tracing_guard();
    let mut rig = rig_with(ready_report(), vec![task_started()]);
    rig.emit(Event::TaskUpdated(Box::new(running())));
    rig.harness.step();
    rig.harness.step();
    rig.click(crate::views::task_card::DETAILS);
    confirm_stop(&mut rig);
    rig.commands();
    assert!(rig.has_label("Stopping…"));
    rig.cues.take();

    rig.emit(Event::Refused {
        subject: Subject::Task(t1()),
        message: "That task is not running.".to_string(),
    });
    rig.harness.step();
    rig.harness.step();
    assert!(!rig.has_label("Stopping…"));
    assert!(rig.has_label("That task is not running."));
    assert!(rig.played().is_empty(), "refusals are silent");

    confirm_stop(&mut rig);
    assert_eq!(rig.commands(), [Command::StopTask(t1())]);
    assert!(!rig.has_label("That task is not running."));
}

#[test]
fn a_refused_answer_to_a_specialist_opens_the_request_again() {
    let _trace = tracing_guard();
    let mut rig = rig_with(ready_report(), vec![task_started()]);
    rig.emit(Event::TaskUpdated(Box::new(task(
        "t1",
        "Add a footer",
        TaskStatus::NeedsAttention {
            reason: "an approval".to_string(),
        },
    ))));
    rig.emit(Event::TaskNeedsInput {
        task: t1(),
        interaction: "i1".to_string(),
        prompt: "Run npm test?".to_string(),
        door: Door::OneWay,
        options: Vec::new(),
    });
    rig.harness.run();
    // Answered in the drawer, not the permission dialog it opened.
    rig.click(crate::screens::project::permission::CLOSE);
    rig.click("Allow");
    rig.commands();
    assert!(rig.has_label("Answer sent. Waiting for the specialist…"));

    refuse(&mut rig, Subject::Task(t1()), "The request expired.");
    assert!(!rig.has_label("Answer sent. Waiting for the specialist…"));
    assert!(rig.has_label("The request expired."));
    assert!(rig.has_label("Allow"));
}

#[test]
fn a_refused_undo_says_why_beside_the_actions() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Tasks(vec![landed_task(
        "t1",
        "Add a footer",
        &["footer.html"],
    )]));
    rig.emit(Event::History(vec![land_record(
        "t1",
        10,
        &["footer.html"],
    )]));
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("History");
    rig.click("Add a footer");
    rig.emit(Event::Diff {
        task: t1(),
        diff: Ok(String::new()),
    });
    rig.harness.run();
    rig.click(UNDO_BUTTON);
    rig.click(UNDO);
    rig.commands();
    assert!(rig.has_label("Undoing…"));
    let why = with_details(
        "PolyWright couldn't put the files back.",
        "couldn't write footer.html: disk full",
    );
    refuse(&mut rig, Subject::Task(t1()), &why);
    assert!(!rig.has_label("Undoing…"));
    assert!(rig.has_label("PolyWright couldn't put the files back."));
    assert!(
        !rig.has_label("couldn't write footer.html: disk full"),
        "behind Details"
    );
    assert!(rig.has_label(UNDO_BUTTON));
}

#[test]
fn a_refused_diff_says_why_in_its_place_once() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Tasks(vec![landed_task(
        "t1",
        "Add a footer",
        &["a.js"],
    )]));
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("History");
    rig.click("Add a footer");
    assert!(rig.has_label("Loading the changes…"));
    refuse(
        &mut rig,
        Subject::Task(t1()),
        "This task's changes were discarded.",
    );
    assert!(!rig.has_label("Loading the changes…"));
    assert_eq!(rig.label_count(DIFF_FAILED), 1, "said once, in its place");
    rig.click("Details");
    assert_eq!(rig.label_count("This task's changes were discarded."), 1);
}

#[test]
fn a_refused_answer_to_a_question_opens_it_again() {
    let _trace = tracing_guard();
    let asked = question("q1");
    let mut rig = rig_with(
        ready_report(),
        vec![message(Who::Agent, MessageContent::Question(asked.clone()))],
    );
    rig.click("Own toggle");
    rig.click("Answer");
    rig.commands();
    rig.cues.take();
    assert!(rig.has_label("Sending your answer: Own toggle"));
    refuse(
        &mut rig,
        Subject::Question(asked.id.clone()),
        "That question was already answered.",
    );
    assert!(!rig.has_label("Sending your answer: Own toggle"));
    assert!(rig.has_label("That question was already answered."));
    assert!(rig.played().is_empty(), "refusals are silent");
    rig.click("Own toggle");
    rig.click("Answer");
    assert_eq!(rig.commands().len(), 1);
    assert!(!rig.has_label("That question was already answered."));
}

#[test]
fn a_refused_change_to_an_assumption_can_be_tried_again() {
    let _trace = tracing_guard();
    let decision = DecisionId("d1".to_string());
    let assumed = MessageContent::Assumption {
        decision: decision.clone(),
        text: "Keep the accent color".to_string(),
    };
    let mut rig = rig_with(ready_report(), vec![message(Who::Agent, assumed)]);
    rig.click("Change");
    rig.type_into(Role::TextInput, "Correction", "Use orange");
    rig.click("Send change");
    rig.commands();
    assert!(rig.has_label(crate::views::messages::CHANGE_SENT));
    refuse(
        &mut rig,
        Subject::Decision(decision.clone()),
        "That decision is not in the ledger.",
    );
    assert!(!rig.has_label(crate::views::messages::CHANGE_SENT));
    assert!(rig.has_label("That decision is not in the ledger."));
    rig.click("Change");
    rig.type_into(Role::TextInput, "Correction", "Use red");
    rig.click("Send change");
    assert_eq!(
        rig.commands(),
        [Command::ChangeAssumption {
            conversation: conv(),
            decision,
            correction: "Use red".to_string(),
        }]
    );
    assert!(!rig.has_label("That decision is not in the ledger."));
}

#[test]
fn a_refused_message_goes_back_to_the_composer() {
    let _trace = tracing_guard();
    let mut rig = rig_with(ready_report(), Vec::new());
    rig.type_into(Role::MultilineTextInput, "Message", "Add a footer");
    rig.harness.key_press(Key::Enter);
    rig.harness.step();
    rig.harness.step();
    rig.commands();
    assert!(rig.has_label("Sending…"));
    rig.type_into(Role::MultilineTextInput, "Message", "And a header");
    rig.cues.take();

    refuse(
        &mut rig,
        Subject::Conversation(conv()),
        "That conversation is not open.",
    );
    assert!(!rig.has_label("Sending…"));
    assert!(rig.has_label("That conversation is not open."));
    assert_eq!(
        rig.project_screen().ui_state.composer,
        "Add a footer\n\nAnd a header",
        "ahead of what was written since"
    );
    assert!(rig.played().is_empty(), "refusals are silent");

    rig.click("Send");
    assert_eq!(
        rig.commands(),
        [Command::SendMessage {
            conversation: conv(),
            text: "Add a footer\n\nAnd a header".to_string(),
            panel: None,
        }]
    );
    assert!(!rig.has_label("That conversation is not open."));
}

#[test]
fn a_refused_message_fills_an_empty_composer() {
    let _trace = tracing_guard();
    let mut rig = rig_with(ready_report(), Vec::new());
    rig.type_into(Role::MultilineTextInput, "Message", "Add a footer");
    rig.harness.key_press(Key::Enter);
    rig.harness.step();
    rig.harness.step();
    rig.commands();
    refuse(
        &mut rig,
        Subject::Conversation(conv()),
        "That conversation is not open.",
    );
    assert_eq!(rig.project_screen().ui_state.composer, "Add a footer");
}

#[test]
fn a_refused_stop_stops_waiting_and_keeps_queued_messages() {
    let _trace = tracing_guard();
    let mut rig = rig_with(ready_report(), Vec::new());
    let turn = TurnId("turn_1".to_string());
    rig.emit(Event::TurnStarted {
        conversation: conv(),
        turn,
    });
    rig.harness.step();
    rig.type_into(Role::MultilineTextInput, "Message", "Then a footer");
    rig.harness.key_press(Key::Enter);
    rig.harness.step();
    rig.click("Stop");
    rig.commands();
    assert!(rig.has_label(crate::views::conversation::QUEUED));
    rig.emit(Event::Refused {
        subject: Subject::Conversation(conv()),
        message: "Nothing is running to stop.".to_string(),
    });
    rig.harness.step();
    rig.harness.step();
    assert_eq!(rig.label_count("Stopping…"), 0);
    assert!(rig.has_label("Stop"));
    assert!(rig.has_label(crate::views::conversation::QUEUED));
    assert_eq!(rig.project_screen().ui_state.composer, "");
}

#[test]
fn a_refused_start_still_says_why_once_the_project_agent_opens() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    // The worker refuses the Project Creator for a project that is set up,
    // then opens the Project Agent's conversation instead.
    rig.emit(Event::Refused {
        subject: Subject::Conversation(ConversationId("conv_0".to_string())),
        message: "This project is already set up; use the Project Agent instead".to_string(),
    });
    rig.answer_startup(ready_report(), Vec::new());
    rig.harness.run();
    assert!(rig.has_label("Project Agent"));
    assert!(rig.has_label("This project is already set up; use the Project Agent instead"));
}

#[test]
fn a_refused_new_conversation_stops_opening() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    assert!(rig.has_label("Opening the conversation…"));
    refuse(
        &mut rig,
        Subject::Conversation(conv()),
        "Could not read the conversation.",
    );
    assert!(!rig.has_label("Opening the conversation…"));
    assert!(rig.has_label("No conversation is open."));
    assert!(rig.has_label("Could not read the conversation."));
}

#[test]
fn a_refused_view_action_says_why_in_the_view() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("todos", "Todos", TODO_VIEW, false)],
    }));
    rig.harness.run();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("Todos");
    rig.click("Plan it");
    rig.commands();
    assert!(rig.has_label("Sent “plan” to the Project Agent."));
    refuse(
        &mut rig,
        Subject::View("todos".to_string()),
        "Open a conversation before using a view.",
    );
    assert!(!rig.has_label("Sent “plan” to the Project Agent."));
    assert!(rig.has_label("Open a conversation before using a view."));

    rig.click("Keep it");
    rig.commands();
    assert!(rig.has_label("Saving…"));
    assert!(!rig.has_label("Open a conversation before using a view."));
    refuse(
        &mut rig,
        Subject::View("todos".to_string()),
        "Keep state in .polywright/ first.",
    );
    assert!(!rig.has_label("Saving…"));
    assert!(rig.has_label("Keep state in .polywright/ first."));
    assert!(rig.has_label("Keep it"));
}

#[test]
fn a_refused_cancel_of_an_activity_shows_it_running_again() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(7, "Project Agent: thinking", ActivityKind::Agent, true);
    rig.harness.step();
    rig.click(crate::screens::project::status_bar::SUMMARY_NAME);
    rig.harness.step();
    rig.click("Cancel Project Agent: thinking");
    rig.commands();
    assert!(rig.has_label("Cancelling"));
    rig.emit(Event::Refused {
        subject: Subject::Activity(ActivityId(7)),
        message: "It can no longer be cancelled.".to_string(),
    });
    rig.harness.step();
    rig.harness.step();
    assert!(!rig.has_label("Cancelling"));
    assert!(rig.has_label("It can no longer be cancelled."));
    assert!(rig.has_label("Running"));

    rig.reveal_and_click("Cancel Project Agent: thinking");
    assert_eq!(rig.commands(), [Command::Cancel(ActivityId(7))]);
    assert!(!rig.has_label("It can no longer be cancelled."));
}

#[test]
fn a_refused_quick_set_up_says_why_in_the_set_up_flow() {
    let _trace = tracing_guard();
    let mut rig = rig_with(missing_report(), Vec::new());
    rig.click("Skip the interview");
    rig.commands();
    refuse(&mut rig, Subject::Settings, "The folder is read-only.");
    assert!(rig.has_label("The folder is read-only."));
    assert!(rig.has_label("Skip the interview"));
}

#[test]
fn a_refused_setting_shows_in_settings() {
    let _trace = tracing_guard();
    let mut rig = rig_with(ready_report(), Vec::new());
    refuse(&mut rig, Subject::Settings, "Could not save the model.");
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Model));
    rig.harness.run();
    assert!(rig.has_label("Could not save the model."));
}

#[test]
fn an_echo_of_a_message_still_settles_after_a_refusal_elsewhere() {
    let _trace = tracing_guard();
    let mut rig = rig_with(ready_report(), Vec::new());
    let other = ConversationId("conv_old".to_string());
    rig.type_into(Role::MultilineTextInput, "Message", "Hello");
    rig.harness.key_press(Key::Enter);
    rig.harness.step();
    rig.harness.step();
    rig.commands();
    refuse(
        &mut rig,
        Subject::Conversation(other),
        "That conversation is not open.",
    );
    assert!(rig.has_label("Sending…"), "a refusal about another one");
    assert_eq!(rig.project_screen().ui_state.composer, "");
    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: text(Who::User, "Hello"),
    });
    rig.harness.run();
    assert!(!rig.has_label("Sending…"));
}
