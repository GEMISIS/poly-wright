//! A file a landing left to the user and a proposed panel, end to end through [`ChatState`] and a
//! [`Session`]: printed once, listed by `/help` only while one waits,
//! answered by a typed command, put back only by its own refusal, and
//! named at the end of the input as holding nothing up.

use polywright_core::conversation::ConversationKind;
use polywright_core::task::ConflictChoice;
use polywright_core::{ConversationId, StepState, Subject, TaskId};

use super::help::{CONFLICT_HELP, NOW_HEADING, PANEL_HELP};
use super::input::{Input, parse};
use super::*;
use crate::fakes::{FakeService, Keys, agents_step, conflicted, ready_report, workspace_with};

fn opened(creator: bool) -> Event {
    let kind = match creator {
        true => ConversationKind::Creator(CreatorMode::NewProject),
        false => ConversationKind::ProjectAgent,
    };
    Event::ConversationOpened {
        conversation: ConversationId("conv_1".to_string()),
        messages: Vec::new(),
        kind,
    }
}

fn open() -> ChatState {
    let mut state = ChatState::default();
    state.apply(opened(false));
    state
}

fn refused(subject: Subject, message: &str) -> Event {
    Event::Refused {
        subject,
        message: message.to_string(),
    }
}

fn sent(said: &str, command: Command) -> Plan {
    Plan::SendAll {
        said: said.to_string(),
        commands: vec![command],
        wait: Wait::Settle,
    }
}

fn conflict() -> Event {
    Event::TaskUpdated(Box::new(conflicted("task_1", &[("a.txt", "x")], false)))
}

fn proposed() -> Event {
    Event::Workspace(workspace_with(&[("notes", "Notes", "", false)]))
}

#[test]
fn help_lists_each_one_s_commands_only_while_it_waits() {
    let mut state = open();
    state.apply(conflict());
    state.apply(proposed());
    assert_eq!(
        state.plan(Input::Help),
        Plan::Say(format!("{HELP}{NOW_HEADING}{CONFLICT_HELP}{PANEL_HELP}"))
    );
    // Settled and kept elsewhere: none waits.
    let mut landed = conflicted("task_1", &[], false);
    landed.disposition = polywright_core::task::TaskDisposition::Landed;
    state.apply(Event::TaskUpdated(Box::new(landed)));
    state.apply(Event::Workspace(workspace_with(&[(
        "notes", "Notes", "", true,
    )])));
    assert_eq!(state.plan(Input::Help), Plan::Say(HELP.to_string()));
}

#[test]
fn a_conflict_is_settled_by_resolve_and_put_back_only_by_its_own_refusal() {
    let mut state = open();
    let text = state.apply(conflict());
    assert!(
        text.contains("conflict 1: This task and your edits both changed a.txt\n"),
        "{text}"
    );
    assert_eq!(state.apply(conflict()), "", "a repeat");
    assert_eq!(
        state.plan(parse("/resolve 1 theirs")),
        sent(
            "conflict 1: Use the task's.\n",
            Command::ResolveConflict {
                task: TaskId("task_1".to_string()),
                path: "a.txt".to_string(),
                choice: ConflictChoice::UseTheirs,
            }
        )
    );
    state.expect(Wait::Settle);
    assert!(!state.done(), "until the task comes back");
    // Another file's refusal, and the task's, are not its answer.
    let other = Subject::Conflict {
        task: TaskId("task_1".to_string()),
        path: "b.txt".to_string(),
    };
    assert_eq!(state.apply(refused(other, "No.")), "refused: No.\n");
    assert_eq!(
        state.apply(refused(
            Subject::Task(TaskId("task_1".to_string())),
            "Busy."
        )),
        "refused: Busy.\n"
    );
    assert!(!state.done());
    let own = Subject::Conflict {
        task: TaskId("task_1".to_string()),
        path: "a.txt".to_string(),
    };
    assert_eq!(
        state.apply(refused(own, "PolyWright couldn't settle that file.")),
        "refused: PolyWright couldn't settle that file.\nconflict 1 waits for you again: /resolve 1 \
         mine: Keep mine; /resolve 1 theirs: Use the task's; /compare 1 shows the two versions.\n"
    );
    assert!(state.done());
    assert_eq!(
        state.plan(parse("/compare")),
        Plan::Say(
            "conflict 1, your version against the task's:\n@@ -1 +1 @@\n-mine\n+theirs\n".into()
        )
    );
}

#[test]
fn a_proposed_panel_is_kept_or_removed_and_put_back_only_by_its_own_refusal() {
    let mut state = open();
    let text = state.apply(proposed());
    assert!(text.starts_with("proposed panel 1: Notes ("), "{text}");
    assert_eq!(state.apply(proposed()), "", "a repeat");
    assert_eq!(
        state.plan(parse("/decline 1")),
        sent(
            "proposed panel 1: Remove.\n",
            Command::RemoveView("notes".to_string())
        )
    );
    state.expect(Wait::Settle);
    assert!(!state.done(), "until the workspace comes");
    assert_eq!(state.apply(proposed()), "", "an older workspace");
    assert_eq!(
        state.apply(refused(Subject::View("board".to_string()), "No.")),
        "refused: No.\n"
    );
    assert!(!state.done());
    assert_eq!(
        state.apply(refused(
            Subject::View("notes".to_string()),
            "Could not save the workspace."
        )),
        "refused: Could not save the workspace.\nproposed panel 1 waits for you again: /accept 1: \
         Keep it; /decline 1: Remove.\n"
    );
    assert!(state.done());
}

#[test]
fn a_refusal_for_what_is_already_gone_says_only_the_refusal() {
    let mut state = open();
    state.apply(conflict());
    state.apply(proposed());
    let _ = state.plan(parse("/resolve 1 mine"));
    let _ = state.plan(parse("/accept 2"));
    // What is true first: the task without the file, the workspace without
    // the panel, as the service sends them before its refusals.
    let settled = conflicted("task_1", &[], false);
    state.apply(Event::TaskUpdated(Box::new(settled)));
    state.apply(Event::Workspace(workspace_with(&[])));
    let file = Subject::Conflict {
        task: TaskId("task_1".to_string()),
        path: "a.txt".to_string(),
    };
    let gone = "That file is settled already.";
    assert_eq!(
        state.apply(refused(file, gone)),
        format!("refused: {gone}\n")
    );
    let missing = "There is no view called \"notes\".";
    assert_eq!(
        state.apply(refused(Subject::View("notes".to_string()), missing)),
        format!("refused: {missing}\n")
    );
    assert_eq!(state.plan(Input::Help), Plan::Say(HELP.to_string()));
    // A task gone from the full list takes its waiting files with it.
    state.apply(conflict());
    let text = state.apply(Event::Tasks(Vec::new()));
    assert_eq!(text, "conflict 1 no longer waits for you.\n");
}

#[test]
fn none_of_them_holds_setting_up_and_the_end_of_the_input_names_them_so() {
    let mut state = ChatState::default();
    state.apply(opened(true));
    state.apply(Event::CreationProgress(
        polywright_core::CreationProgress::new(
            polywright_core::CreationStep::Panels,
            StepState::Running,
            None,
        ),
    ));
    for event in [conflict(), proposed()] {
        state.apply(event);
        state.expect(Wait::Settle);
        assert!(!state.done(), "setting up goes on");
    }
    // Setting up ends with them still waiting.
    state.apply(Event::CreationProgress(agents_step(StepState::Done, &[])));
    state.input_over = true;
    assert_eq!(
        state.left_waiting(),
        "Also waiting for you, holding nothing up: conflict 1 (a.txt), proposed panel 2 \
         (Notes). `polywright chat` in this project shows them again to be \
         answered.\n"
    );
}

#[test]
fn the_session_reads_the_tasks_and_the_workspace_as_it_opens() {
    let service = FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![opened(false)],
            Command::LoadTasks => vec![Event::Tasks(vec![conflicted(
                "task_1",
                &[("a.txt", "x")],
                false,
            )])],
            Command::ReadWorkspace => vec![proposed()],
            _ => Vec::new(),
        },
        Vec::new(),
    );
    let link = service.link();
    let mut keys = Keys::typing(b"");
    let mut out = Vec::new();
    let wait = || service.wait();
    Session::new(&link, &mut keys, false, &mut out, &wait)
        .run()
        .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.contains("conflict 1: This task and your edits"),
        "{out}"
    );
    assert!(out.contains("proposed panel 2: Notes ("), "{out}");
    assert!(
        !out.contains("No tasks yet."),
        "the opening's read is no listing: {out}"
    );
}
