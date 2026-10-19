//! The permission dialog: an agent's request for the user's OK, over the
//! workspace and the Project Creator, answered there or in the drawer.

use eframe::egui;
use egui::accesskit::Role;
use egui::os::OperatingSystem;
use egui::{Key, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::conversation::{ConversationKind, CreatorMode};
use polywright_core::decision::Door;
use polywright_core::setup::SetupReport;
use polywright_core::specialist::AgentSummary;
use polywright_core::task::TaskRecord;
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Command, Event, Subject, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::{LaunchConfig, Rig, Setup, config, startup_commands, summary};
use crate::screens::creator::generation::{ANSWERED, REVIEW, WAITING_OK};
use crate::screens::project::permission::{
    CLOSE, DENY, NEXT, NOTE, ONE_WAY, PREVIOUS, SENT, TELL, TITLE,
};
use crate::tests::fixtures::{conv, ready_report, task};

/// The command the scaffolder asked to run when the bug was found.
const COMMAND: &str = "npm pkg set devDependencies.vite=^5.4.10 \
    devDependencies.@vitejs/plugin-react=^4.3.3 && npm install --no-audit --no-fund && npm \
    test -- --run && npm run build";

/// The prompt the project service sends for a tool approval.
fn approval(tool: &str, arguments: &str) -> String {
    let short: String = arguments.chars().take(40).collect();
    let line = format!("{tool}: {arguments}");
    format!("Allow tool call: `{tool}` - `{short}…`?\n{line}\nApprove runs \"{line}\" once")
}

fn waiting_task(id: &str, title: &str, specialist: &str) -> TaskRecord {
    TaskRecord {
        specialist: specialist.to_string(),
        ..task(
            id,
            title,
            TaskStatus::NeedsAttention {
                reason: "Waiting for approval to run a tool".to_string(),
            },
        )
    }
}

/// `task` asks `prompt`, as interaction `i<task>`.
fn ask(rig: &mut Rig, task: &str, prompt: &str, door: Door) {
    rig.emit(Event::TaskNeedsInput {
        task: TaskId(task.to_string()),
        interaction: format!("i{task}"),
        prompt: prompt.to_string(),
        door,
    });
    rig.harness.run();
}

fn answer(task: &str, approve: bool, note: Option<&str>) -> Command {
    Command::AnswerTask {
        task: TaskId(task.to_string()),
        interaction: format!("i{task}"),
        approve,
        note: note.map(str::to_string),
    }
}

/// The workspace, its tasks `records` known.
fn workspace_in(setup: Setup, records: Vec<TaskRecord>) -> Rig {
    let mut rig = setup.build();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(ready_report(), Vec::new());
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.emit(Event::Tasks(records));
    rig.harness.run();
    rig
}

/// The workspace with the coder's task `t1` asking to run [`COMMAND`].
fn shell_request() -> Rig {
    let mut rig = workspace_in(
        Setup::default(),
        vec![waiting_task("t1", "Add a footer", "coder")],
    );
    ask(&mut rig, "t1", &approval("shell", COMMAND), Door::OneWay);
    rig
}

/// The toolbar's agent pill, as a button.
fn pill(rig: &mut Rig) {
    rig.harness
        .get_by_role_and_label(Role::Button, "Waiting for you")
        .click();
    rig.harness.step();
    rig.harness.step();
}

fn open(rig: &Rig) -> bool {
    rig.project_screen().ui_state.permission.open
}

#[test]
fn a_long_shell_request_reads_in_plain_words_with_its_command_in_full() {
    let _trace = tracing_guard();
    let mut rig = shell_request();
    assert!(rig.has_label(TITLE));
    assert!(rig.has_label("Coder is working on “Add a footer” in todo-web."));
    assert!(rig.has_label("Run a command in your project"));
    assert!(rig.has_label("COMMAND"));
    assert!(rig.has_label(COMMAND), "the whole command, wrapped");
    assert!(rig.has_label("/work/task"), "where it runs");
    assert!(rig.has_label("one-way door"));
    assert!(rig.has_label(ONE_WAY));
    assert!(!rig.has_label("1 of 1"), "no pager for one request");
    assert!(
        !rig.has_label_containing("Leviath"),
        "the task runner stays out of sight"
    );
    rig.click("Details");
    assert!(rig.has_label_containing("Sent by Leviath, the task runner"));
    assert!(rig.has_label_containing("Allow tool call: `shell`"));
}

#[test]
fn allow_answers_shows_its_pending_state_and_settles_the_drawer_too() {
    let _trace = tracing_guard();
    let mut rig = shell_request();
    rig.commands();
    rig.click("Allow");
    assert_eq!(rig.commands(), [answer("t1", true, None)]);
    assert!(rig.has_label(SENT));
    assert!(rig.control(DENY).accesskit_node().is_disabled());
    assert!(rig.played().is_empty(), "answering is silent");

    // The specialist moves on: the request is settled everywhere.
    rig.emit(Event::TaskUpdated(Box::new(task(
        "t1",
        "Add a footer",
        TaskStatus::Running { stage: None },
    ))));
    rig.harness.run();
    assert!(!rig.has_label(TITLE));
    assert!(!open(&rig));
    assert!(!rig.has_label("Waiting for you"));
}

#[test]
fn deny_carries_the_note_that_says_why() {
    let _trace = tracing_guard();
    let mut rig = shell_request();
    rig.commands();
    rig.click(TELL);
    assert!(!rig.has_label(TELL), "the note is open");
    rig.type_into(Role::MultilineTextInput, NOTE, "  Skip the e2e install.  ");
    rig.click(DENY);
    assert_eq!(
        rig.commands(),
        [answer("t1", false, Some("Skip the e2e install."))]
    );
    assert!(rig.has_label(SENT));
    assert!(!rig.has_label_containing("Why not?"), "the note is sent");
}

#[test]
fn allow_leaves_a_tool_s_note_behind_but_answers_a_question_with_it() {
    let _trace = tracing_guard();
    let mut rig = shell_request();
    rig.commands();
    rig.click(TELL);
    rig.type_into(Role::MultilineTextInput, NOTE, "only once");
    rig.click("Allow");
    assert_eq!(rig.commands(), [answer("t1", true, None)]);

    let mut rig = workspace_in(
        Setup::default(),
        vec![waiting_task("t2", "Pick a runner", "investigator")],
    );
    ask(
        &mut rig,
        "t2",
        "Which test runner?\nOptions: vitest, jest",
        Door::TwoWay,
    );
    rig.commands();
    assert!(rig.has_label("Which test runner?"));
    assert!(rig.has_label("two-way door"));
    assert!(!rig.has_label(ONE_WAY));
    assert!(rig.has_label("Allow picks this"));
    rig.click(TELL);
    rig.type_into(Role::MultilineTextInput, NOTE, "prefer the faster one");
    rig.click("Allow: vitest");
    assert_eq!(
        rig.commands(),
        [answer("t2", true, Some("prefer the faster one"))]
    );
}

#[test]
fn dismissing_keeps_the_request_and_the_pill_brings_it_back() {
    let _trace = tracing_guard();
    let mut rig = shell_request();
    rig.click(CLOSE);
    assert!(!rig.has_label(TITLE), "set aside");
    assert!(rig.commands().is_empty(), "nothing answered");
    assert!(rig.has_label("Waiting for you"));
    // It doesn't nag: the same request does not open it again.
    ask(&mut rig, "t1", &approval("shell", COMMAND), Door::OneWay);
    assert!(!rig.has_label(TITLE));

    pill(&mut rig);
    assert!(rig.has_label(TITLE));
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(!rig.has_label(TITLE), "Escape sets it aside too");
}

#[test]
fn a_new_request_opens_the_dialog_again_on_it() {
    let _trace = tracing_guard();
    let mut rig = shell_request();
    rig.click(CLOSE);
    rig.emit(Event::TaskUpdated(Box::new(waiting_task(
        "t2",
        "Write the notes",
        "release-notes",
    ))));
    ask(
        &mut rig,
        "t2",
        &approval("write_file", "docs/notes.md"),
        Door::TwoWay,
    );
    assert!(rig.has_label(TITLE));
    assert!(rig.has_label("Write a file"));
    assert!(rig.has_label("FILE"));
    assert!(rig.has_label("Release notes is working on “Write the notes” in todo-web."));
    assert!(rig.has_label("2 of 2"));
}

#[test]
fn several_requests_page_one_of_three_and_answering_moves_on() {
    let _trace = tracing_guard();
    let mut rig = workspace_in(
        Setup::default(),
        vec![
            waiting_task("t1", "One", "coder"),
            waiting_task("t2", "Two", "coder"),
            waiting_task("t3", "Three", "coder"),
        ],
    );
    for id in ["t1", "t2", "t3"] {
        rig.emit(Event::TaskNeedsInput {
            task: TaskId(id.to_string()),
            interaction: format!("i{id}"),
            prompt: approval("shell", &format!("echo {id}")),
            door: Door::OneWay,
        });
    }
    rig.harness.run();
    rig.commands();
    assert!(rig.has_label("1 of 3"));
    assert!(rig.has_label("echo t1"));
    assert!(rig.control(PREVIOUS).accesskit_node().is_disabled());
    rig.click(NEXT);
    assert!(rig.has_label("2 of 3"));
    rig.click(NEXT);
    assert!(rig.has_label("3 of 3"));
    assert!(rig.control(NEXT).accesskit_node().is_disabled());
    rig.click(PREVIOUS);
    rig.click(PREVIOUS);
    assert!(rig.has_label("1 of 3"));

    rig.click("Allow");
    assert_eq!(rig.commands(), [answer("t1", true, None)]);
    assert!(rig.has_label("2 of 3"), "on to the next one waiting");
    assert!(rig.has_label("echo t2"));
}

#[test]
fn on_a_mac_the_pager_sits_opposite_the_traffic_lights() {
    let _trace = tracing_guard();
    let setup = Setup {
        os: OperatingSystem::Mac,
        ..Setup::default()
    };
    let mut rig = workspace_in(
        setup,
        vec![
            waiting_task("t1", "One", "coder"),
            waiting_task("t2", "Two", "coder"),
        ],
    );
    ask(&mut rig, "t1", &approval("shell", "echo one"), Door::OneWay);
    ask(&mut rig, "t2", &approval("shell", "echo two"), Door::OneWay);
    assert!(rig.has_label("1 of 2"));
    let next = rig.control(NEXT).rect().left();
    let position = rig.harness.get_by_label("1 of 2").rect().left();
    assert!(position < next, "read left to right");
    rig.click(NEXT);
    assert!(rig.has_label("2 of 2"));
    rig.click(CLOSE);
    assert!(!rig.has_label(TITLE));
}

#[test]
fn answering_in_the_drawer_settles_the_dialog() {
    let _trace = tracing_guard();
    let mut rig = shell_request();
    rig.click(CLOSE);
    rig.harness.run();
    rig.commands();
    rig.click("Tasks 1");
    rig.click("Add a footer");
    rig.click("Allow");
    assert_eq!(rig.commands(), [answer("t1", true, None)]);
    pill(&mut rig);
    assert!(rig.has_label(SENT), "the dialog knows it was answered");
    assert!(rig.control("Allow").accesskit_node().is_disabled());
}

#[test]
fn a_refused_answer_says_why_and_can_be_given_again() {
    let _trace = tracing_guard();
    let mut rig = shell_request();
    rig.click("Allow");
    rig.commands();
    rig.emit(Event::Refused {
        subject: Subject::Task(TaskId("t1".to_string())),
        message: "The request expired.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("The request expired."));
    assert!(!rig.has_label(SENT));
    assert!(!rig.control("Allow").accesskit_node().is_disabled());
}

#[test]
fn a_request_before_its_task_is_known_still_reads() {
    let _trace = tracing_guard();
    let mut rig = workspace_in(Setup::default(), Vec::new());
    rig.emit(Event::Agents(vec![AgentSummary {
        id: "coder".to_string(),
        name: "Coder".to_string(),
        description: String::new(),
        built_in: true,
        read_only: false,
        needs: Vec::new(),
        route: None,
        status: None,
    }]));
    ask(&mut rig, "t9", "Proceed with the migration?", Door::OneWay);
    assert!(rig.has_label("An agent is working in todo-web."));
    assert!(rig.has_label("Proceed with the migration?"));
    assert!(!rig.has_label("/work/task"));
}

#[test]
fn what_the_agent_says_about_a_tool_comes_with_it() {
    let _trace = tracing_guard();
    let mut rig = workspace_in(Setup::default(), vec![waiting_task("t1", "One", "coder")]);
    let prompt = "I need to read the old config first.\nAllow tool call: `read_file`?";
    ask(&mut rig, "t1", prompt, Door::TwoWay);
    assert!(rig.has_label("Use the read_file tool"));
    assert!(rig.has_label("I need to read the old config first."));
    assert!(!rig.has_label("DETAILS"), "no arguments to show");
}

#[test]
fn escape_sets_the_dialog_aside_before_the_floating_drawer() {
    let _trace = tracing_guard();
    let setup = Setup {
        size: vec2(960.0, 700.0),
        ..Setup::default()
    };
    let mut rig = workspace_in(setup, vec![waiting_task("t1", "One", "coder")]);
    assert!(rig.project_screen().ui_state.drawer_open);
    ask(&mut rig, "t1", &approval("shell", "echo one"), Door::OneWay);
    assert!(rig.has_label(TITLE));
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(!rig.has_label(TITLE));
    assert!(rig.project_screen().ui_state.drawer_open, "still open");
}

/// A new project's Project Creator, setting the project up, its scaffold
/// running.
fn generating() -> Rig {
    let mut rig = Setup {
        config: LaunchConfig {
            creator: true,
            ..config()
        },
        ..Setup::default()
    }
    .build();
    rig.commands();
    rig.emit(Event::Setup(SetupReport {
        project_state: false,
        ..ready_report()
    }));
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: Vec::new(),
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    for (step, state) in [
        (CreationStep::SaveConfig, StepState::Done),
        (CreationStep::VersionControl, StepState::Done),
        (CreationStep::Scaffold, StepState::Running),
        (CreationStep::Panels, StepState::Pending),
    ] {
        rig.emit(progress(step, state, None));
    }
    rig.harness.run();
    rig
}

fn progress(step: CreationStep, state: StepState, detail: Option<&str>) -> Event {
    Event::CreationProgress(CreationProgress {
        step,
        state,
        detail: detail.map(str::to_string),
    })
}

/// The value a progress row reads out beside its name.
fn row_value(rig: &Rig, name: &str) -> String {
    rig.harness.get_by_label(name).value().unwrap_or_default()
}

#[test]
fn the_scaffold_waits_for_your_ok_and_review_brings_the_request_back() {
    let _trace = tracing_guard();
    let mut rig = generating();
    rig.emit(Event::TaskUpdated(Box::new(waiting_task(
        "t1",
        "Scaffold the project",
        "scaffolder",
    ))));
    let prompt = approval("shell", COMMAND);
    let first = prompt.lines().next().unwrap_or_default().to_string();
    rig.emit(progress(
        CreationStep::Scaffold,
        StepState::Running,
        Some(&format!("Waiting for you: {first}")),
    ));
    ask(&mut rig, "t1", &prompt, Door::OneWay);
    assert!(rig.has_label(TITLE), "over the Project Creator");
    assert!(rig.has_label("Scaffolder is working on “Scaffold the project” in todo-web."));
    rig.click(CLOSE);
    assert!(!rig.has_label(TITLE));
    assert!(rig.has_label("Project Creator · waiting for you"));
    assert_eq!(
        row_value(&rig, "Scaffold the project: waiting for you"),
        WAITING_OK
    );
    assert!(
        !rig.has_label_containing("Allow tool call"),
        "no raw prompt"
    );

    rig.click(REVIEW);
    assert!(rig.has_label(TITLE));
    rig.commands();
    rig.click("Allow");
    assert_eq!(rig.commands(), [answer("t1", true, None)]);
    rig.click(CLOSE);
    assert_eq!(
        row_value(&rig, "Scaffold the project: running"),
        ANSWERED,
        "until the step reports again"
    );
}

#[test]
fn the_scaffolder_s_own_request_holds_the_scaffold_whatever_it_says() {
    let _trace = tracing_guard();
    let mut rig = generating();
    rig.emit(Event::TaskUpdated(Box::new(waiting_task(
        "t1",
        "Scaffold the project",
        "scaffolder",
    ))));
    rig.emit(Event::TaskUpdated(Box::new(waiting_task(
        "t2",
        "Something else",
        "coder",
    ))));
    ask(
        &mut rig,
        "t2",
        &approval("shell", "echo other"),
        Door::OneWay,
    );
    rig.click(CLOSE);
    assert!(
        rig.has_label("Scaffold the project: running"),
        "another agent's request is not the scaffold's"
    );
    ask(
        &mut rig,
        "t1",
        &approval("shell", "npm install"),
        Door::OneWay,
    );
    rig.click(CLOSE);
    assert!(rig.has_label("Scaffold the project: waiting for you"));
    assert!(rig.has_label("Generate the workspace panels: pending"));
}
