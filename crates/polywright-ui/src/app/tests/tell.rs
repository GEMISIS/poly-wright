//! Telling a running task something: "Tell this task…" from its card's ⋯
//! menu and from its details, offered only while its step takes messages,
//! and what became of each message.

use eframe::egui::Key;
use eframe::egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::conversation::{Message, MessageContent, Role as Who};
use polywright_core::{Command, Event, MessageDelivery, Subject, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::tests::fixtures::{finished_task, message, ready_report, task};
use crate::views::task_card::tell::{
    CLOSE_TELL, MESSAGES, TELL, TELL_FIELD, actions_name, send_name,
};

fn t1() -> TaskId {
    TaskId("t1".to_string())
}

fn started() -> Message {
    message(
        Who::System,
        MessageContent::TaskStarted {
            task: t1(),
            specialist: "coder".to_string(),
            title: "Add a footer".to_string(),
        },
    )
}

fn running() -> polywright_core::task::TaskRecord {
    task(
        "t1",
        "Add a footer",
        TaskStatus::Running {
            stage: Some("implement".to_string()),
        },
    )
}

/// A rig whose conversation shows the running task `t1`'s card.
fn rig() -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(ready_report(), vec![started()]);
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.emit(Event::TaskUpdated(Box::new(running())));
    settle(&mut rig);
    rig
}

/// Let a pulsing card draw without waiting for it to settle.
fn settle(rig: &mut Rig) {
    rig.harness.step();
    rig.harness.step();
}

fn emit(rig: &mut Rig, event: Event) {
    rig.emit(event);
    settle(rig);
}

fn told(text: &str, delivery: MessageDelivery) -> Event {
    Event::TaskMessaged {
        task: t1(),
        text: text.to_string(),
        delivery,
    }
}

fn type_tell(rig: &mut Rig, text: &str) {
    rig.type_into(Role::TextInput, TELL_FIELD, text);
}

/// Whether the control `name` can be pressed.
fn enabled(rig: &Rig, name: &str) -> bool {
    !rig.control(name).accesskit_node().is_disabled()
}

fn open_from_menu(rig: &mut Rig) {
    rig.click(&actions_name("Add a footer"));
    rig.click(TELL);
}

#[test]
fn a_running_task_s_card_is_told_from_its_menu() {
    let _trace = tracing_guard();
    let mut rig = rig();
    assert!(!rig.has_label(TELL_FIELD), "closed until asked for");
    open_from_menu(&mut rig);
    assert_eq!(rig.project_screen().ui_state.chat.telling, Some(t1()));
    let send = send_name("Add a footer");
    assert!(!enabled(&rig, &send), "nothing to send yet");
    type_tell(&mut rig, "  use port 3000 instead ");
    assert!(enabled(&rig, &send));
    rig.click(&send);
    assert_eq!(
        rig.commands(),
        [Command::MessageTask {
            task: t1(),
            text: "use port 3000 instead".to_string(),
        }]
    );
    assert_eq!(rig.project_screen().ui_state.chat.telling, None);
    assert!(rig.has_label("Told it: “use port 3000 instead” · Sending…"));
    emit(
        &mut rig,
        told("use port 3000 instead", MessageDelivery::Delivered),
    );
    assert!(rig.has_label("Told it: “use port 3000 instead” · Delivered"));

    // Enter sends too, and only the latest message shows on the card.
    open_from_menu(&mut rig);
    type_tell(&mut rig, "skip the tests");
    rig.harness.key_press(Key::Enter);
    settle(&mut rig);
    assert_eq!(
        rig.commands(),
        [Command::MessageTask {
            task: t1(),
            text: "skip the tests".to_string(),
        }]
    );
    assert!(rig.has_label("Told it: “skip the tests” · Sending…"));
    assert!(!rig.has_label("Told it: “use port 3000 instead” · Delivered"));

    // What was typed stays while the field is closed, and comes back.
    open_from_menu(&mut rig);
    type_tell(&mut rig, "half a thought");
    rig.click(CLOSE_TELL);
    assert_eq!(rig.project_screen().ui_state.chat.telling, None);
    assert!(rig.commands().is_empty());
    open_from_menu(&mut rig);
    let field = rig
        .harness
        .get_by_role_and_label(Role::TextInput, TELL_FIELD);
    assert_eq!(
        field.accesskit_node().value().as_deref(),
        Some("half a thought")
    );
}

#[test]
fn tell_this_task_is_offered_only_while_its_step_takes_messages() {
    let _trace = tracing_guard();
    let mut rig = rig();
    let menu = actions_name("Add a footer");
    assert!(rig.has_label(&menu), "not known is not a no");
    open_from_menu(&mut rig);
    emit(
        &mut rig,
        Event::TaskTakesMessages {
            task: t1(),
            accepts: Some(false),
        },
    );
    assert!(!rig.has_label(&menu));
    assert!(!rig.has_label(TELL_FIELD), "the open field goes too");
    emit(
        &mut rig,
        Event::TaskTakesMessages {
            task: t1(),
            accepts: Some(true),
        },
    );
    assert!(rig.has_label(&menu));
    emit(
        &mut rig,
        Event::TaskUpdated(Box::new(finished_task("t1", "Add a footer"))),
    );
    assert!(!rig.has_label(&menu), "a finished task takes none");
    assert!(!rig.has_label(TELL_FIELD));
}

#[test]
fn a_task_s_details_tell_it_and_list_what_it_was_told() {
    let _trace = tracing_guard();
    let mut rig = rig();
    rig.click(crate::views::task_card::DETAILS);
    assert!(!rig.has_label(&MESSAGES.to_uppercase()), "nothing told yet");
    type_tell(&mut rig, "use port 3000 instead");
    rig.click(&send_name("Add a footer"));
    assert_eq!(
        rig.commands(),
        [Command::MessageTask {
            task: t1(),
            text: "use port 3000 instead".to_string(),
        }]
    );
    assert!(rig.has_label(&MESSAGES.to_uppercase()));
    // A step that does not take it, one the Project Agent sent, and one
    // that could not be sent.
    emit(
        &mut rig,
        told("use port 3000 instead", MessageDelivery::NotTaking),
    );
    emit(&mut rig, told("dark mode too", MessageDelivery::Finished));
    type_tell(&mut rig, "hello");
    rig.click(&send_name("Add a footer"));
    rig.commands();
    emit(
        &mut rig,
        Event::Refused {
            subject: Subject::Task(t1()),
            message: "Could not send the message.".to_string(),
        },
    );
    for line in [
        "Told it: “use port 3000 instead” · Its current step doesn't take messages",
        "Told it: “dark mode too” · It had already finished",
        "Told it: “hello” · Not sent",
    ] {
        assert!(rig.has_label(line), "{line}");
    }
    assert!(rig.has_label("Could not send the message."));
    // Closed to messages: the field goes, the list stays.
    emit(
        &mut rig,
        Event::TaskTakesMessages {
            task: t1(),
            accepts: Some(false),
        },
    );
    assert!(!rig.has_label(TELL_FIELD));
    assert!(rig.has_label("Told it: “hello” · Not sent"));
}

#[test]
fn the_tell_field_gets_the_whole_line_on_a_narrow_card() {
    let _trace = tracing_guard();
    let mut rig = rig();
    open_from_menu(&mut rig);
    let field = rig.harness.get_by_label(TELL_FIELD).rect();
    let send = rig.control(&send_name("Add a footer")).rect();
    assert!(field.width() >= 280.0, "the field is {field:?}");
    assert!(send.top() >= field.bottom(), "Send sits under it");
}
