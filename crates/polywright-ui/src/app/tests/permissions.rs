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
use polywright_core::task::{ONLY_ONCE, TaskRecord};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Command, Event, Subject, TaskAnswer, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::{LaunchConfig, Rig, Setup, config, startup_commands, summary};
use crate::screens::creator::generation::{ANSWERED, REVIEW, WAITING_OK};
use crate::screens::project::permission::fit::{EDGE, EDGE_MIN};
use crate::screens::project::permission::{
    ANSWER, CANCEL, CHOOSE, CLOSE, CODE_HEIGHT, DENY, NEXT, NOTE, ONE_WAY, PREVIOUS, SENT, TITLE,
    dialog_id,
};
use crate::tests::fixtures::{conv, ready_report, task};
use crate::theme::{shell, space};
use crate::views::answers::{
    ALLOW_ALL, ALLOW_ONCE, DENY_WHY, FOR_STEP, FOR_TASK, MORE_ALLOW, MORE_DENY,
};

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
    ask_offering(rig, task, prompt, door, &[]);
}

/// [`ask`], offering the answers `offers` by word.
fn ask_offering(rig: &mut Rig, task: &str, prompt: &str, door: Door, offers: &[&str]) {
    rig.emit(Event::TaskNeedsInput {
        task: TaskId(task.to_string()),
        interaction: format!("i{task}"),
        prompt: prompt.to_string(),
        door,
        options: offers
            .iter()
            .map(|id| polywright_core::AnswerChoice::new(id, id))
            .collect(),
        call: None,
    });
    rig.harness.run();
}

/// Every answer Leviath lists for a tool approval.
const SCOPES: [&str; 5] = ["allow", "allow-stage", "allow-run", "deny", "deny-feedback"];

fn answered(task: &str, answer: TaskAnswer) -> Command {
    Command::AnswerTask {
        task: TaskId(task.to_string()),
        interaction: format!("i{task}"),
        answer,
    }
}

fn answer(task: &str, approve: bool, note: Option<&str>) -> Command {
    let note = note.map(str::to_string);
    answered(
        task,
        if approve {
            TaskAnswer::Allow { note }
        } else {
            TaskAnswer::Deny { note }
        },
    )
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
    assert!(!rig.has_label("one-way door"), "said once, in words");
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
    rig.click(MORE_DENY);
    rig.click(DENY_WHY);
    assert!(!rig.has_label(MORE_DENY), "the note is open");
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
    rig.click(MORE_DENY);
    rig.click(DENY_WHY);
    rig.type_into(Role::MultilineTextInput, NOTE, "only once");
    rig.click(CANCEL);
    // The dialog shrinks back, and settles where it is centered.
    rig.harness.run();
    assert!(rig.has_label(MORE_DENY), "back to the buttons");
    rig.click("Allow");
    assert_eq!(rig.commands(), [answer("t1", true, None)]);

    let mut rig = workspace_in(
        Setup::default(),
        vec![waiting_task("t2", "Name the branch", "investigator")],
    );
    let prompt = "What should the branch be called?\nApprove sends your note as the answer, or \
                  \"Yes\" without one";
    ask(&mut rig, "t2", prompt, Door::TwoWay);
    rig.commands();
    assert!(rig.has_label("What should the branch be called?"));
    assert!(!rig.has_label(ONE_WAY));
    assert!(!rig.has_label(ALLOW_ALL), "a question is not a command");
    rig.type_into(Role::MultilineTextInput, ANSWER, "feature/footer");
    rig.click("Allow");
    assert_eq!(rig.commands(), [answer("t2", true, Some("feature/footer"))]);
}

#[test]
fn a_choice_says_what_allow_picks() {
    let _trace = tracing_guard();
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
    assert!(rig.has_label(CHOOSE));
    // The first option is chosen until the user picks another.
    rig.click("Allow: vitest");
    let vitest = TaskAnswer::Choose {
        option: "vitest".to_string(),
    };
    assert_eq!(rig.commands(), [answered("t2", vitest)]);

    let mut rig = workspace_in(
        Setup::default(),
        vec![waiting_task("t3", "Pick a runner", "investigator")],
    );
    let prompt = "Which test runner?\nOptions:\n- vitest, in watch mode\n- jest\nApprove \
                  chooses \"vitest, in watch mode\"";
    ask(&mut rig, "t3", prompt, Door::OneWay);
    rig.commands();
    assert!(
        rig.has_label("Option: vitest, in watch mode"),
        "a comma stays in its option"
    );
    rig.click("Option: jest");
    rig.click("Allow: jest");
    let jest = TaskAnswer::Choose {
        option: "jest".to_string(),
    };
    assert_eq!(rig.commands(), [answered("t3", jest)]);
}

#[test]
fn allow_s_menu_offers_the_scopes_the_request_does() {
    let _trace = tracing_guard();
    let mut rig = workspace_in(Setup::default(), vec![waiting_task("t1", "One", "coder")]);
    ask_offering(
        &mut rig,
        "t1",
        &approval("shell", "npm test"),
        Door::OneWay,
        &SCOPES,
    );
    rig.commands();
    assert!(!rig.has_label(FOR_STEP), "behind the chevron");
    rig.click(MORE_ALLOW);
    assert!(rig.has_label(FOR_STEP));
    assert!(rig.has_label(FOR_TASK));
    rig.click(FOR_TASK);
    assert_eq!(
        rig.commands(),
        [answered("t1", TaskAnswer::option("allow-run"))]
    );
    assert!(rig.has_label(SENT));

    let mut rig = workspace_in(Setup::default(), vec![waiting_task("t2", "Two", "coder")]);
    let step_only = ["allow", "allow-stage", "deny"];
    ask_offering(
        &mut rig,
        "t2",
        &approval("shell", "npm i"),
        Door::OneWay,
        &step_only,
    );
    rig.commands();
    rig.click(MORE_ALLOW);
    assert!(!rig.has_label(FOR_TASK), "only what it offers");
    rig.click(FOR_STEP);
    assert_eq!(
        rig.commands(),
        [answered("t2", TaskAnswer::option("allow-stage"))]
    );

    // Once is the plain answer.
    let mut rig = workspace_in(Setup::default(), vec![waiting_task("t3", "Three", "coder")]);
    ask_offering(
        &mut rig,
        "t3",
        &approval("shell", "ls"),
        Door::OneWay,
        &SCOPES,
    );
    rig.commands();
    rig.click(ALLOW_ONCE);
    assert_eq!(rig.commands(), [answer("t3", true, None)]);
}

#[test]
fn a_request_that_can_only_be_allowed_once_says_why_in_the_dialog() {
    // Live run 8: Leviath keeps nothing of `$G --version`, so "for the
    // rest of this task" would have allowed it once.
    let _trace = tracing_guard();
    let mut rig = workspace_in(Setup::default(), vec![waiting_task("t1", "One", "coder")]);
    let nothing =
        |scope: &str| format!("Allow for this {scope} (nothing reusable - it will ask again)");
    let choice = polywright_core::AnswerChoice::new;
    rig.emit(Event::TaskNeedsInput {
        task: TaskId("t1".to_string()),
        interaction: "it1".to_string(),
        prompt: approval("shell", "G=/opt/tool; $G --version"),
        door: Door::OneWay,
        options: vec![
            choice("allow", "Allow once"),
            choice("allow-stage", &nothing("stage")),
            choice("allow-run", &nothing("run")),
            choice("deny", "Deny"),
        ],
        call: None,
    });
    rig.harness.run();
    rig.commands();
    assert!(open(&rig));
    assert!(rig.has_label(ONLY_ONCE));
    rig.click(ALLOW_ONCE);
    assert_eq!(rig.commands(), [answer("t1", true, None)]);
}

#[test]
fn allowing_everything_asks_first_then_turns_on_running_without_asking() {
    let _trace = tracing_guard();
    let mut rig = workspace_in(Setup::default(), vec![waiting_task("t1", "One", "coder")]);
    ask_offering(
        &mut rig,
        "t1",
        &approval("shell", "npm test"),
        Door::OneWay,
        &SCOPES,
    );
    rig.commands();
    rig.click(ALLOW_ALL);
    rig.harness.run();
    assert!(rig.has_label("Run commands without asking?"));
    assert!(
        !rig.has_label(ALLOW_ONCE),
        "the confirmation takes the buttons' place"
    );
    rig.click(CANCEL);
    rig.harness.run();
    assert!(rig.commands().is_empty());
    assert!(rig.has_label(ALLOW_ONCE));

    // Moving away leaves the confirmation behind.
    rig.click(ALLOW_ALL);
    rig.harness.run();
    rig.click(CLOSE);
    pill(&mut rig);
    assert!(!rig.has_label("Run commands without asking?"));

    rig.click(ALLOW_ALL);
    rig.harness.run();
    rig.click("Turn on");
    assert_eq!(
        rig.commands(),
        [
            answered("t1", TaskAnswer::option("allow-run")),
            Command::SetRunWithoutAsking(true),
        ]
    );
    assert!(rig.has_label(SENT));

    // A backend that lists no answers: allowed as it can be.
    let mut rig = workspace_in(Setup::default(), vec![waiting_task("t2", "Two", "coder")]);
    ask(&mut rig, "t2", &approval("shell", "npm i"), Door::OneWay);
    rig.commands();
    rig.click(ALLOW_ALL);
    rig.harness.run();
    rig.click("Turn on");
    assert_eq!(
        rig.commands(),
        [answer("t2", true, None), Command::SetRunWithoutAsking(true)]
    );
}

#[test]
fn allowing_everything_is_not_offered_once_it_is_on() {
    let _trace = tracing_guard();
    let mut rig = Setup::default().build();
    rig.commands();
    rig.answer_startup(
        SetupReport {
            run_without_asking: true,
            ..ready_report()
        },
        Vec::new(),
    );
    rig.emit(Event::Tasks(vec![waiting_task("t1", "One", "coder")]));
    rig.harness.run();
    ask(&mut rig, "t1", &approval("shell", "npm test"), Door::OneWay);
    assert!(rig.has_label(TITLE));
    assert!(!rig.has_label(ALLOW_ALL));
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
            options: Vec::new(),
            call: None,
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
    let tab = super::tasks::tasks_tab(&rig);
    rig.click(&tab);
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
        models_note: None,
        id: "coder".to_string(),
        name: "Coder".to_string(),
        description: String::new(),
        built_in: true,
        read_only: false,
        needs: Vec::new(),
        route: None,
        status: None,
        stages: Vec::new(),
        installed: None,
        update: None,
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

/// The workspace in a window `size` big, the coder's task `t1` asking to
/// run [`COMMAND`], which can only be allowed once, so the dialog says why
/// under it.
fn asking_once_in(size: egui::Vec2) -> Rig {
    asking_once(
        Setup {
            size,
            ..Setup::default()
        },
        &[("t1", COMMAND)],
    )
}

/// The workspace set up as `setup`, each task of `asks` asking to run its
/// command, which can only be allowed once.
fn asking_once(setup: Setup, asks: &[(&str, &str)]) -> Rig {
    let records = asks
        .iter()
        .map(|(task, _)| waiting_task(task, "One", "coder"))
        .collect();
    let mut rig = workspace_in(setup, records);
    let nothing =
        |scope: &str| format!("Allow for this {scope} (nothing reusable - it will ask again)");
    let choice = polywright_core::AnswerChoice::new;
    for (task, command) in asks {
        rig.emit(Event::TaskNeedsInput {
            task: TaskId(task.to_string()),
            interaction: format!("i{task}"),
            prompt: approval("shell", command),
            door: Door::OneWay,
            options: vec![
                choice("allow", "Allow once"),
                choice("allow-stage", &nothing("stage")),
                choice("allow-run", &nothing("run")),
                choice("deny", "Deny"),
            ],
            call: None,
        });
    }
    rig.harness.run();
    rig.commands();
    assert!(rig.has_label(ONLY_ONCE));
    rig
}

/// The workspace set up as `setup`, each task of `asks` asking to run its
/// command, offering no answers but the plain ones.
fn asking(setup: Setup, asks: &[(&str, &str)]) -> Rig {
    let records = asks
        .iter()
        .map(|(task, _)| waiting_task(task, "One", "coder"))
        .collect();
    let mut rig = workspace_in(setup, records);
    for (task, command) in asks {
        ask(&mut rig, task, &approval("shell", command), Door::OneWay);
    }
    rig.commands();
    rig
}

/// A command long enough that its block scrolls in a short window.
fn long_command() -> String {
    [COMMAND; 3].join(" && ")
}

/// The smallest window PolyWright allows.
fn smallest() -> egui::Vec2 {
    vec2(shell::WINDOW_MIN[0], shell::WINDOW_MIN[1])
}

/// Whether "Details" shows, whole, between the dialog's title and its buttons.
fn details_show(rig: &Rig) -> bool {
    let details = rig.harness.get_by_label("Details").rect();
    let title = rig.harness.get_by_label(TITLE).rect();
    let deny = rig.control(DENY).rect();
    // The body ends `S16` above the buttons: a row past that is clipped.
    details.top() >= title.bottom() && details.bottom() <= deny.top() - space::S16 + 0.5
}

/// The command's block: from under its label to the folder line under it.
fn code_block(rig: &Rig) -> egui::Rect {
    let label = rig.harness.get_by_label("COMMAND").rect();
    let folder = rig.harness.get_by_label("/work/task").rect();
    egui::Rect::from_x_y_ranges(label.x_range(), label.bottom()..=folder.top())
}

/// The command's text, all of it, wherever it is scrolled to.
fn code_text<'a>(rig: &'a Rig, command: &'a str) -> egui_kittest::Node<'a> {
    rig.harness.get_by_label(command)
}

/// The dialog's outer rect, its frame included.
fn dialog_rect(rig: &Rig) -> egui::Rect {
    rig.harness
        .ctx
        .memory(|memory| memory.area_rect(dialog_id()))
        .expect("the dialog is shown")
}

#[test]
fn the_whole_ask_fits_a_960x620_window() {
    // Issue #239: at 960x620 the note on how long an approval lasts pushed
    // "Details" out of the dialog's body, with nothing to say it was there,
    // while the command's block kept its full height.
    let _trace = tracing_guard();
    let size = vec2(960.0, 620.0);
    let rig = asking_once_in(size);
    assert!(details_show(&rig), "Details is hidden");
    assert_edges(&rig, size, EDGE_MIN);
    // With a long command too, the command is down to its least and the
    // gap gives the rest: still every row shows.
    let setup = Setup {
        size,
        ..Setup::default()
    };
    let rig = asking_once(setup, &[("t1", &long_command())]);
    assert!(details_show(&rig), "Details is hidden under a long command");
    // A long command shortens to keep the dialog its full gap from the
    // window's edges.
    let setup = Setup {
        size,
        ..Setup::default()
    };
    let rig = asking(setup, &[("t1", &long_command())]);
    assert!(details_show(&rig), "Details is hidden");
    assert_edges(&rig, size, EDGE);
}

/// The dialog stays at least `gap` from the top and bottom of a window
/// `size` big.
fn assert_edges(rig: &Rig, size: egui::Vec2, gap: f32) {
    let dialog = dialog_rect(rig);
    assert!(
        dialog.top() >= gap - 0.5 && dialog.bottom() <= size.y - gap + 0.5,
        "{dialog:?} is nearer the window's edges than {gap}"
    );
}

#[test]
fn at_the_smallest_window_the_edges_give_way_before_details_hides() {
    let _trace = tracing_guard();
    let setup = Setup {
        size: smallest(),
        ..Setup::default()
    };
    let rig = asking(setup, &[("t1", COMMAND)]);
    assert!(details_show(&rig), "Details is hidden");
    assert_edges(&rig, smallest(), EDGE_MIN);
    // With the note on how long an approval lasts too, the body scrolls
    // once the gap is at its least.
    let rig = asking_once_in(smallest());
    assert_edges(&rig, smallest(), EDGE_MIN);
}

#[test]
fn a_short_window_shortens_the_command_and_a_tall_one_shows_it_whole() {
    let _trace = tracing_guard();
    let command = long_command();
    let in_size = |size| {
        asking(
            Setup {
                size,
                ..Setup::default()
            },
            &[("t1", &command)],
        )
    };
    let tall = in_size(vec2(1280.0, 800.0));
    let text = code_text(&tall, &command).rect().height();
    assert!(text < CODE_HEIGHT, "the test's command fits the block");
    assert!(code_block(&tall).height() > text, "shown whole");
    let short = in_size(smallest());
    let block = code_block(&short).height();
    assert!(block < text, "{block} is not shortened from {text}");
    assert!(details_show(&short), "so that Details shows");
}

#[test]
fn opening_details_leaves_the_command_as_tall_as_it_was() {
    // Details is read on purpose and the body scrolls to it: the command
    // never shrinks for it, which made the layout jump under the pointer.
    let _trace = tracing_guard();
    let command = long_command();
    let mut rig = asking(Setup::default(), &[("t1", &command)]);
    let before = code_block(&rig).height();
    rig.click("Details");
    assert!(
        rig.has_label_containing("Sent by Leviath"),
        "Details opened"
    );
    assert_eq!(code_block(&rig).height(), before);
}

#[test]
fn the_next_request_shows_its_command_from_the_first_line() {
    // Each request's command scrolls on its own: the user must never be
    // asked to allow a command whose beginning is scrolled away.
    let _trace = tracing_guard();
    // Longer than the block ever grows, so it scrolls in any window.
    let command = [long_command(), long_command()].join(" && ");
    let setup = Setup {
        size: smallest(),
        ..Setup::default()
    };
    let mut rig = asking(setup, &[("t1", &command), ("t2", &command)]);
    let block = code_block(&rig);
    rig.harness.hover_at(block.center());
    rig.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -400.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    rig.harness.run();
    let scrolled = code_text(&rig, &command).rect();
    assert!(scrolled.top() < block.top(), "the first command scrolled");
    rig.click(NEXT);
    assert!(rig.has_label("2 of 2"));
    let block = code_block(&rig);
    let text = code_text(&rig, &command).rect();
    assert!(
        text.top() >= block.top(),
        "{text:?} starts above its block {block:?}"
    );
}

#[test]
fn the_first_frame_after_paging_is_already_laid_out() {
    let _trace = tracing_guard();
    let setup = Setup {
        size: smallest(),
        ..Setup::default()
    };
    let mut rig = asking(setup, &[("t1", &long_command()), ("t2", "npm test")]);
    rig.control(NEXT).click();
    // The click lands in this frame; the next one draws the second request.
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label("2 of 2"));
    let first = (dialog_rect(&rig), code_block(&rig));
    rig.harness.run();
    assert_eq!((dialog_rect(&rig), code_block(&rig)), first);
}

#[test]
fn a_fractional_scale_settles() {
    // At 125% and 150% layouts round to the pixel grid, which could make
    // the dialog's measure of itself alternate between two for ever.
    let _trace = tracing_guard();
    for scale in [1.25, 1.5] {
        let rig = asking(
            Setup {
                size: smallest(),
                scale,
                ..Setup::default()
            },
            &[("t1", &long_command())],
        );
        assert!(details_show(&rig), "Details is hidden at {scale}");
    }
}

#[test]
fn at_the_smallest_window_the_body_scrolls_to_every_row() {
    let _trace = tracing_guard();
    let mut rig = asking_once_in(smallest());
    rig.click(MORE_DENY);
    rig.click(DENY_WHY);
    rig.harness.get_by_label("Details").scroll_to_me();
    rig.harness.run();
    assert!(details_show(&rig), "Details is out of reach");
}

#[test]
fn the_note_for_deny_keeps_the_dialog_in_the_smallest_window() {
    let _trace = tracing_guard();
    let mut rig = asking_once_in(smallest());
    rig.click(MORE_DENY);
    rig.click(DENY_WHY);
    assert!(rig.has_label(NOTE));
    let deny = rig.control(DENY).rect();
    assert!(deny.bottom() <= smallest().y, "{deny:?} is off the window");
    let note = rig.control(NOTE).rect();
    assert!(note.bottom() <= deny.top(), "the note field shows");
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

/// A new project being set up from its chat, its scaffold running.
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
        retries: Vec::new(),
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
    assert!(rig.has_label(TITLE), "over the workspace");
    assert!(rig.has_label("Scaffolder is working on “Scaffold the project” in todo-web."));
    rig.click(CLOSE);
    assert!(!rig.has_label(TITLE));
    assert!(rig.has_label("waiting for you"), "the setup card's tag");
    assert_eq!(
        row_value(&rig, "Set up the project: waiting for you"),
        WAITING_OK
    );
    assert!(
        !rig.has_label_containing("Allow tool call"),
        "no raw prompt"
    );

    rig.reveal_and_click(REVIEW);
    assert!(rig.has_label(TITLE));
    rig.commands();
    rig.click("Allow");
    assert_eq!(rig.commands(), [answer("t1", true, None)]);
    rig.click(CLOSE);
    assert!(
        rig.has_label(ANSWERED),
        "until the step reports again, on the line of what is happening now"
    );
    assert!(!rig.has_label("Set up the project: waiting for you"));
}

#[test]
fn the_live_view_s_coder_asking_to_run_a_command_holds_its_row() {
    use polywright_core::worker::{SetupSpend, StepSpend};
    let _trace = tracing_guard();
    let mut rig = generating();
    rig.emit(progress(CreationStep::Scaffold, StepState::Done, None));
    rig.emit(progress(CreationStep::LiveView, StepState::Running, None));
    rig.emit(progress(CreationStep::Panels, StepState::Running, None));
    rig.emit(Event::TaskUpdated(Box::new(waiting_task(
        "t_view",
        "Add the live view client",
        "coder",
    ))));
    // The task setting up recorded for the live view is its coder.
    rig.emit(Event::SetupSpent(SetupSpend {
        steps: vec![StepSpend {
            step: CreationStep::LiveView,
            micros: 0,
            unknown: false,
            running: true,
            tasks: vec![polywright_core::TaskId("t_view".to_string())],
        }],
        turns: Default::default(),
    }));
    ask(
        &mut rig,
        "t_view",
        &approval("shell", "godot --headless"),
        Door::OneWay,
    );
    rig.click(CLOSE);
    assert_eq!(
        row_value(&rig, "Add the live view client: waiting for you"),
        WAITING_OK
    );
    // The coder's request is not the panels'.
    rig.reveal_and_click(crate::screens::creator::generation::DETAILS);
    assert!(rig.has_label("Generate the workspace panels: running"));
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
    rig.reveal_and_click(crate::screens::creator::generation::DETAILS);
    assert!(
        rig.has_label("Set up the project: running"),
        "another agent's request is not the scaffold's"
    );
    ask(
        &mut rig,
        "t1",
        &approval("shell", "npm install"),
        Door::OneWay,
    );
    rig.click(CLOSE);
    assert!(rig.has_label("Set up the project: waiting for you"));
    assert!(rig.has_label("Generate the workspace panels: pending"));
}
