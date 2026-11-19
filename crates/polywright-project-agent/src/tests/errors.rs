//! What goes wrong, and what the agent and the user are told: no key, a
//! backend that is not ready, no project state, unknown tools, bad
//! arguments, and model failures.

use polywright_backend::tools::*;
use polywright_backend::{ReasonerError, StopReason, TurnItem};
use polywright_core::conversation::{CreatorMode, MessageContent};
use polywright_core::setup::BackendStatus;
use polywright_core::{ActivityOutcome, Command, Event};
use serde_json::{Value, json};

use super::support::*;
use crate::calls::NO_STATE;
use crate::tasks::NO_COPY;
use polywright_core::worker::with_details;

/// Run one turn of `items`, then a reply, and return each call's result.
fn results(rig: Rig, items: Vec<TurnItem>) -> Vec<(String, bool)> {
    let ids: Vec<String> = items
        .iter()
        .filter_map(|item| match item {
            TurnItem::ToolCall { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    rig.reasoner.push(calls(items));
    rig.reasoner.push(reply("Understood."));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Go");
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Understood."),
    );
    let request = h.requests(2)[1].clone();
    h.stop();
    ids.iter().map(|id| result_of(&request, id)).collect()
}

fn error(text: &str) -> (String, bool) {
    (text.to_string(), true)
}

#[test]
fn a_missing_key_points_to_settings_and_refreshes_setup() {
    let mut h = Rig::new(vec![fails(ReasonerError::NoCredentials(
        "no key in the keychain".to_string(),
    ))])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Hello");
    let text = h.notice_message();
    assert_eq!(
        text,
        "The Project Agent has no model connected (no key in the keychain). Add an OpenRouter \
         key or sign in with ChatGPT in Settings."
    );
    h.turn_finished();
    h.next("the turn's failure", &|e| {
        *e == Event::ActivityFinished {
            id: polywright_core::ActivityId(1),
            outcome: ActivityOutcome::Failed {
                message: "no API key: no key in the keychain".to_string(),
            },
        }
    });
    h.next("the setup refresh", &|e| matches!(e, Event::Setup(_)));
    h.stop();
}

#[test]
fn replies_cut_short_or_refused_say_so() {
    let cut = Step {
        gate: Gate::Open,
        events: Vec::new(),
        outcome: outcome(
            vec![TurnItem::Agent {
                text: "Partial".to_string(),
            }],
            StopReason::MaxTokens,
        ),
    };
    let refused = Step {
        gate: Gate::Open,
        events: Vec::new(),
        outcome: outcome(
            vec![TurnItem::Agent {
                text: "  ".to_string(),
            }],
            StopReason::Refusal,
        ),
    };
    let mut h = Rig::new(vec![cut, refused]).start();
    let conversation = h.open();
    h.say(&conversation, "Write a novel");
    h.message("the partial reply", &|c| {
        *c == MessageContent::Text {
            text: "Partial".to_string(),
        }
    });
    assert!(h.notice_message().contains("length limit"));
    h.say(&conversation, "Something else");
    assert!(h.notice_message().contains("declined"));
    h.turn_finished();
    // A blank reply is not shown.
    let agent_texts = h
        .all()
        .iter()
        .filter(|e| matches!(e, Event::MessageAdded { message, .. } if message.role == polywright_core::conversation::Role::Agent))
        .count();
    assert_eq!(agent_texts, 1);
    h.stop();
}

#[test]
fn dispatch_needs_a_ready_backend_and_project_state() {
    let not_installed = Rig::with(
        Vec::new(),
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_string(),
        },
    );
    let got = results(
        not_installed,
        vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))],
    );
    assert_eq!(
        got,
        [error(
            "Leviath, which runs specialists, is not installed: brew install leviath. Ask the user to install it, then try again."
        )]
    );

    let unknown = Rig::with(Vec::new(), Vec::new(), BackendStatus::Unknown);
    let got = results(
        unknown,
        vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))],
    );
    assert!(got[0].0.starts_with("Leviath has not been checked yet."));

    let no_state = Rig::new(Vec::new()).without_state();
    let got = results(
        no_state,
        vec![
            call("d", DISPATCH_SPECIALIST, dispatch_args("coder")),
            call("v", READ_PANEL, json!({"id": "v"})),
        ],
    );
    assert_eq!(got, [error(NO_STATE), error(NO_STATE)]);

    let got = results(
        Rig::new(Vec::new()),
        vec![call("d", DISPATCH_SPECIALIST, dispatch_args("painter"))],
    );
    assert_eq!(
        got,
        [error(
            "There is no specialist called \"painter\". Choose one of: coder, investigator, scaffolder."
        )]
    );
}

#[test]
fn tasks_that_cannot_be_set_up_say_why() {
    let no_copy = with_details(NO_COPY, "couldn't open a test path: a test failure");
    let rig = Rig::new(Vec::new());
    rig.lander.fail("open");
    let got = results(
        rig,
        vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))],
    );
    assert_eq!(got, [error(&no_copy)]);

    // A record that cannot be saved takes its new workspace with it.
    let rig = Rig::new(Vec::new());
    rig.store.fail.set("save_task");
    let lander = rig.lander.clone();
    let got = results(
        rig,
        vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))],
    );
    assert_eq!(
        got,
        [error(
            "Could not save the task record: save_task.test is not valid: a test failure"
        )]
    );
    let calls = lander.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[1].starts_with("close task_"), "{calls:?}");

    let rig = Rig::new(Vec::new());
    rig.store.fail.set("save_task");
    rig.lander.fail("close");
    let got = results(
        rig,
        vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))],
    );
    assert_eq!(
        got,
        [error(
            "Could not save the task record: save_task.test is not valid: a test failure Its \
             workspace could not be removed either: couldn't close a test path: a test failure"
        )]
    );
}

#[test]
fn a_task_that_cannot_start_ends_its_activity() {
    let rig = Rig::new(Vec::new());
    rig.lander.fail("open");
    rig.reasoner.push(calls(vec![call(
        "d",
        DISPATCH_SPECIALIST,
        dispatch_args("coder"),
    )]));
    rig.reasoner.push(reply("Understood."));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Go");
    let activity = match h.next(
        "the task's activity",
        &|e| matches!(e, Event::ActivityStarted { label, .. } if label == "coder: Make it blue"),
    ) {
        Event::ActivityStarted { id, .. } => id,
        other => unreachable!("{other:?}"),
    };
    h.next("its failure", &|e| {
        *e == Event::ActivityFinished {
            id: activity,
            outcome: ActivityOutcome::Failed {
                message: with_details(NO_COPY, "couldn't open a test path: a test failure"),
            },
        }
    });
    h.turn_finished();
    h.stop();
}

#[test]
fn a_conversation_too_long_for_the_model_suggests_a_new_one() {
    let mut h = Rig::new(vec![fails(ReasonerError::Protocol(
        "HTTP 400: the input exceeds the context window of this model".to_string(),
    ))])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Hello");
    let text = h.notice_message();
    assert!(
        text.starts_with("This conversation has grown too long for the model ("),
        "{text}"
    );
    assert!(text.contains("Start a new conversation"), "{text}");
    h.turn_finished();
    h.stop();
}

#[test]
fn messages_for_a_conversation_that_is_not_open_are_refused() {
    let mut h = Rig::new(Vec::new()).start();
    let gone = polywright_core::ConversationId("conv_gone".to_string());
    h.say(&gone, "hello?");
    assert_eq!(h.notice(), "That conversation is not open.");
    assert_eq!(
        h.refused(&polywright_core::Subject::Conversation(gone)),
        "That conversation is not open."
    );
    h.stop();
}

#[test]
fn unknown_tools_and_bad_arguments_get_errors_the_agent_can_act_on() {
    let tools = "read_file, list_dir, search_files, check_environment, ask_user, record_assumption, \
                 dispatch_specialist, follow_up_task, task_status, stop_task, message_task, run_job, \
                 create_specialist, check_capability, keep_attachment, save_item, copy_item, set_kind, set_panel, find_items, \
                 merge_items, place_output, read_panel, edit_panel, panel_versions, restore_panel, \
                 report_bug, propose_structure, propose_panel, suggest_panel, mystery_tool";
    let got = results(
        Rig::new(Vec::new()),
        vec![
            call("fly", "fly", json!({})),
            call("project", PROPOSE_PROJECT, json!({})),
            call("mystery", MYSTERY_TOOL, json!({})),
            call("string", READ_FILE, Value::String("{not json".to_string())),
            call("parses", READ_FILE, Value::String("[1]".to_string())),
        ],
    );
    assert_eq!(
        got,
        [
            error(&format!(
                "There is no tool called \"fly\". The tools you can call are: {tools}."
            )),
            error(&format!(
                "There is no tool called \"propose_project\". The tools you can call are: {tools}."
            )),
            error(&format!(
                "There is no tool called \"mystery_tool\". The tools you can call are: {tools}."
            )),
            error(
                "The arguments for read_file are not a JSON object: line 1, column 2: key must \
                 be a string\n    {not json\n     ^\nAn object's key must be a string in double \
                 quotes here.\nCall read_file again with a JSON object that matches its schema: \
                 {\"type\":\"object\"}"
            ),
            error(
                "The arguments for read_file are not a JSON object: [1]\nCall read_file again \
                 with a JSON object that matches its schema: {\"type\":\"object\"}"
            ),
        ]
    );

    let names = [
        READ_FILE,
        LIST_DIR,
        SEARCH_FILES,
        ASK_USER,
        RECORD_ASSUMPTION,
        DISPATCH_SPECIALIST,
        FOLLOW_UP_TASK,
        TASK_STATUS,
        STOP_TASK,
        MESSAGE_TASK,
        READ_PANEL,
    ];
    let bad = json!({
        "path": 7, "query": 7, "question": 7, "summary": 7, "specialist": 7, "id": 7, "task": 7
    });
    let got = results(
        Rig::new(Vec::new()),
        names
            .iter()
            .map(|name| call(name, name, bad.clone()))
            .collect(),
    );
    for ((text, is_error), name) in got.iter().zip(names) {
        assert!(is_error);
        assert!(
            text.starts_with(&format!(
                "Invalid arguments for {name}: invalid type: integer `7`"
            )),
            "{text}"
        );
        assert!(
            text.ends_with(&format!(
                "Call {name} again with arguments that match its schema: {{\"type\":\"object\"}}"
            )),
            "{text}"
        );
    }
}

#[test]
fn the_creator_gets_errors_for_bad_proposals_too() {
    let rig = Rig::new(Vec::new()).without_state();
    rig.reasoner
        .push(calls(vec![call("p", PROPOSE_PROJECT, json!({"name": 1}))]));
    rig.reasoner.push(reply("Let me fix that."));
    let mut h = rig.start();
    h.send(Command::StartCreator(CreatorMode::NewProject));
    let conversation = match h.next("the creator", &|e| {
        matches!(e, Event::ConversationOpened { .. })
    }) {
        Event::ConversationOpened { conversation, .. } => conversation,
        other => unreachable!("{other:?}"),
    };
    h.say(&conversation, "Go");
    h.turn_finished();
    let (text, is_error) = result_of(&h.requests(2)[1], "p");
    assert!(is_error);
    assert!(
        text.starts_with("Invalid arguments for propose_project: invalid type: integer `1`"),
        "{text}"
    );
    h.stop();
}

#[test]
fn local_tools_answer_from_the_project() {
    let got = results(
        Rig::new(Vec::new()),
        vec![
            call("read", READ_FILE, json!({"path": "src/app.js"})),
            call("list", LIST_DIR, json!({"path": ""})),
            call("search", SEARCH_FILES, json!({"query": "ACCENT"})),
            call("missing", READ_FILE, json!({"path": "../etc"})),
        ],
    );
    assert_eq!(
        got,
        [
            ("     1\tconst accent = 'red';\n".to_string(), false),
            ("src/\nindex.html".to_string(), false),
            (
                "src/app.js:1: const accent = 'red';\nindex.html:2: <p>accent: red</p>".to_string(),
                false
            ),
            error("../etc contains \"..\"; use a path inside the project"),
        ]
    );
}

#[test]
fn the_reasoner_failing_ends_the_turn_with_a_notice() {
    let mut h = Rig::new(vec![fails(ReasonerError::Transport(
        "connection reset".to_string(),
    ))])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Hello");
    assert_eq!(
        h.notice_message(),
        "Could not reach the model API (connection reset). Check your connection, then try again."
    );
    h.turn_finished();
    // Out of scripted turns: the next message fails the same way.
    h.say(&conversation, "Again");
    assert!(
        h.notice_message()
            .contains(polywright_backend::fake::OUT_OF_TURNS)
    );
    h.turn_finished();
    h.stop();
}

#[test]
fn a_task_record_that_cant_be_saved_when_the_project_state_is_made_is_said() {
    let unit = Rig::new(Vec::new()).without_state().unit();
    let record = super::records::task(1, polywright_core::task::TaskStatus::Succeeded, &[]);
    unit.service
        .unsaved_tasks
        .lock()
        .unwrap()
        .insert(record.id.clone(), record);
    unit.rig.store.fail.set("save_task");
    let manifest = polywright_core::manifest::ProjectManifest::named("demo");
    unit.service.init_state(&manifest).unwrap();
    let warned = unit.events().into_iter().any(|event| {
        matches!(event, Event::Notice { text, .. } if text.starts_with("Could not save to .polywright/"))
    });
    assert!(warned, "the failed save is said");
}
