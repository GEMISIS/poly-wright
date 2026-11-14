//! A job asked for in the conversation (issue #336): it runs as its
//! panel's run, behind exactly the approvals a press goes through, only
//! in a turn the user began with their own words, and the conversation
//! hears how it ends, once, after the reply that started it.

use panel_spec::slice::{Actor, Mutation, Origin};
use polywright_backend::tools::{RUN_JOB, RunJobArgs};
use polywright_context::Envelope;
use polywright_core::conversation::{MessageContent, NoticeTone, Role as Who};
use polywright_core::decision::AutonomyLevel;
use polywright_core::kind::RUN;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::worker::{Event, PanelCommand, PanelEvent, RunAsk, RunVerdict};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_testkit::wait_until;
use serde_json::{Value, json};

use super::*;
use crate::panel_host::tests::wait_for;
use crate::tests::support::{Rig, Step, Unit, call, calls, gated, reply, result_of};

/// A panel `id` titled `title` whose header has a Run button for each of
/// `commands`, and whose main slot shows the first.
fn panel_running(id: &str, title: &str, commands: &[String]) -> String {
    let buttons: String = commands
        .iter()
        .map(|command| format!("  - controllers: [{{ pack: ctl.run, command: {command} }}]\n"))
        .collect();
    format!(
        "panel_id: {id}\ntitle: {title}\nlayout: main\nheader:\n{buttons}components:\n  - slot: \
         main\n    component: view.command\n    bind: {{ item: {} }}\n",
        commands[0]
    )
}

/// List the panels `panels` (id, title) in `unit`'s workspace, each with
/// a Run button for every one of `commands`, and have the host list them.
pub(crate) fn host_panels(unit: &Unit, panels: &[(&str, &str)], commands: &[String]) {
    let root = &unit.rig.project.root;
    let views = panels
        .iter()
        .map(|(id, title)| {
            let text = panel_running(id, title, commands);
            let file = panel::from_text(&text).unwrap();
            panel::write_panel(root, PanelStorage::Committed, &file).unwrap();
            ViewSpec {
                id: (*id).to_owned(),
                title: (*title).to_owned(),
                description: String::new(),
                doc: panel_spec::from_yaml(&text).unwrap(),
                accepted: true,
                storage: PanelStorage::Committed,
                error: None,
            }
        })
        .collect();
    let workspace = WorkspaceManifest { views };
    unit.rig.store.inner.save_workspace(&workspace).unwrap();
    unit.service.sync_panels();
    let hosted = lock(&unit.service.panels.hosted);
    assert!(hosted.values().all(|panel| !panel.failed()), "{hosted:?}");
}

/// A unit at `autonomy`, its reasoner taking `steps`, with a `command`
/// item `command/<id>` running each `argv` in its category, titled
/// "Run <id>", and the panels Checks (`checks`) and Play (`play`), each
/// with a Run button for every one of them.
pub(crate) fn unit_with(
    autonomy: AutonomyLevel,
    steps: Vec<Step>,
    commands: &[(&str, &[&str], &str)],
) -> Unit {
    let settings = UserSettings {
        autonomy,
        ..UserSettings::default()
    };
    let unit = Rig::new(steps).settings(settings).unit();
    for (id, argv, category) in commands {
        let fields = json!({"title": format!("Run {id}"), "argv": argv, "category": category});
        let create = Mutation::CreateItem {
            kind: polywright_core::kind::COMMAND.to_owned(),
            id: Some((*id).to_owned()),
            fields: fields.as_object().cloned().unwrap(),
        };
        unit.service
            .model()
            .apply(Envelope::new(create, Actor::User, Origin::System))
            .unwrap();
    }
    let keys: Vec<String> = commands
        .iter()
        .map(|(id, _, _)| format!("command/{id}"))
        .collect();
    host_panels(&unit, &[("checks", "Checks"), ("play", "Play")], &keys);
    unit
}

/// A conversation open on `unit`, whose turn the user began.
pub(crate) fn asking(unit: &Unit) -> ConversationId {
    let id = unit.service.open_conversation();
    let mut state = unit.service.state();
    state.conversations.get_mut(&id).unwrap().asked_by_user = true;
    id
}

/// run_job for `command` in the conversation `id`.
pub(crate) fn run_job(unit: &Unit, id: &ConversationId, command: &str) -> Result<String, String> {
    let args = RunJobArgs {
        command: command.to_owned(),
    };
    unit.service.run_job(id, &args)
}

/// The messages the conversation `id` holds.
fn messages(unit: &Unit, id: &ConversationId) -> Vec<polywright_core::conversation::Message> {
    let state = unit.service.state();
    crate::context::messages(&state.conversations[id].records)
}

/// The notices the conversation `id` holds, each with its tone.
fn notices(unit: &Unit, id: &ConversationId) -> Vec<(String, NoticeTone)> {
    messages(unit, id)
        .into_iter()
        .filter_map(|message| match message.content {
            MessageContent::Notice { text, tone } => Some((text, tone)),
            _ => None,
        })
        .collect()
}

/// The notices of `id`, once there are `count`.
fn told(unit: &Unit, id: &ConversationId, count: usize) -> Vec<(String, NoticeTone)> {
    wait_until("the conversation to be told", &mut || {
        notices(unit, id).len() >= count
    });
    notices(unit, id)
}

/// The `run` items that ended, each's fields.
pub(crate) fn ended_runs(unit: &Unit) -> Vec<serde_json::Map<String, Value>> {
    let items = unit.service.model().backend().load_all_items().unwrap();
    items
        .into_iter()
        .filter(|record| record.kind.as_str() == RUN && record.fields.contains_key("ended"))
        .map(|record| record.fields)
        .collect()
}

/// The approval asked, once it is, with its panel.
fn asked(unit: &Unit) -> (String, RunAsk) {
    wait_for(unit, "the approval", |event| match event {
        Event::Panel(PanelEvent::Approval { panel, ask }) => Some((panel.clone(), ask.clone())),
        _ => None,
    })
}

/// The run going on `panel`, once it is.
fn going(unit: &Unit, panel: &str) -> u64 {
    wait_for(unit, "the run going", |event| match event {
        Event::Panel(PanelEvent::Running {
            panel: on,
            run,
            going: true,
            ..
        }) if on == panel => Some(*run),
        _ => None,
    })
}

/// Whether any of `events` refused something on a panel.
fn any_refusal(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::Panel(PanelEvent::Refused { .. })))
}

#[cfg(unix)]
#[test]
fn the_tool_starts_a_job_at_autonomous_and_its_end_comes_after_the_reply() {
    let steps = vec![
        calls(vec![call(
            "go",
            RUN_JOB,
            json!({"command": "command/game"}),
        )]),
        gated(reply("Started.")),
    ];
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        steps,
        &[("game", &["sh", "-c", "echo playing"], "run")],
    );
    let id = unit.service.open_conversation();
    unit.service
        .send_message(&id, "Run the game.".to_owned(), None, None);
    // It ends while the turn that started it is still writing its reply:
    // its end is held.
    wait_until("the run to end", &mut || ended_runs(&unit).len() == 1);
    wait_until("the end to be noted", &mut || {
        unit.service.state().conversations[&id].held.len() == 1
    });
    assert!(notices(&unit, &id).is_empty());
    unit.rig.reasoner.release();
    let notice = told(&unit, &id, 1);
    assert_eq!(notice.len(), 1, "{notice:?}");
    assert!(notice[0].0.starts_with("Run game: Ran for "), "{notice:?}");
    assert_eq!(notice[0].1, NoticeTone::Success);
    let order: Vec<bool> = messages(&unit, &id)
        .into_iter()
        .filter(|message| message.role != Who::User)
        .map(|message| matches!(message.content, MessageContent::Notice { .. }))
        .collect();
    assert_eq!(order, [false, true], "the reply, then the end");
    // Its record is its panel's run: the first listed, by id, whose button
    // runs it.
    let runs = ended_runs(&unit);
    assert_eq!(runs[0]["stdout"], "playing\n");
    assert_eq!(runs[0]["command"], "command/game");
    let request = &unit.rig.reasoner.requests()[1];
    let (said, error) = result_of(request, "go");
    assert!(!error);
    assert_eq!(
        said,
        "Started “Run game”. Its output shows on the Checks panel (checks); the conversation \
         is told how it ends."
    );
    let events = unit.link.drain();
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, Event::Panel(PanelEvent::Approval { .. })))
    );
    let on_checks = |event: &Event| match event {
        Event::Panel(PanelEvent::Running { panel, .. } | PanelEvent::Actions { panel, .. }) => {
            panel == "checks"
        }
        _ => false,
    };
    assert!(events.iter().any(on_checks), "{events:?}");
}

#[cfg(unix)]
#[test]
fn at_balanced_it_asks_in_the_chat_runs_nothing_until_approved_and_a_denial_stops_it() {
    let unit = unit_with(
        AutonomyLevel::Balanced,
        Vec::new(),
        &[("game", &["sh", "-c", "echo playing"], "run")],
    );
    // What "Always allow" remembered for a press of the panel's button is
    // never taken to cover the chat.
    unit.service.run_command("checks", "command/game");
    let (_, pressed) = asked(&unit);
    assert_eq!(pressed.asked_in, None);
    unit.service
        .approve_run("checks", pressed.run, RunVerdict::Always);
    wait_until("the press's run", &mut || ended_runs(&unit).len() == 1);
    let id = asking(&unit);
    let waits = run_job(&unit, &id, "command/game").unwrap();
    assert_eq!(
        waits,
        "“Run game” waits for the user's approval, shown in the conversation and on the \
         Checks panel (checks). It runs once they allow it; the conversation is told how it \
         ends."
    );
    let (panel, ask) = asked(&unit);
    assert_eq!(panel, "checks");
    assert_eq!(ask.asked_in, Some(id.clone()));
    assert_eq!(ask.panel_title, "Checks");
    assert!(ask.can_remember);
    assert_eq!(ask.argv, ["sh", "-c", "echo playing"]);
    // Nothing runs while it waits.
    assert_eq!(ended_runs(&unit).len(), 1);
    unit.service
        .approve_run("checks", ask.run, RunVerdict::Deny);
    wait_for(&unit, "the approval closed", |event| match event {
        Event::Panel(PanelEvent::ApprovalClosed { run, .. }) if *run == ask.run => Some(()),
        _ => None,
    });
    let stopped = told(&unit, &id, 1);
    assert_eq!(
        stopped,
        [("Run game was stopped".to_owned(), NoticeTone::Warning)]
    );
    assert_eq!(ended_runs(&unit).len(), 1);
    // Asked again and allowed once, it runs as the panel's run.
    run_job(&unit, &id, "command/game").unwrap();
    let (_, again) = asked(&unit);
    unit.service
        .approve_run("checks", again.run, RunVerdict::Once);
    let done = told(&unit, &id, 2);
    assert!(done[1].0.starts_with("Run game: Ran for "), "{done:?}");
    assert_eq!(ended_runs(&unit).len(), 2);
    // A waiting run whose approval goes away is stopped too.
    run_job(&unit, &id, "command/game").unwrap();
    let (_, gone) = asked(&unit);
    unit.service.cancel_run("checks", gone.run);
    let all = told(&unit, &id, 3);
    assert_eq!(all[2].0, "Run game was stopped");
    assert_eq!(all.len(), 3);
}

#[cfg(unix)]
#[test]
fn a_one_way_job_always_asks_even_at_autonomous() {
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        Vec::new(),
        &[("deploy", &["sh", "-c", "echo shipped"], "external")],
    );
    let id = asking(&unit);
    let waits = run_job(&unit, &id, "command/deploy").unwrap();
    assert!(
        waits.starts_with("“Run deploy” waits for the user's approval"),
        "{waits}"
    );
    let (panel, ask) = asked(&unit);
    assert_eq!(panel, "checks");
    assert!(!ask.can_remember);
    assert_eq!(ask.asked_in, Some(id));
    assert!(ended_runs(&unit).is_empty());
}

#[cfg(unix)]
#[test]
fn a_busy_job_is_not_started_again_and_the_answer_says_where_it_is_and_how() {
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        Vec::new(),
        &[("slow", &["sleep", "30"], "check")],
    );
    let id = asking(&unit);
    // Running from a press on another panel than the one it would pick.
    unit.service.run_command("play", "command/slow");
    let pressed = going(&unit, "play");
    assert_eq!(
        run_job(&unit, &id, "command/slow").unwrap(),
        "“Run slow” is already running on the Play panel (play), so nothing more was started. \
         The `runs` context says how it ended once it has."
    );
    unit.service.cancel_run("play", pressed);
    wait_until("the press's run to end", &mut || {
        ended_runs(&unit).len() == 1
    });
    assert!(
        notices(&unit, &id).is_empty(),
        "the press's end is not told"
    );
    // Running from the chat on its own panel: its end is told once, to the
    // conversation that started it.
    let started = run_job(&unit, &id, "command/slow").unwrap();
    assert!(started.starts_with("Started “Run slow”"), "{started}");
    let run = going(&unit, "checks");
    assert_eq!(
        run_job(&unit, &id, "command/slow").unwrap(),
        "“Run slow” is already running on the Checks panel (checks), so nothing more was \
         started. The `runs` context says how it ended once it has."
    );
    unit.service.cancel_run("checks", run);
    let stopped = told(&unit, &id, 1);
    assert_eq!(
        stopped,
        [("Run slow was stopped".to_owned(), NoticeTone::Warning)]
    );
    wait_until("both runs recorded", &mut || ended_runs(&unit).len() == 2);
    assert_eq!(notices(&unit, &id).len(), 1);
    unit.service.stop_panels();
}

#[cfg(unix)]
#[test]
fn a_job_waiting_for_its_approval_elsewhere_is_said_to_be_waiting() {
    let unit = unit_with(
        AutonomyLevel::Balanced,
        Vec::new(),
        &[("slow", &["sleep", "30"], "check")],
    );
    let id = asking(&unit);
    unit.service.run_command("play", "command/slow");
    asked(&unit);
    assert_eq!(
        run_job(&unit, &id, "command/slow").unwrap(),
        "“Run slow” is already waiting for the user's approval on the Play panel (play), so \
         nothing more was started."
    );
}

#[cfg(unix)]
#[test]
fn a_job_that_cannot_begin_is_told_by_the_tool_alone_in_true_words() {
    // Its arguments are longer than the system takes: its process can't
    // be started, and that is recorded as its run.
    let long = "x".repeat(4 << 20);
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        Vec::new(),
        &[
            ("garbage", &["true", &long], "check"),
            ("game", &["sh", "-c", "echo playing"], "run"),
        ],
    );
    let id = asking(&unit);
    let why = run_job(&unit, &id, "command/garbage").unwrap_err();
    assert!(
        why.starts_with("“Run garbage” could not be started: "),
        "{why}"
    );
    assert!(why.contains("couldn't start"), "{why}");
    assert!(
        why.ends_with(". That is recorded as its last run, on the Checks panel (checks)."),
        "{why}"
    );
    let runs = ended_runs(&unit);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["status"], "failed");
    // A run that can't be recorded: nothing ran and nothing was recorded.
    unit.rig.store.fail.set("save_item");
    let why = run_job(&unit, &id, "command/game").unwrap_err();
    unit.rig.store.fail.clear("save_item");
    assert!(
        why.starts_with("Nothing was started and nothing was recorded: "),
        "{why}"
    );
    assert_eq!(ended_runs(&unit).len(), 1);
    // Neither is told in the conversation, nor refused on the panel.
    assert!(notices(&unit, &id).is_empty());
    assert!(!any_refusal(&unit.link.drain()));
    // Either can run again: neither holds its command busy.
    assert!(
        unit.service
            .panels
            .runs
            .standing("command/garbage")
            .is_none()
    );
    assert!(unit.service.panels.runs.standing("command/game").is_none());
}

#[cfg(unix)]
#[test]
fn a_job_approved_in_the_chat_that_cannot_begin_is_told_there_once() {
    let long = "x".repeat(4 << 20);
    let unit = unit_with(
        AutonomyLevel::Balanced,
        Vec::new(),
        &[("garbage", &["true", &long], "check")],
    );
    let id = asking(&unit);
    run_job(&unit, &id, "command/garbage").unwrap();
    let (_, ask) = asked(&unit);
    unit.service
        .approve_run("checks", ask.run, RunVerdict::Once);
    let failed = told(&unit, &id, 1);
    assert_eq!(failed.len(), 1);
    assert!(
        failed[0].0.starts_with("Run garbage failed: "),
        "{failed:?}"
    );
    assert!(!any_refusal(&unit.link.drain()));
}

#[test]
fn an_unknown_key_and_a_command_no_panel_shows_are_refused() {
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        Vec::new(),
        &[
            ("hidden", &["sh", "-c", "echo hi"], "check"),
            ("nowhere", &["polywright-no-such-program"], "check"),
        ],
    );
    // Listed with a button for neither.
    host_panels(
        &unit,
        &[("tools", "Tools")],
        &["command/nowhere".to_owned()],
    );
    let id = asking(&unit);
    assert_eq!(
        run_job(&unit, &id, "command/missing").unwrap_err(),
        "There is no command command/missing. The `commands` context lists the jobs there are."
    );
    assert_eq!(
        run_job(&unit, &id, "command/hidden").unwrap_err(),
        "No panel has a Run button for command/hidden (“Run hidden”), so nothing was started. \
         Attach its button to a panel with edit_panel first if the user wants it."
    );
    // A panel shows it but its program isn't there: the availability's
    // own words, and nothing on the panel.
    assert_eq!(
        run_job(&unit, &id, "command/nowhere").unwrap_err(),
        "Nothing was started and nothing was recorded: “Run nowhere” can't run: \
         polywright-no-such-program isn't installed"
    );
    let events = unit.link.drain();
    assert!(events.iter().all(|event| !matches!(
        event,
        Event::Panel(PanelEvent::Approval { .. } | PanelEvent::Refused { .. })
    )));
    assert!(ended_runs(&unit).is_empty());
    assert!(notices(&unit, &id).is_empty());
}

#[cfg(unix)]
#[test]
fn a_waiting_job_whose_panel_is_listed_no_more_is_let_go() {
    let unit = unit_with(
        AutonomyLevel::Balanced,
        Vec::new(),
        &[("game", &["sh", "-c", "echo playing"], "run")],
    );
    let id = asking(&unit);
    run_job(&unit, &id, "command/game").unwrap();
    let (panel, ask) = asked(&unit);
    assert_eq!(panel, "checks");
    host_panels(&unit, &[("play", "Play")], &["command/game".to_owned()]);
    wait_for(&unit, "the approval closed", |event| match event {
        Event::Panel(PanelEvent::ApprovalClosed { run, .. }) if *run == ask.run => Some(()),
        _ => None,
    });
    assert_eq!(
        told(&unit, &id, 1),
        [("Run game was stopped".to_owned(), NoticeTone::Warning)]
    );
    // It holds the command busy no more.
    let waits = run_job(&unit, &id, "command/game").unwrap();
    assert!(waits.ends_with("the Play panel (play). It runs once they allow it; the conversation is told how it ends."), "{waits}");
}

#[cfg(unix)]
#[test]
fn the_runs_context_says_how_each_command_last_ran_and_what_waits_or_runs() {
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        vec![reply("Ok.")],
        &[
            ("pass", &["sh", "-c", "echo ok"], "check"),
            ("fail", &["sh", "-c", "echo broke >&2; exit 3"], "check"),
            ("never", &["sh", "-c", "echo never"], "check"),
            ("slow", &["sleep", "30"], "check"),
            ("deploy", &["sh", "-c", "echo shipped"], "external"),
            // Declares nothing runnable: left out, as `commands` leaves it.
            ("empty", &[], "check"),
        ],
    );
    // Never run, nothing going: nothing to tell.
    assert_eq!(unit.service.runs_input(), None);
    for (command, count) in [("pass", 1), ("fail", 2)] {
        unit.service
            .run_command("checks", &format!("command/{command}"));
        wait_until("the run to end", &mut || ended_runs(&unit).len() == count);
    }
    unit.service.run_command("checks", "command/slow");
    going(&unit, "checks");
    unit.service.run_command("checks", "command/deploy");
    asked(&unit);
    let text = unit.service.runs_input().unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], crate::command_runs::RUNS_LEAD);
    let line = |key: &str| {
        let entry = text
            .split("\n- ")
            .find(|entry| entry.starts_with(&format!("command/{key} ")))
            .unwrap();
        format!("- {entry}")
    };
    let pass = line("pass");
    assert!(
        pass.starts_with("- command/pass (Run pass): last run succeeded at "),
        "{pass}"
    );
    assert!(pass.contains(": Passed in "), "{pass}");
    let fail = line("fail");
    assert!(
        fail.starts_with("- command/fail (Run fail): last run failed at "),
        "{fail}"
    );
    assert!(
        fail.ends_with(": Run fail failed: broke; its error lines:\n    broke"),
        "{fail}"
    );
    assert_eq!(
        line("slow"),
        "- command/slow (Run slow): running now on the Checks panel (checks)"
    );
    assert_eq!(
        line("deploy"),
        "- command/deploy (Run deploy): waiting for the user's approval on the Checks panel \
         (checks)"
    );
    assert!(!text.contains("command/never"), "{text}");
    assert!(!text.contains("command/empty"), "{text}");
    // The Project Agent's turn carries it.
    let id = unit.service.open_conversation();
    unit.service
        .send_message(&id, "Why did it fail?".to_owned(), None, None);
    wait_until("the turn", &mut || unit.rig.reasoner.request_count() == 1);
    let request = &unit.rig.reasoner.requests()[0];
    let carried = crate::tests::support::block(request, crate::context_regions::RUNS);
    assert!(carried.contains(&fail), "{carried}");
    unit.service.stop_panels();
}

/// A unit at Autonomous whose reasoner calls run_job for `command/game`
/// in its next turn, then says "No.".
fn calling_run_job() -> Unit {
    let steps = vec![
        calls(vec![call(
            "go",
            RUN_JOB,
            json!({"command": "command/game"}),
        )]),
        reply("No."),
    ];
    unit_with(
        AutonomyLevel::Autonomous,
        steps,
        &[("game", &["sh", "-c", "echo playing"], "run")],
    )
}

/// The result of the run_job call `go`, once the turn made it is over.
fn job_result(unit: &Unit) -> (String, bool) {
    wait_until("the turn to end", &mut || {
        unit.rig.reasoner.request_count() == 2
    });
    result_of(&unit.rig.reasoner.requests()[1], "go")
}

#[test]
fn a_turn_begun_by_news_starts_no_job() {
    let unit = calling_run_job();
    let _id = unit.service.open_conversation();
    unit.service
        .tell_later("A task finished: the game builds.".to_owned());
    assert_eq!(job_result(&unit), (NOT_ASKED.to_owned(), true));
    assert!(ended_runs(&unit).is_empty());
}

#[test]
fn a_turn_begun_by_a_panel_s_request_to_fix_it_starts_no_job() {
    let unit = calling_run_job();
    let _id = unit.service.open_conversation();
    unit.service.panel(PanelCommand::AskFix {
        panel: "checks".to_owned(),
        errors: Vec::new(),
    });
    assert_eq!(job_result(&unit), (NOT_ASKED.to_owned(), true));
    assert!(ended_runs(&unit).is_empty());
}

#[cfg(unix)]
#[test]
fn a_turn_begun_by_the_user_s_words_or_answer_may_start_one() {
    let unit = calling_run_job();
    let id = unit.service.open_conversation();
    unit.service
        .send_message(&id, "Run the game.".to_owned(), None, None);
    let (said, error) = job_result(&unit);
    assert!(!error, "{said}");
    assert!(said.starts_with("Started “Run game”"), "{said}");
    // The user's answer to a question makes the turn it carries on theirs,
    // whoever began it.
    let mut state = unit.service.state();
    let conversation = state.conversations.get_mut(&id).unwrap();
    conversation.asked_by_user = false;
    drop(state);
    unit.rig.reasoner.push(calls(vec![call(
        "ask",
        polywright_backend::tools::ASK_USER,
        crate::tests::support::ask_args("Which one?"),
    )]));
    unit.rig.reasoner.push(reply("Fine."));
    unit.service.tell_later("News.".to_owned());
    wait_until("the question", &mut || {
        let state = unit.service.state();
        !state.conversations[&id].outstanding.is_empty()
    });
    assert!(!unit.service.state().conversations[&id].asked_by_user);
    let question = messages(&unit, &id)
        .into_iter()
        .find_map(|message| match message.content {
            MessageContent::Question(question) => Some(question.id),
            _ => None,
        })
        .unwrap();
    unit.service.answer_question(
        &id,
        &question,
        &polywright_core::conversation::Answer::Option(0),
    );
    wait_until("the answer's turn", &mut || {
        unit.rig.reasoner.request_count() == 4
    });
    assert!(unit.service.state().conversations[&id].asked_by_user);
}
