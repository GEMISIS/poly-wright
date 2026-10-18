//! Task cards in the conversation: status, elapsed time, cancel, the
//! specialist's requests, and the way to the changes.

use eframe::egui::accesskit::Role;
use polywright_audio::Cue;
use polywright_core::conversation::{Message, MessageContent, Role as Who};
use polywright_core::decision::Door;
use polywright_core::task::TaskDisposition;
use polywright_core::{Command, Event, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::tests::fixtures::{message, message_at, ready_report, task, task_at};
use crate::views::Page;
use crate::views::task_card::OTHER_OPTION_HINT;
use egui_kittest::kittest::{NodeT, Queryable};

fn id() -> TaskId {
    TaskId("t1".to_string())
}

fn started() -> Message {
    message(
        Who::System,
        MessageContent::TaskStarted {
            task: id(),
            specialist: "coder".to_string(),
            title: "Add a footer".to_string(),
        },
    )
}

/// A rig whose conversation announced task `t1`.
fn rig_with(messages: Vec<Message>) -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(ready_report(), messages);
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig
}

/// Let a spinning card draw without waiting for it to settle.
fn settle(rig: &mut Rig) {
    rig.harness.step();
    rig.harness.step();
}

#[test]
fn a_task_without_a_record_waits_for_one() {
    let _trace = tracing_guard();
    let rig = rig_with(vec![started()]);
    assert!(rig.has_label("Add a footer"));
    assert!(rig.has_label("coder"));
    assert!(rig.has_label("Waiting for the task to start…"));
}

#[test]
fn a_running_task_shows_its_stage_and_time_and_can_be_cancelled() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    let running = TaskStatus::Running {
        stage: Some("implement".to_string()),
    };
    rig.emit(Event::TaskUpdated(Box::new(task(
        "t1",
        "Add a footer",
        running,
    ))));
    settle(&mut rig);
    assert!(rig.has_label("Running: implement"));
    assert!(rig.has_label_containing(" min "), "elapsed since 1970");
    assert!(!rig.has_label("View changes"));

    rig.click("Cancel task");
    assert_eq!(rig.commands(), [Command::CancelTask(id())]);
    assert!(rig.has_label("Cancelling…"));

    rig.emit(Event::TaskUpdated(Box::new(task(
        "t1",
        "Add a footer",
        TaskStatus::Cancelled,
    ))));
    rig.harness.run();
    assert!(rig.has_label("Cancelled"));
    assert!(!rig.has_label("Cancelling…"));
}

#[test]
fn a_specialist_s_request_is_approved_with_a_note() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    let waiting = TaskStatus::NeedsAttention {
        reason: "an approval".to_string(),
    };
    rig.emit(Event::TaskUpdated(Box::new(task(
        "t1",
        "Add a footer",
        waiting,
    ))));
    rig.emit(Event::TaskNeedsInput {
        task: id(),
        interaction: "i1".to_string(),
        prompt: "Run npm test?".to_string(),
        door: Door::OneWay,
    });
    rig.harness.run();
    assert!(rig.has_label("Needs your input: an approval"));
    assert!(rig.has_label("Run npm test?"));
    assert!(rig.has_label("one-way door"));
    rig.type_into(Role::TextInput, "Note (optional)", " only unit tests ");
    rig.click("Approve");
    assert_eq!(
        rig.commands(),
        [Command::AnswerTask {
            task: id(),
            interaction: "i1".to_string(),
            approve: true,
            note: Some("only unit tests".to_string()),
        }]
    );
    assert!(rig.played().is_empty(), "answering is silent");
    assert!(rig.has_label("Answer sent. Waiting for the specialist…"));
}

#[test]
fn a_specialist_s_request_is_denied_without_a_note() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    rig.emit(Event::TaskUpdated(Box::new(task(
        "t1",
        "Add a footer",
        TaskStatus::NeedsAttention {
            reason: "a question".to_string(),
        },
    ))));
    rig.emit(Event::TaskNeedsInput {
        task: id(),
        interaction: "i2".to_string(),
        prompt: "Delete the old file?".to_string(),
        door: Door::TwoWay,
    });
    rig.harness.run();
    assert!(rig.has_label("two-way door"));
    rig.click("Deny");
    assert_eq!(
        rig.commands(),
        [Command::AnswerTask {
            task: id(),
            interaction: "i2".to_string(),
            approve: false,
            note: None,
        }]
    );
}

#[test]
fn a_finished_task_shows_how_long_it_took_and_opens_its_changes() {
    let _trace = tracing_guard();
    let finished = message_at(
        Who::System,
        MessageContent::TaskFinished {
            task: id(),
            status: TaskStatus::Succeeded,
            summary: "Added a `footer`.".to_string(),
        },
        90,
    );
    let mut rig = rig_with(vec![started(), finished]);
    rig.emit(Event::Tasks(vec![task_at(
        "t1",
        "Add a footer",
        TaskStatus::Succeeded,
        30,
    )]));
    rig.harness.run();
    assert!(rig.has_label("Succeeded"));
    assert!(rig.has_label("1 min 00 s"));
    assert!(rig.has_label("Task finished: Succeeded"));
    assert!(rig.has_label("Added a footer."));

    rig.click("View changes");
    assert_eq!(rig.project_screen().ui_state.page, Page::Changes);
    assert_eq!(rig.project_screen().ui_state.selected_task, Some(id()));
    assert_eq!(rig.commands(), [Command::LoadDiff(id())]);
}

#[test]
fn a_finish_without_a_known_time_shows_no_duration() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    rig.emit(Event::Tasks(vec![task(
        "t1",
        "Add a footer",
        TaskStatus::Succeeded,
    )]));
    rig.harness.run();
    assert!(rig.has_label("Succeeded"));
    assert!(!rig.has_label_containing(" min "), "no duration");
}

#[test]
fn a_task_succeeding_chimes_and_failing_sounds_an_error_in_the_background() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    rig.harness.state_mut().prefs.background_chime = true;
    rig.set_focused(false);
    rig.emit(Event::TaskUpdated(Box::new(task(
        "t1",
        "Add a footer",
        TaskStatus::Succeeded,
    ))));
    rig.harness.run();
    assert_eq!(rig.played(), [Cue::Done]);
    rig.emit(Event::TaskUpdated(Box::new(task(
        "t2",
        "Other",
        TaskStatus::Failed {
            message: "tests fail".to_string(),
        },
    ))));
    rig.harness.run();
    assert_eq!(rig.played(), [Cue::Error]);
}

/// A rig whose task `t1` waits for an answer to `prompt`.
fn asking(prompt: &str) -> Rig {
    let mut rig = rig_with(vec![started()]);
    rig.emit(Event::TaskUpdated(Box::new(task(
        "t1",
        "Add a footer",
        TaskStatus::NeedsAttention {
            reason: prompt.to_string(),
        },
    ))));
    rig.emit(Event::TaskNeedsInput {
        task: id(),
        interaction: "i3".to_string(),
        prompt: prompt.to_string(),
        door: Door::OneWay,
    });
    rig.harness.run();
    rig
}

#[test]
fn a_specialist_s_options_are_listed_and_approve_says_what_it_chooses() {
    let _trace = tracing_guard();
    let prompt = "Which test runner should I use?\nOptions:\n- vitest\n- jest\nApprove \
        chooses \"vitest\"; Deny with a note to pick another.";
    let mut rig = asking(prompt);
    assert!(rig.has_label("Needs your input: Which test runner should I use?"));
    assert!(rig.has_label(
        "Which test runner should I use?\nApprove chooses \"vitest\"; Deny with a note to \
         pick another."
    ));
    assert!(rig.has_label("Options:"));
    assert!(rig.has_label("- vitest (Approve picks this)"));
    assert!(rig.has_label("- jest"));
    rig.click("Approve: vitest");
    assert_eq!(
        rig.commands(),
        [Command::AnswerTask {
            task: id(),
            interaction: "i3".to_string(),
            approve: true,
            note: None,
        }]
    );
}

#[test]
fn another_option_is_picked_by_denying_with_its_name() {
    let _trace = tracing_guard();
    let mut rig = asking("Which test runner?\nOptions: vitest, jest");
    assert!(
        rig.has_label("Approve: vitest"),
        "the first option by default"
    );
    assert!(rig.has_label("- jest"));
    let hint = rig
        .harness
        .get_by_role_and_label(Role::TextInput, "Note (optional)")
        .accesskit_node()
        .placeholder()
        .map(str::to_string);
    assert_eq!(hint.as_deref(), Some(OTHER_OPTION_HINT));
    rig.type_into(Role::TextInput, "Note (optional)", "jest");
    rig.click("Deny");
    assert_eq!(
        rig.commands(),
        [Command::AnswerTask {
            task: id(),
            interaction: "i3".to_string(),
            approve: false,
            note: Some("jest".to_string()),
        }]
    );
}

#[test]
fn a_request_that_is_only_options_still_shows_them() {
    let _trace = tracing_guard();
    let rig = asking("Options: yes, no");
    assert!(rig.has_label("- yes (Approve picks this)"));
    assert!(rig.has_label("Approve: yes"));
}

#[test]
fn the_tasks_tab_lists_tasks_newest_first_and_opens_their_changes() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.click("Tasks");
    assert!(rig.has_label("No tasks yet"));
    let mut applied = task_at("t2", "Older", TaskStatus::Succeeded, 10);
    applied.disposition = TaskDisposition::Applied;
    rig.emit(Event::Tasks(vec![
        applied,
        task_at(
            "t1",
            "Add a footer",
            TaskStatus::Running { stage: None },
            20,
        ),
    ]));
    rig.harness.run();
    assert!(rig.has_label("Tasks 2"));
    let older = rig.control("Older").rect();
    let newer = rig.control("Add a footer").rect();
    assert!(newer.top() < older.top(), "newest first");
    assert!(rig.has_label("Running"));
    rig.click("Add a footer");
    assert_eq!(rig.project_screen().ui_state.page, Page::Changes);
    assert_eq!(rig.commands(), [Command::LoadDiff(id())]);
    rig.click("Chat");
    assert!(rig.has_label("Ask the Project Agent"));
}
