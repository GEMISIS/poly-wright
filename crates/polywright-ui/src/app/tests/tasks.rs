//! Tasks: their cards in the conversation (status, sub-agents, elapsed
//! time, the specialist's requests, where their changes stand) and the
//! drawer's Tasks tab (its label, the grouped list, one task in detail), and
//! stopping a task from its card or its details.

use eframe::egui::accesskit::Role;
use polywright_audio::Cue;
use polywright_core::conversation::{Message, MessageContent, Role as Who};
use polywright_core::decision::Door;
use polywright_core::report::{
    Beyond, Blocked, Check, CheckedReport, CodeReport, Finding, Outcome, TaskReport, Verdict,
    Verified,
};
use polywright_core::task::{
    COVERS_ONLY, ChangedFile, FileChange, ONLY_ONCE, TaskDisposition, TaskLanding, TaskRecord,
    TaskResult,
};
use polywright_core::{Command, Event, TaskAnswer, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::screens::project::drawer::tasks::{BACK, NO_TASKS};
use crate::screens::project::drawer::{TASKS, tasks_note};
use crate::screens::project::permission::{ANSWER, CLOSE, TITLE};
use crate::tests::fixtures::{
    conflicted_task, finished_task, landed_task, message, message_at, open_conflict, ready_report,
    task, task_at,
};
use crate::views::answers::{
    ALLOW_ALL, ALLOW_ONCE, DENY_WHY, FOR_STEP, FOR_TASK, MORE_ALLOW, MORE_DENY,
};
use crate::views::landing::{
    DECIDE, LAND_ANYWAY, LAND_ANYWAY_BUTTON, SEE_CHANGES, SEE_WHAT_IT_DID, STOPPED_NOTE, TRY_AGAIN,
    UNDO, UNDO_BUTTON, land_title, undo_title,
};
use crate::views::task_card::{
    DETAILS, KEEP_GOING, NOTE_HINT, OTHER_OPTION_HINT, STOP, STOP_BODY, STOPPING, WHY_NOT,
    stop_name, stop_question,
};
use crate::views::{DrawerTab, Page};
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

/// A rig whose conversation opened with `messages`.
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

fn update(rig: &mut Rig, record: polywright_core::task::TaskRecord) {
    rig.emit(Event::TaskUpdated(Box::new(record)));
    settle(rig);
}

/// The Tasks tab's name, as screen readers know it: "Tasks", and its note
/// when it has one, such as "Tasks, 1 running".
pub(crate) fn tasks_tab(rig: &Rig) -> String {
    match tasks_note(&rig.project_screen().model.tasks) {
        Some(note) => format!("{TASKS}, {}", note.text),
        None => TASKS.to_string(),
    }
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
fn a_running_task_shows_its_stage_time_and_sub_agents() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    let mut running = task(
        "t1",
        "Add a footer",
        TaskStatus::Running {
            stage: Some("implement".to_string()),
        },
    );
    running.sub_agents = 2;
    update(&mut rig, running.clone());
    assert!(rig.has_label("Working"));
    assert!(rig.has_label("Building"), "the stage, in a word");
    assert!(!rig.has_label("implement"), "never its raw name");
    assert!(rig.has_label("+2 sub-agents"));
    assert!(rig.has_label_containing(" h "), "elapsed since 1970");
    assert!(!rig.has_label(SEE_CHANGES));

    running.sub_agents = 0;
    running.status = TaskStatus::Queued;
    update(&mut rig, running);
    assert!(rig.has_label("Queued"));
    assert!(!rig.has_label("+2 sub-agents"));
}

#[test]
fn details_opens_the_task_in_the_tasks_tab() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    update(&mut rig, task("t1", "Add a footer", TaskStatus::Starting));
    assert!(rig.has_label("Starting"));
    rig.click(DETAILS);
    let ui_state = &rig.project_screen().ui_state;
    assert_eq!(ui_state.drawer_tab, DrawerTab::Tasks);
    assert_eq!(ui_state.chat.task, Some(id()));
    assert!(rig.has_label(BACK));
    assert!(rig.has_label("REQUEST"));
    assert!(rig.has_label("Do it"));
}

/// A rig whose task `t1` waits for an answer to `prompt`.
fn asking(prompt: &str, door: Door) -> Rig {
    asking_offering(prompt, door, &[])
}

/// [`asking`], the request offering the answers `offers` by word.
fn asking_offering(prompt: &str, door: Door, offers: &[&str]) -> Rig {
    let options = offers
        .iter()
        .map(|id| polywright_core::AnswerChoice::new(id, id))
        .collect();
    asking_with(prompt, door, options)
}

/// [`asking_offering`], with the answers labelled as `options` says.
fn asking_with(prompt: &str, door: Door, options: Vec<polywright_core::AnswerChoice>) -> Rig {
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
        door,
        options,
        call: None,
    });
    rig.harness.run();
    decide_later(&mut rig);
    rig
}

/// Close the permission dialog the request opened, to answer it in the
/// drawer instead.
fn decide_later(rig: &mut Rig) {
    assert!(rig.has_label(TITLE), "the request opens the dialog");
    rig.click(CLOSE);
    rig.harness.run();
    assert!(!rig.has_label(TITLE));
}

fn answered(answer: TaskAnswer) -> Command {
    Command::AnswerTask {
        task: id(),
        interaction: "i3".to_string(),
        answer,
    }
}

fn allow(note: Option<&str>) -> Command {
    answered(TaskAnswer::Allow {
        note: note.map(str::to_string),
    })
}

fn deny(note: Option<&str>) -> Command {
    answered(TaskAnswer::Deny {
        note: note.map(str::to_string),
    })
}

/// The prompt of a question asking for words.
const NAME_IT: &str = "What should the branch be called?\nApprove sends your note as the \
    answer, or \"Yes\" without one";

#[test]
fn a_question_asking_for_words_is_answered_in_them() {
    let _trace = tracing_guard();
    let mut rig = asking(NAME_IT, Door::OneWay);
    assert!(rig.has_label("Waiting for you"));
    assert!(rig.has_label("What should the branch be called?"));
    assert!(!rig.has_label("one-way door"), "the card stays quiet");
    rig.type_into(Role::TextInput, ANSWER, " feature/footer ");
    rig.click("Allow");
    assert_eq!(rig.commands(), [allow(Some("feature/footer"))]);
    assert!(rig.played().is_empty(), "answering is silent");
    assert!(rig.has_label("Answer sent. Waiting for the specialist…"));
}

#[test]
fn a_specialist_s_request_is_denied_without_a_note() {
    let _trace = tracing_guard();
    let mut rig = asking("Delete the old file?", Door::TwoWay);
    assert!(!rig.has_label(WHY_NOT), "the note waits behind Deny");
    rig.click("Deny");
    assert_eq!(rig.commands(), [deny(None)]);
}

#[test]
fn a_specialist_s_choice_says_what_allow_picks() {
    let _trace = tracing_guard();
    let prompt = "Which test runner should I use?\nOptions:\n- vitest\n- jest\nApprove \
        chooses \"vitest\"; Deny with a note to pick another.";
    let mut rig = asking(prompt, Door::OneWay);
    rig.click("Allow: vitest");
    let vitest = TaskAnswer::Choose {
        option: "vitest".to_string(),
    };
    assert_eq!(rig.commands(), [answered(vitest)]);
}

#[test]
fn any_option_of_a_specialist_s_choice_can_be_picked_on_its_card() {
    let _trace = tracing_guard();
    let prompt = "Which test runner?\nOptions:\n- vitest\n- jest\nApprove chooses \"vitest\"";
    let mut rig = asking(prompt, Door::OneWay);
    rig.click("Option: jest");
    assert!(rig.has_label("Allow: jest"), "Allow sends the one chosen");
    rig.click("Allow: jest");
    let jest = TaskAnswer::Choose {
        option: "jest".to_string(),
    };
    assert_eq!(rig.commands(), [answered(jest)]);
}

#[test]
fn another_option_is_picked_by_denying_with_its_name() {
    let _trace = tracing_guard();
    let mut rig = asking("Which test runner?\nOptions: vitest, jest", Door::OneWay);
    assert!(
        rig.has_label("Allow: vitest"),
        "the first option by default"
    );
    rig.click(MORE_DENY);
    rig.click(DENY_WHY);
    let hint = rig
        .harness
        .get_by_role_and_label(Role::TextInput, WHY_NOT)
        .accesskit_node()
        .placeholder()
        .map(str::to_string);
    assert_eq!(hint.as_deref(), Some(OTHER_OPTION_HINT));
    // Cancel goes back to the buttons; the note is kept.
    rig.type_into(Role::TextInput, WHY_NOT, "jest");
    rig.click("Cancel");
    assert!(!rig.has_label(WHY_NOT));
    rig.click(MORE_DENY);
    rig.click(DENY_WHY);
    rig.click("Deny");
    assert_eq!(rig.commands(), [deny(Some("jest"))]);
}

#[test]
fn a_tool_s_denial_note_says_why() {
    let _trace = tracing_guard();
    let mut rig = asking(&tool_prompt("npm test"), Door::OneWay);
    assert!(rig.has_label("Run npm test"));
    rig.click(MORE_DENY);
    rig.click(DENY_WHY);
    let hint = rig
        .harness
        .get_by_role_and_label(Role::TextInput, WHY_NOT)
        .accesskit_node()
        .placeholder()
        .map(str::to_string);
    assert_eq!(hint.as_deref(), Some(NOTE_HINT));
    rig.type_into(Role::TextInput, WHY_NOT, "unit tests only");
    rig.click("Deny");
    assert_eq!(rig.commands(), [deny(Some("unit tests only"))]);
}

/// A tool approval's prompt, as the project service writes it.
fn tool_prompt(command: &str) -> String {
    let line = format!("shell: {command}");
    format!("Allow tool call: `shell`?\n{line}\nApprove runs \"{line}\" once")
}

/// Every answer Leviath lists for a tool approval.
const SCOPES: [&str; 5] = ["allow", "allow-stage", "allow-run", "deny", "deny-feedback"];

#[test]
fn a_card_offers_the_same_scopes_as_the_dialog() {
    let _trace = tracing_guard();
    let mut rig = asking_offering(&tool_prompt("npm test"), Door::OneWay, &SCOPES);
    rig.click(MORE_ALLOW);
    assert!(rig.has_label(FOR_TASK));
    assert!(rig.has_label(ALLOW_ALL));
    rig.click(FOR_STEP);
    assert_eq!(
        rig.commands(),
        [answered(TaskAnswer::option("allow-stage"))]
    );

    let mut rig = asking_offering(&tool_prompt("npm i"), Door::OneWay, &SCOPES);
    rig.click(ALLOW_ONCE);
    assert_eq!(rig.commands(), [allow(None)]);
}

#[test]
fn a_card_allows_everything_only_once_confirmed() {
    let _trace = tracing_guard();
    let mut rig = asking_offering(&tool_prompt("npm test"), Door::OneWay, &SCOPES);
    rig.click(MORE_ALLOW);
    rig.click(ALLOW_ALL);
    rig.harness.run();
    assert!(rig.has_label("Run commands without asking?"));
    assert!(rig.commands().is_empty(), "not yet");
    rig.click("Turn on");
    assert_eq!(
        rig.commands(),
        [
            answered(TaskAnswer::option("allow-run")),
            Command::SetRunWithoutAsking(true),
        ]
    );
    assert_eq!(rig.project_screen().ui_state.answers.confirming, None);
}

/// Leviath's answers for a tool approval whose scopes keep `covers`, or
/// nothing, in its own words.
fn leviath_answers(covers: Option<&str>) -> Vec<polywright_core::AnswerChoice> {
    let scope = |scope: &str| match covers {
        Some(what) => format!("Allow {what} for this {scope}"),
        None => format!("Allow for this {scope} (nothing reusable - it will ask again)"),
    };
    let choice = polywright_core::AnswerChoice::new;
    vec![
        choice("allow", "Allow once"),
        choice("allow-stage", &scope("stage")),
        choice("allow-run", &scope("run")),
        choice("deny", "Deny"),
        choice("deny-feedback", "Deny with feedback"),
    ]
}

#[test]
fn a_card_that_can_only_allow_once_says_why() {
    // Live run 8: "for the rest of this task" on a command Leviath keeps
    // nothing of allowed it once, and the task asked again.
    let _trace = tracing_guard();
    let prompt = tool_prompt("G=/opt/tool; $G --version");
    let mut rig = asking_with(&prompt, Door::OneWay, leviath_answers(None));
    assert!(rig.has_label(ONLY_ONCE));
    assert!(!rig.has_label(COVERS_ONLY));
    rig.click(MORE_ALLOW);
    assert!(!rig.has_label(FOR_TASK), "a scope that keeps nothing");
    // Allowing everything allows this one once, not "for the run".
    rig.click(ALLOW_ALL);
    rig.harness.run();
    rig.click("Turn on");
    assert_eq!(
        rig.commands(),
        [allow(None), Command::SetRunWithoutAsking(true)]
    );

    let mut rig = asking_with(&prompt, Door::OneWay, leviath_answers(None));
    rig.click(ALLOW_ONCE);
    assert_eq!(rig.commands(), [allow(None)]);

    // A scope that names programs says what a later command needs.
    let rig = asking_with(&prompt, Door::OneWay, leviath_answers(Some("npm test")));
    assert!(rig.has_label(COVERS_ONLY));
    assert!(!rig.has_label(ONLY_ONCE));
}

#[test]
fn calls_allowed_without_asking_are_recorded_quietly() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    let mut record = task("t1", "Add a footer", TaskStatus::Running { stage: None });
    record.auto_approved = vec!["shell: npm test".to_string()];
    update(&mut rig, record.clone());
    assert!(rig.has_label("1 call allowed without asking"));
    record
        .auto_approved
        .push("shell: npm run build".to_string());
    update(&mut rig, record);
    assert!(rig.has_label("2 calls allowed without asking"));
    rig.click(DETAILS);
    assert!(rig.has_label("ALLOWED WITHOUT ASKING"));
    assert!(rig.has_label("shell: npm run build"));
}

#[test]
fn a_task_says_how_its_agent_ran() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    let mut record = task("t1", "Add a footer", TaskStatus::Running { stage: None });
    update(&mut rig, record.clone());
    assert!(!rig.has_label_containing("Agent: "));
    record.runs_as = Some("installed blueprint polywright-coder@0123456789ab".to_string());
    update(&mut rig, record.clone());
    assert!(rig.has_label("Agent: installed blueprint polywright-coder@0123456789ab"));
    assert_eq!(
        crate::views::task_card::runs_as_text(&record).as_deref(),
        Some("Agent: installed blueprint polywright-coder@0123456789ab")
    );
}

#[test]
fn a_request_that_is_only_options_still_shows_them() {
    let _trace = tracing_guard();
    let rig = asking("Options: yes, no", Door::OneWay);
    assert!(rig.has_label("Allow: yes"));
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
            details: None,
        },
        90,
    );
    let mut rig = rig_with(vec![started(), finished]);
    rig.emit(Event::Tasks(vec![TaskRecord {
        created_at: task_at("t1", "", TaskStatus::Succeeded, 30).created_at,
        ..landed_task("t1", "Add a footer", &["footer.html", "footer.css"])
    }]));
    rig.harness.run();
    assert!(rig.has_label("Done"));
    assert!(rig.has_label("1 min"));
    assert!(rig.has_label("Done: Add a footer"));
    assert!(rig.has_label("Added a footer."));
    assert!(rig.has_label("Landed · 2 files"));

    rig.click(SEE_CHANGES);
    assert_eq!(rig.project_screen().ui_state.page, Page::History);
    assert_eq!(rig.project_screen().ui_state.selected_task, Some(id()));
    assert_eq!(rig.commands(), [Command::LoadDiff(id())]);
}

#[test]
fn a_finished_task_says_what_it_cost() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    let mut record = landed_task("t1", "Draw a slime", &["slime.png"]);
    if let Some(result) = record.result.as_mut() {
        result.cost_micros = Some(290_654);
    }
    update(&mut rig, record.clone());
    assert!(rig.has_label("Cost: $0.29"));
    if let Some(result) = record.result.as_mut() {
        result.cost_micros = Some(3);
    }
    update(&mut rig, record.clone());
    assert!(rig.has_label("Cost: <$0.01"));
    // The looks it asked for count too, from the ledger of calls; a run
    // that said nothing of its whole cost keeps what its priced calls
    // cost, and the card says it is a floor.
    if let Some(result) = record.result.as_mut() {
        result.cost_micros = None;
        result.priced_micros = 3_000_000;
    }
    update(&mut rig, record.clone());
    assert!(rig.has_label("Cost: at least $3.00"));
    let looks = polywright_core::spend::CallFor::Task(record.id.clone());
    let spent = crate::tests::fixtures::call(Some(20_000));
    rig.emit(Event::CallSpent {
        what: looks.clone(),
        spent,
    });
    rig.harness.run();
    assert!(rig.has_label("Cost: at least $3.02"));
    // A run that said nothing of its cost, and nothing priced: unknown,
    // never "$0.00".
    if let Some(result) = record.result.as_mut() {
        result.priced_micros = 0;
    }
    rig.emit(Event::CallSpent {
        what: looks,
        spent: Default::default(),
    });
    update(&mut rig, record);
    assert!(rig.has_label("Cost unknown"));
}

#[test]
fn a_landed_task_can_be_undone_from_its_card() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    update(
        &mut rig,
        landed_task("t1", "Add a footer", &["footer.html"]),
    );
    assert!(rig.has_label("Landed · 1 file"));
    rig.commands();
    rig.click(UNDO_BUTTON);
    assert!(rig.has_label(&undo_title("Add a footer")));
    rig.click(UNDO);
    assert_eq!(rig.commands(), [Command::UndoTask(id())]);
    settle(&mut rig);
    assert!(rig.has_label("Undoing…"));
    update(
        &mut rig,
        TaskRecord {
            disposition: TaskDisposition::Undone,
            ..landed_task("t1", "Add a footer", &["footer.html"])
        },
    );
    assert!(rig.has_label("Undone"));
    assert!(rig.has_label(SEE_CHANGES));
    assert!(!rig.has_label(UNDO_BUTTON));
}

#[test]
fn every_way_a_task_s_changes_can_stand_reads_on_its_card() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    update(&mut rig, finished_task("t1", "Add a footer"));
    assert!(rig.has_label("Landing the changes…"));
    update(&mut rig, landed_task("t1", "Add a footer", &[]));
    assert!(rig.has_label("Done · no files changed"));
    assert!(!rig.has_label(UNDO_BUTTON));
    let note = "Left out 214 generated files tied to the task's copy (build/…).";
    let mut generated = landed_task("t1", "Add a footer", &["footer.html"]);
    generated.landing.as_mut().unwrap().left_out = Some(note.to_string());
    update(&mut rig, generated);
    assert!(rig.has_label(note), "what stayed behind is on the card");

    let resolving = conflicted_task(
        "t1",
        "Add a footer",
        TaskDisposition::Resolving,
        vec![open_conflict("src/App.tsx", None)],
    );
    update(&mut rig, resolving);
    assert!(rig.has_label("Resolving 1 conflict…"));

    let needs = conflicted_task(
        "t1",
        "Add a footer",
        TaskDisposition::NeedsYou,
        vec![
            open_conflict("src/App.tsx", Some("Both rewrote the header.")),
            open_conflict("src/b.ts", Some("Both renamed it.")),
        ],
    );
    update(&mut rig, needs);
    assert!(rig.has_label("2 files need you"));
    rig.click(DECIDE);
    assert!(rig.has_label("This task and your edits both changed App.tsx"));
    rig.click(crate::views::conflict::CLOSE);
    assert_eq!(rig.project_screen().ui_state.conflict, None);

    let mut stopped = task("t1", "Add a footer", TaskStatus::Cancelled);
    stopped.disposition = TaskDisposition::Discarded;
    update(&mut rig, stopped.clone());
    assert!(rig.has_label("Stopped"));
    stopped.disposition = TaskDisposition::Pending;
    update(&mut rig, stopped);
    assert!(rig.has_label("Stopped"), "before its workspace closes too");

    let problem = TaskRecord {
        landing: Some(TaskLanding {
            problem: Some("Its changes couldn't land.".to_string()),
            details: Some("couldn't write a.js: disk full".to_string()),
            ..TaskLanding::default()
        }),
        ..finished_task("t1", "Add a footer")
    };
    update(&mut rig, problem);
    assert!(rig.has_label("Its changes couldn't land."));
    assert!(rig.has_label("Didn't land"));
    assert!(!rig.has_label("couldn't write a.js: disk full"));
    // The card's header has its own Details, to the task: the last one is
    // the problem's.
    rig.harness
        .query_all_by_label("Details")
        .last()
        .expect("the problem's Details")
        .click();
    settle(&mut rig);
    assert!(rig.has_label("couldn't write a.js: disk full"));
    rig.commands();
    rig.click(TRY_AGAIN);
    assert_eq!(rig.commands(), [Command::LandTask(id())]);
    settle(&mut rig);
    assert!(rig.has_label("Landing…"));
}

#[test]
fn a_failed_task_shows_what_it_did_and_can_land_anyway() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    let failed = TaskStatus::Failed {
        message: "The tests failed.".to_string(),
    };
    update(&mut rig, task("t1", "Add a footer", failed));
    assert!(rig.has_label("The tests failed."));
    rig.commands();
    rig.click(SEE_WHAT_IT_DID);
    assert_eq!(rig.project_screen().ui_state.page, Page::History);
    assert_eq!(rig.commands(), [Command::LoadDiff(id())]);
    rig.click(LAND_ANYWAY_BUTTON);
    assert!(rig.has_label(&land_title("Add a footer")));
    rig.click(LAND_ANYWAY);
    assert_eq!(rig.commands(), [Command::LandTask(id())]);
}

#[test]
fn decided_changes_say_what_became_of_them() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    let mut applied = task("t1", "Add a footer", TaskStatus::Succeeded);
    applied.disposition = TaskDisposition::Applied;
    update(&mut rig, applied.clone());
    assert!(rig.has_label("Changes applied"));
    assert!(!rig.has_label_containing(" min"), "no finish time known");
    rig.click(SEE_CHANGES);
    assert_eq!(rig.project_screen().ui_state.page, Page::History);
    applied.disposition = TaskDisposition::Discarded;
    update(&mut rig, applied);
    assert!(rig.has_label("Changes discarded"));
}

#[test]
fn a_failed_task_says_what_went_wrong_with_its_mark() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    let failed = TaskStatus::Failed {
        message: "The tests failed.\nstack".to_string(),
    };
    update(&mut rig, task("t1", "Add a footer", failed));
    assert!(rig.has_label("Failed"));
    assert!(rig.has_label("The tests failed."));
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

#[test]
fn the_tasks_tab_is_calm_while_empty_and_loading() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.click("Tasks");
    assert!(!rig.has_label(NO_TASKS), "loading, not empty");
    rig.answer_startup(ready_report(), Vec::new());
    rig.harness.run();
    assert!(rig.has_label(NO_TASKS));
}

#[test]
fn the_tasks_tab_lists_the_steps_that_wait_for_the_one_before() {
    use polywright_core::chain::{ChainStepState, ChainStepView, ChainView};
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.click("Tasks");
    rig.emit(Event::Tasks(vec![task_at(
        "t1",
        "Make the tiles",
        TaskStatus::Running { stage: None },
        20,
    )]));
    rig.harness.run();
    assert!(!rig.has_label("coder: Lay out the level"));
    let step = |label: &str, state| ChainStepView {
        label: label.to_string(),
        state,
    };
    rig.emit(Event::Chains(vec![ChainView {
        id: "chain_1".to_string(),
        conversation: polywright_core::ConversationId("c".to_string()),
        steps: vec![
            step("coder: Make the tiles", ChainStepState::Running),
            step("coder: Lay out the level", ChainStepState::Queued),
        ],
    }]));
    rig.harness.run();
    assert!(rig.has_label("coder: Lay out the level"));
    assert!(rig.has_label("Queued, after coder: Make the tiles"));
    // Once the plan is over, nothing waits.
    rig.emit(Event::Chains(Vec::new()));
    rig.harness.run();
    assert!(!rig.has_label("coder: Lay out the level"));
}

#[test]
fn the_tasks_tab_groups_tasks_by_what_they_need() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    rig.click("Tasks");
    let mut applied = task_at("t2", "Older", TaskStatus::Succeeded, 10);
    applied.disposition = TaskDisposition::Applied;
    let waiting = task_at(
        "t3",
        "Asks",
        TaskStatus::NeedsAttention {
            reason: "a question".to_string(),
        },
        5,
    );
    rig.emit(Event::Tasks(vec![
        applied,
        task_at(
            "t1",
            "Add a footer",
            TaskStatus::Running { stage: None },
            20,
        ),
        task_at("t4", "Newer", TaskStatus::Running { stage: None }, 30),
        waiting,
    ]));
    rig.emit(Event::TaskNeedsInput {
        task: TaskId("t4".to_string()),
        interaction: "i9".to_string(),
        prompt: "Go?".to_string(),
        door: Door::TwoWay,
        options: Vec::new(),
        call: None,
    });
    rig.harness.run();
    decide_later(&mut rig);
    // Two wait for the user, which the tab says over the one running.
    assert!(rig.has_label("Tasks, 2 need you"), "the tasks waiting");
    let top = |label: &str| {
        let node = rig.harness.query_all_by_label(label).next();
        node.unwrap_or_else(|| panic!("no {label:?}")).rect().top()
    };
    assert!(top("NEEDS YOU") < top("Newer"));
    assert!(top("Newer") < top("Asks"), "newest first in a group");
    assert!(top("Asks") < top("RUNNING"));
    assert!(top("RUNNING") < top("Add a footer"));
    assert!(top("Add a footer") < top("DONE"));
    assert!(top("DONE") < top("Older"));
    rig.click("Add a footer");
    assert_eq!(
        rig.project_screen().ui_state.chat.task,
        Some(TaskId("t1".to_string()))
    );
    rig.click(BACK);
    assert_eq!(rig.project_screen().ui_state.chat.task, None);
    rig.click("Chat");
    assert!(rig.has_label("WHAT I CAN HELP WITH"));
}

/// A rig showing task `t1`, `record`, in the Tasks tab.
fn detail(record: polywright_core::task::TaskRecord) -> Rig {
    let mut rig = rig_with(Vec::new());
    rig.emit(Event::Tasks(vec![record]));
    rig.harness.run();
    let tab = tasks_tab(&rig);
    rig.click(&tab);
    rig.click("Add a footer");
    rig
}

#[test]
fn a_task_s_details_show_its_request_progress_and_result() {
    let _trace = tracing_guard();
    let mut record = landed_task("t1", "Add a footer", &["src/footer.html"]);
    record.constraints = vec!["Keep the API".to_string()];
    record.sub_agents = 1;
    if let Some(result) = record.result.as_mut() {
        result.changed_files = vec![ChangedFile {
            path: "src/footer.html".to_string(),
            change: FileChange::Added,
        }];
        result.notes = vec!["Could not commit: disk full".to_string()];
    }
    let mut rig = detail(record);
    assert!(rig.has_label("REQUEST"));
    assert!(rig.has_label("Do it"));
    assert!(rig.has_label("CONSTRAINTS"));
    assert!(rig.has_label("Keep the API"));
    assert!(rig.has_label("SUB-AGENTS"));
    assert!(rig.has_label("One sub-agent is helping with part of this task."));
    assert!(rig.has_label("RESULT"));
    assert!(rig.has_label("Added the variables."));
    assert!(rig.has_label("src/footer.html"));
    assert!(
        !rig.has_label("Could not commit: disk full"),
        "behind Details"
    );
    rig.reveal_and_click("Details");
    assert!(rig.has_label("Could not commit: disk full"));
    assert!(!rig.has_label(&stop_name("Add a footer")), "it has ended");
    rig.reveal_and_click(SEE_CHANGES);
    assert_eq!(rig.project_screen().ui_state.page, Page::History);
}

/// A coder's report: the footer, its checks, what blocked it and its
/// caveats, and the core changed beyond its focus.
fn code_report() -> TaskReport {
    let check = |outcome, detail: &str| Check {
        outcome,
        command: "make test".to_string(),
        detail: detail.to_string(),
    };
    TaskReport::Code(Box::new(CodeReport {
        outcome: "The footer shows the year.".to_string(),
        files: Vec::new(),
        verified: Verified {
            build: check(Outcome::Passed, ""),
            tests: check(Outcome::Failed, "1 failed"),
            run: check(Outcome::NotRun, "no display"),
            exercise: check(Outcome::Passed, "the year shows"),
        },
        beyond_focus: vec![Beyond {
            path: "src/core.rs".to_string(),
            why: "The core's save path was wrong.".to_string(),
        }],
        blocked: vec![Blocked {
            decision: "Which licence goes in the footer?".to_string(),
            options: vec!["MIT".to_string(), "GPL".to_string()],
            recommendation: "MIT, like the rest.".to_string(),
        }],
        caveats: vec!["The year is the machine's.".to_string()],
        bindings: Vec::new(),
    }))
}

#[test]
fn a_task_s_details_say_the_areas_it_touched_and_what_its_report_says_in_fields() {
    let _trace = tracing_guard();
    let mut record = landed_task("t1", "Add a footer", &["src/footer.html"]);
    if let Some(result) = record.result.as_mut() {
        result.areas = vec!["crates/ui".to_string(), "crates/core".to_string()];
        result.report = Some(code_report());
    }
    let rig = detail(record);
    assert!(rig.has_label("Touches 2 areas: crates/ui, crates/core."));
    assert!(rig.has_label("BEYOND THE FOCUS"));
    assert!(rig.has_label("src/core.rs: The core's save path was wrong."));
    assert!(rig.has_label("BLOCKED"));
    assert!(rig.has_label("Which licence goes in the footer?"));
    assert!(rig.has_label("Options: MIT; GPL"));
    assert!(rig.has_label("Recommended: MIT, like the rest."));
    assert!(rig.has_label("CHECKS"));
    assert!(rig.has_label("build: passed (make test)"));
    assert!(rig.has_label("tests: failed (make test): 1 failed"));
    assert!(rig.has_label("run: not run (make test): no display"));
    assert!(rig.has_label("CAVEATS"));
    assert!(rig.has_label("The year is the machine's."));
    // A project agent's report shows what its check found.
    let mut checked = landed_task("t1", "Add a footer", &["src/footer.html"]);
    checked.result.as_mut().unwrap().report = Some(TaskReport::Checked(CheckedReport {
        verdict: Verdict::Fail,
        findings: vec![Finding {
            part: "frog's sheet".to_string(),
            problem: "The hop has two frames.".to_string(),
            fix: "Draw four.".to_string(),
        }],
        report: "## Made".to_string(),
        beyond_focus: Vec::new(),
    }));
    let rig = detail(checked);
    assert!(rig.has_label("FINDINGS"));
    assert!(rig.has_label("frog's sheet: The hop has two frames."));
    assert!(rig.has_label("Fix: Draw four."));
    assert!(!rig.has_label("BEYOND THE FOCUS"));
    let mut clean = landed_task("t1", "Add a footer", &["src/footer.html"]);
    clean.result.as_mut().unwrap().report = Some(TaskReport::Checked(CheckedReport {
        verdict: Verdict::Pass,
        findings: Vec::new(),
        report: "## Made".to_string(),
        beyond_focus: Vec::new(),
    }));
    let rig = detail(clean);
    assert!(!rig.has_label("FINDINGS"));
    let mut quiet = landed_task("t1", "Add a footer", &["src/footer.html"]);
    let TaskReport::Code(mut report) = code_report() else {
        unreachable!("a code report")
    };
    report.blocked.clear();
    report.caveats.clear();
    quiet.result.as_mut().unwrap().report = Some(TaskReport::Code(report));
    let rig = detail(quiet);
    assert!(rig.has_label("CHECKS"));
    assert!(!rig.has_label("BLOCKED"));
    assert!(!rig.has_label("CAVEATS"));
    let mut one = landed_task("t1", "Add a footer", &["src/footer.html"]);
    one.result.as_mut().unwrap().areas = vec!["src".to_string()];
    let rig = detail(one);
    assert!(rig.has_label("Touches src."));
    assert!(!rig.has_label("BEYOND THE FOCUS"));
    let plain = detail(landed_task("t1", "Add a footer", &["src/footer.html"]));
    assert!(!plain.has_label("Touches src."));
}

#[test]
fn a_task_s_details_take_its_request_and_say_how_many_help() {
    let _trace = tracing_guard();
    let mut record = task(
        "t1",
        "Add a footer",
        TaskStatus::NeedsAttention {
            reason: "Run tests?".to_string(),
        },
    );
    record.sub_agents = 3;
    record.result = Some(TaskResult::default());
    let mut rig = rig_with(Vec::new());
    rig.emit(Event::Tasks(vec![record]));
    rig.emit(Event::TaskNeedsInput {
        task: id(),
        interaction: "i3".to_string(),
        prompt: "Run tests?".to_string(),
        door: Door::OneWay,
        options: Vec::new(),
        call: None,
    });
    rig.harness.run();
    decide_later(&mut rig);
    rig.click("Tasks, 1 needs you");
    rig.click("Add a footer");
    assert!(rig.has_label("3 sub-agents are helping with parts of this task."));
    rig.click("Allow");
    assert_eq!(rig.commands(), [allow(None)]);
}

/// Confirm the open Stop confirmation, with its own Stop button.
fn confirm_stop(rig: &mut Rig) {
    rig.harness
        .query_all_by_label(STOP)
        .rfind(|node| node.accesskit_node().role() == Role::Button)
        .expect("the confirmation's button")
        .click();
    settle(rig);
}

/// Replaces `cancelling_a_task_asks_first`: a task's details stop it the
/// same way its card in the conversation does, with Stop, not Cancel task.
#[test]
fn stopping_a_task_from_its_details_asks_first() {
    let _trace = tracing_guard();
    let mut rig = detail(task(
        "t1",
        "Add a footer",
        TaskStatus::Running { stage: None },
    ));
    let stop = stop_name("Add a footer");
    rig.reveal_and_click(&stop);
    assert!(rig.has_label(&stop_question("Add a footer")));
    assert!(rig.has_label(STOP_BODY));
    assert!(rig.commands().is_empty(), "not yet");
    rig.click(KEEP_GOING);
    assert_eq!(rig.project_screen().ui_state.chat.confirm_stop, None);
    assert!(!rig.has_label(STOP_BODY));
    assert!(rig.commands().is_empty());

    rig.reveal_and_click(&stop);
    confirm_stop(&mut rig);
    assert_eq!(rig.commands(), [Command::StopTask(id())]);
    assert!(rig.has_label(STOPPING));

    update(&mut rig, task("t1", "Add a footer", TaskStatus::Cancelled));
    assert!(rig.has_label("Stopped"));
    assert!(rig.has_label(STOPPED_NOTE));
    assert!(!rig.has_label(STOPPING));
    assert!(!rig.has_label(&stop));
}

#[test]
fn a_running_task_s_card_stops_it_once_confirmed() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    update(
        &mut rig,
        task(
            "t1",
            "Add a footer",
            TaskStatus::Running {
                stage: Some("implement".to_string()),
            },
        ),
    );
    // Stop sits beside what the task is doing, in a word.
    assert!(rig.has_label("Building"));
    let stop = stop_name("Add a footer");
    rig.reveal_and_click(&stop);
    assert_eq!(rig.project_screen().ui_state.chat.confirm_stop, Some(id()));
    assert!(rig.has_label("Stop “Add a footer”?"));
    assert!(rig.has_label("What it did so far is discarded."));
    rig.click(KEEP_GOING);
    assert_eq!(rig.project_screen().ui_state.chat.confirm_stop, None);
    assert!(rig.commands().is_empty(), "it keeps going");

    rig.reveal_and_click(&stop);
    confirm_stop(&mut rig);
    assert_eq!(rig.commands(), [Command::StopTask(id())]);
    assert!(rig.has_label(STOPPING));
    assert!(!rig.has_label(&stop));

    // Stopped: the card says so, and there is nothing left to stop.
    update(&mut rig, task("t1", "Add a footer", TaskStatus::Cancelled));
    assert!(rig.has_label("Stopped"));
    assert!(rig.has_label(STOPPED_NOTE));
    assert!(!rig.has_label(STOPPING));
    assert!(!rig.has_label(&stop));
}

#[test]
fn a_task_waiting_for_the_user_can_be_stopped_too_but_one_that_ended_cannot() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    update(
        &mut rig,
        task(
            "t1",
            "Add a footer",
            TaskStatus::NeedsAttention {
                reason: "Run tests?".to_string(),
            },
        ),
    );
    assert!(rig.has_label(&stop_name("Add a footer")));
    update(
        &mut rig,
        landed_task("t1", "Add a footer", &["footer.html"]),
    );
    assert!(!rig.has_label(&stop_name("Add a footer")));
    assert!(rig.has_label(SEE_CHANGES));
}

#[test]
fn the_tasks_tab_says_how_many_run_or_need_you() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    // Idle: just "Tasks".
    assert!(rig.has_label("Tasks"));
    assert_eq!(tasks_note(&rig.project_screen().model.tasks), None);
    // Running: a quiet pulsing dot, and how many.
    rig.emit(Event::Tasks(vec![
        task_at("t1", "One", TaskStatus::Running { stage: None }, 10),
        task_at("t2", "Two", TaskStatus::Queued, 5),
        task_at("t3", "Done", TaskStatus::Succeeded, 1),
    ]));
    settle(&mut rig);
    assert!(rig.has_label("Tasks, 2 running"));
    let note = tasks_note(&rig.project_screen().model.tasks).unwrap();
    assert_eq!((note.tone, note.pulsing), (crate::theme::Tone::Info, true));
    // One waits for the user: that is what the tab says, in the warning tone.
    update(
        &mut rig,
        task_at(
            "t2",
            "Two",
            TaskStatus::NeedsAttention {
                reason: "Go?".to_string(),
            },
            5,
        ),
    );
    assert!(rig.has_label("Tasks, 1 needs you"));
    assert!(!rig.has_label("Tasks, 1 running"));
    let note = tasks_note(&rig.project_screen().model.tasks).unwrap();
    assert_eq!(
        (note.tone, note.pulsing),
        (crate::theme::Tone::Warning, false)
    );
    // The tab still opens by its name.
    let tab = tasks_tab(&rig);
    rig.click(&tab);
    assert_eq!(rig.project_screen().ui_state.drawer_tab, DrawerTab::Tasks);
    // All done: back to "Tasks".
    update(&mut rig, task_at("t1", "One", TaskStatus::Succeeded, 10));
    update(&mut rig, task_at("t2", "Two", TaskStatus::Cancelled, 5));
    assert!(rig.has_label("Tasks"));
    assert_eq!(tasks_tab(&rig), "Tasks");
}

#[test]
fn a_task_that_disappears_returns_to_the_list() {
    let _trace = tracing_guard();
    let mut rig = detail(task("t1", "Add a footer", TaskStatus::Queued));
    assert!(rig.has_label(BACK));
    rig.emit(Event::Tasks(Vec::new()));
    rig.harness.run();
    assert!(!rig.has_label(BACK));
    assert!(rig.has_label(NO_TASKS));
    assert_eq!(rig.project_screen().ui_state.chat.task, None);
}
