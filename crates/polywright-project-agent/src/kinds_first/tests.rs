//! The routes' ledger, the words a route says, and its steps where no
//! conversation is open.

use polywright_backend::tools::ProposedKind;
use polywright_core::conversation::MessageContent;
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::Event;
use polywright_core::{ConversationId, MARKER_DIR, QuestionId, TaskId};
use serde_json::json;

use super::*;
use crate::tests::support::Rig;

fn kind(value: serde_json::Value) -> ProposedKind {
    serde_json::from_value(value).unwrap()
}

/// A route started by the panel task `first`, at `step`.
fn route(first: &str, step: Step) -> Route {
    Route {
        first: TaskId(first.to_string()),
        conversation: ConversationId("c1".to_string()),
        args: setup_args(PANEL_DESIGNER, "Levels", "A level panel.".to_string()),
        request: "Make a level panel".to_string(),
        missing: vec!["level".to_string()],
        tried: vec!["The panel designer planned no panel.".to_string()],
        step,
    }
}

fn designing(task: &str) -> Step {
    Step::Designing {
        task: TaskId(task.to_string()),
    }
}

fn asking(question: &str) -> Step {
    Step::Asked {
        question: QuestionId(question.to_string()),
        kinds: vec![kind(json!({"id": "level", "name": "Level"}))],
    }
}

#[test]
fn routes_are_kept_across_a_restart_and_each_step_is_taken_once() {
    let project = polywright_testkit::TempProject::new();
    let root = project.path();
    let routes = Routes::new(root);
    routes.put(route("p1", designing("m1")));
    routes.put(route("p2", asking("q1")));
    routes.put(route(
        "p3",
        Step::Resumed {
            task: TaskId("r1".to_string()),
        },
    ));
    let reopened = Routes::new(root);
    assert_eq!(
        reopened.of_task(&TaskId("m1".to_string())),
        Some(route("p1", designing("m1")))
    );
    assert_eq!(
        reopened.of_task(&TaskId("r1".to_string())).unwrap().first.0,
        "p3"
    );
    assert_eq!(reopened.of_task(&TaskId("p1".to_string())), None);
    let question = QuestionId("q1".to_string());
    assert!(reopened.asks(&question));
    assert!(!reopened.asks(&QuestionId("q2".to_string())));
    let (taken, kinds) = reopened.take_asked(&question).unwrap();
    assert_eq!((taken.first.0.as_str(), kinds.len()), ("p2", 1));
    assert_eq!(reopened.take_asked(&question), None, "answered once");
    assert!(!Routes::new(root).asks(&question), "and forgotten");
    reopened.end(&TaskId("p1".to_string()));
    reopened.end(&TaskId("p1".to_string()));
    assert_eq!(Routes::new(root).of_task(&TaskId("m1".to_string())), None);
    // A route whose step couldn't start is never kept.
    let refused = reopened.start(|| Err("no".to_string()));
    assert_eq!(refused, Err("no".to_string()));
    let started = reopened.start(|| Ok(route("p4", designing("m4"))));
    assert_eq!(started.unwrap().first.0, "p4");
    assert!(
        Routes::new(root)
            .of_task(&TaskId("m4".to_string()))
            .is_some()
    );
}

#[test]
fn routes_that_cant_be_kept_still_go_on_in_memory() {
    let project = polywright_testkit::TempProject::new();
    let file = project.path().join(MARKER_DIR).join(ROUTES_FILE);
    std::fs::create_dir_all(&file).unwrap();
    let routes = Routes::new(project.path());
    routes.put(route("p1", designing("m1")));
    assert!(routes.of_task(&TaskId("m1".to_string())).is_some());
    assert!(file.is_dir(), "nothing was written over the folder");
}

#[test]
fn a_kinds_question_says_what_each_kind_holds() {
    let bare = kind(json!({"id": "note", "name": "Note"}));
    let full = kind(json!({
        "id": "level", "name": "Level", "description": " A stage. ",
        "fields": [{"name": "theme", "type": "string"}, {"name": "par", "type": "integer"}],
        "parts": [{"name": "map", "accepts": "application/json", "contract": "tile_map@1"},
                  {"name": "notes", "accepts": "text/*"}],
        "refs": [{"name": "tiles", "kind": "tileset"}]
    }));
    assert_eq!(kind_line(&bare), "- Note (note)");
    assert_eq!(
        kind_line(&full),
        "- Level (level): A stage.; fields: theme, par; parts: map (tile_map@1), notes; links: \
         tiles to tileset"
    );
    let one = kinds_question("Levels", std::slice::from_ref(&bare));
    assert!(one.prompt.starts_with("Add this kind to the project"));
    let two = kinds_question("Levels", &[bare.clone(), full.clone()]);
    assert!(two.prompt.starts_with("Add these kinds to the project"));
    assert_eq!(two.recommended, Some(0));
    assert!(!two.allow_free_text);
    assert_eq!(kind_names(&[]), "no kind");
    assert_eq!(kind_names(std::slice::from_ref(&bare)), "the Note kind");
    assert_eq!(kind_names(&[bare, full]), "the Note and Level kinds");
    assert_eq!(kinds_words(&["level".to_string()]), "level kind");
    let two = ["level".to_string(), "tileset".to_string()];
    assert_eq!(kinds_words(&two), "level and tileset kinds");
    assert_eq!(named("tile_set-v2"), "Tile set v2");
    assert_eq!(named(""), "");
}

#[test]
fn a_report_says_what_was_asked_tried_and_why_it_stopped() {
    let text = report_text(
        &route("p1", designing("m1")),
        "you chose not to add the kinds",
    );
    assert_eq!(
        text,
        "The panel \"Levels\" wasn't made: you chose not to add the kinds. Nothing more runs for \
         it on its own.\n\nAsked: A level panel.\n\nTried, once:\n- The panel designer planned \
         no panel.\n\nTo go on, change the request, or say which kinds the project should keep, \
         and ask again."
    );
}

#[test]
fn a_question_for_a_conversation_not_open_waits_in_its_transcript() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    service.kind_routes().put(route("p1", designing("m1")));
    let record = TaskRecord {
        id: TaskId("m1".to_string()),
        conversation: Some(ConversationId("c1".to_string())),
        specialist: "model-designer".to_string(),
        title: "Design the level kind".to_string(),
        instructions: ADD_KINDS_TASK.to_string(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::from("/work/m1"),
        branch: None,
        base: None,
        created_at: chrono::Utc::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: Some(TaskResult {
            summary: json!({"verdict": "approve", "findings": [],
                            "kinds": [{"id": "level", "name": "Level"}]})
            .to_string(),
            ..TaskResult::default()
        }),
        disposition: polywright_core::task::TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
    };
    service.route_ended(&record, false);
    let saved = unit
        .rig
        .store
        .inner
        .load_transcript(&ConversationId("c1".to_string()))
        .unwrap();
    let asked = saved.iter().find_map(|kept| match kept {
        TranscriptRecord::Message { message } => match &message.content {
            MessageContent::Question(question) => Some(question.clone()),
            _ => None,
        },
        _ => None,
    });
    let asked = asked.expect("the question is in its transcript");
    assert!(service.kind_routes().asks(&asked.id));
    // An answer to a question no route asks does nothing.
    let other = Question {
        id: QuestionId("q-other".to_string()),
        ..asked
    };
    let conversation = ConversationId("c1".to_string());
    service.kinds_answered(&conversation, &other, 0, ADD_THEM);
    assert!(unit.events().is_empty());
}

#[test]
fn a_report_for_a_conversation_not_open_is_a_notice() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    service.kind_routes().put(route("p1", designing("m1")));
    service.route_stopped(route("p1", designing("m1")), "it stopped".to_string());
    let told = unit.events().into_iter().any(|event| {
        matches!(event, Event::Notice { text, .. }
            if text.starts_with("The panel \"Levels\" wasn't made: it stopped."))
    });
    assert!(told);
    assert!(
        service
            .kind_routes()
            .of_task(&TaskId("m1".to_string()))
            .is_none()
    );
}

#[test]
fn a_build_without_the_panel_designer_cant_resume() {
    let unit = Rig::new(Vec::new()).unit();
    let resumed = unit.service.resume_panels(&route("p1", designing("m1")));
    assert_eq!(resumed, Err(NO_DESIGNER.to_string()));
}
