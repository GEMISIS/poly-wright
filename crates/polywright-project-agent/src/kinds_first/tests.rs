//! The routes' ledger, the words a route says, and its steps where no
//! conversation is open.

use polywright_backend::tools::ProposedKind;
use polywright_context::testing::Seed;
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

fn id(text: &str) -> TaskId {
    TaskId(text.to_string())
}

/// A route started by the panel task `first`, at `step`.
fn route(first: &str, step: Step) -> Route {
    Route {
        first: id(first),
        conversation: ConversationId("c1".to_string()),
        args: setup_args(PANEL_DESIGNER, "Levels", "A level panel.".to_string()),
        request: "Make a level panel".to_string(),
        earlier: "Make a files panel".to_string(),
        missing: vec!["level".to_string()],
        tried: vec!["The panel designer planned no panel.".to_string()],
        step,
    }
}

fn designing(task: Option<&str>) -> Step {
    Step::Designing { task: task.map(id) }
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
    routes.put(route("p1", designing(Some("m1"))));
    routes.put(route("p2", asking("q1")));
    routes.put(route("p3", Step::Resumed { task: None }));
    let reopened = Routes::new(root);
    assert_eq!(
        reopened.waiting_on(None, &id("m1")),
        Some(route("p1", designing(Some("m1"))))
    );
    assert_eq!(reopened.waiting_on(None, &id("p1")), None);
    // A step still starting waits on whichever task its route names.
    assert_eq!(
        reopened
            .waiting_on(Some(&id("p3")), &id("r1"))
            .unwrap()
            .first,
        id("p3")
    );
    assert_eq!(reopened.waiting_on(Some(&id("p1")), &id("r1")), None);
    assert_eq!(reopened.waiting_on(Some(&id("p2")), &id("r1")), None);
    reopened.started(&id("p3"), &id("r1"));
    reopened.started(&id("p3"), &id("r2"));
    reopened.started(&id("p2"), &id("r2"));
    reopened.started(&id("gone"), &id("r2"));
    assert_eq!(
        reopened.waiting_on(None, &id("r1")).unwrap().first,
        id("p3"),
        "started once"
    );
    let question = QuestionId("q1".to_string());
    assert!(reopened.asks(&question));
    assert!(!reopened.asks(&QuestionId("q2".to_string())));
    assert!(reopened.interrupted().is_empty());
    let (answered, kinds) = reopened.answered(&question).unwrap();
    assert_eq!((answered.first, kinds.len()), (id("p2"), 1));
    assert_eq!(reopened.answered(&question), None, "answered once");
    // Answered and not carried out: a restart finds it cut short.
    let cut = Routes::new(root).interrupted();
    assert_eq!(cut.len(), 1);
    assert!(matches!(cut[0].step, Step::Accepted { .. }));
    // A route that ends holds the next one in its conversation back until
    // the user writes again.
    let home = ConversationId("c1".to_string());
    assert!(reopened.may_start(&home, 0));
    reopened.end(&route("p1", designing(Some("m1"))), 2);
    assert!(!Routes::new(root).may_start(&home, 2));
    assert!(Routes::new(root).may_start(&home, 3));
    assert_eq!(Routes::new(root).waiting_on(None, &id("m1")), None);
    // The requests dispatched are noted until their task ends.
    let noted = Dispatched {
        conversation: home.clone(),
        args: setup_args(PANEL_DESIGNER, "Levels", "A level panel.".to_string()),
        request: crate::context::Requests {
            latest: "Make a level panel".to_string(),
            earlier: String::new(),
        },
    };
    reopened.dispatched(&id("t1"), noted.clone());
    assert_eq!(reopened.take_dispatched(&id("t1")), Some(noted));
    assert_eq!(reopened.take_dispatched(&id("t1")), None);
}

#[test]
fn an_unreadable_ledger_of_routes_is_set_aside() {
    let project = polywright_testkit::TempProject::new();
    let file = project.path().join(MARKER_DIR).join(ROUTES_FILE);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{\"routes\": 3}").unwrap();
    let routes = Routes::new(project.path());
    assert!(routes.interrupted().is_empty());
    let aside = format!("{}.{}", file.display(), crate::ledger::UNREADABLE);
    assert_eq!(std::fs::read_to_string(aside).unwrap(), "{\"routes\": 3}");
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
    let one = kinds_question("Levels", std::slice::from_ref(&bare), &[]);
    assert!(one.prompt.starts_with("Add this kind to the project"));
    let two = kinds_question("Levels", &[bare.clone(), full.clone()], &[]);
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
        &route("p1", designing(Some("m1"))),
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

/// The messages kept in the transcript of the conversation `c1`.
fn kept_messages(unit: &crate::tests::support::Unit) -> Vec<MessageContent> {
    let saved = unit
        .rig
        .store
        .inner
        .load_transcript(&ConversationId("c1".to_string()))
        .unwrap();
    saved
        .into_iter()
        .filter_map(|kept| match kept {
            TranscriptRecord::Message { message } => Some(message.content),
            _ => None,
        })
        .collect()
}

#[test]
fn a_question_for_a_conversation_not_open_waits_in_its_transcript() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    service
        .kind_routes()
        .put(route("p1", designing(Some("m1"))));
    let record = TaskRecord {
        id: id("m1"),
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
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    };
    service.route_ended(&record, None);
    let asked = kept_messages(&unit)
        .into_iter()
        .find_map(|content| match content {
            MessageContent::Question(question) => Some(question),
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
fn a_report_for_a_conversation_not_open_waits_in_its_transcript() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    service
        .kind_routes()
        .put(route("p1", designing(Some("m1"))));
    service.route_stopped(route("p1", designing(Some("m1"))), "it stopped".to_string());
    let told = unit.events().into_iter().any(|event| {
        matches!(event, Event::Notice { text, .. }
            if text == "The panel \"Levels\" wasn't made: it stopped. Nothing more runs for it \
                        on its own.")
    });
    assert!(told, "the user hears it stopped");
    let kept = kept_messages(&unit);
    let report = report_text(&route("p1", designing(Some("m1"))), "it stopped");
    assert!(
        kept.iter().any(
            |content| matches!(content, MessageContent::Notice { text, .. } if *text == report)
        ),
        "and the whole report waits in its transcript: {kept:?}"
    );
    assert!(service.kind_routes().waiting_on(None, &id("m1")).is_none());
}

#[test]
fn a_resumed_request_is_held_to_the_checks_its_dispatch_was() {
    let unit = Rig::new(Vec::new()).unit();
    let resumed = unit
        .service
        .resume_panels(&route("p1", designing(Some("m1"))), &[]);
    assert_eq!(resumed, Err(NO_DESIGNER.to_string()));
    let unit = crate::tests::designer::with_designer(Rig::new(Vec::new())).unit();
    let mut gone = route("p1", designing(Some("m1")));
    gone.args.items = vec!["character/nobody".to_string()];
    let refused = unit.service.resume_panels(&gone, &[]).unwrap_err();
    assert_eq!(Some(refused), unit.service.items_problem(&gone.args));
}

#[test]
fn only_a_route_s_model_designer_has_the_project_s_kinds_on_its_desk() {
    let unit = Rig::new(Vec::new()).unit();
    let tileset = polywright_core::kind::KindDef {
        id: polywright_core::kind::KindId::new("tileset").unwrap(),
        name: "Tile set".to_string(),
        description: String::new(),
        extends: None,
        fields: None,
        parts: Vec::new(),
        refs: Vec::new(),
        layout: None,
        identity: Vec::new(),
        policy: Default::default(),
        internal: false,
    };
    unit.rig.store.inner.save_kind(&tileset).unwrap();
    let copy = tempfile::tempdir().unwrap();
    let mut graph = json!({"stages": [{"name": "design"}]});
    // A task whose text reads like a route's is no route's.
    unit.service.model_desk(&id("m9"), copy.path(), &mut graph);
    let desk = polywright_context::stage::StagedRun::new(&unit.rig.project.root, "m9")
        .desk()
        .unwrap()
        .unwrap();
    assert!(desk.kinds.is_empty());
}

#[test]
fn kinds_are_matched_by_id_then_loosely() {
    assert_eq!(loose("Tile-Sets"), "tileset");
    assert_eq!(loose("enemies"), "enemy");
    assert_eq!(loose("sound effect"), "soundeffect");
    assert_eq!(loose("s"), "s");
    let missing = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    let (pairs, lacking) = matched(
        &missing(&["enemies", "tileset", "sound-effect", "level", "map"]),
        &["enemy", "tile_set", "sound_effect", "levels", "level"],
    );
    let pairs: Vec<(&str, &str)> = pairs
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("enemies", "enemy"),
            ("tileset", "tile_set"),
            ("sound-effect", "sound_effect"),
            ("level", "level"),
        ]
    );
    assert_eq!(lacking, ["map"]);
}
