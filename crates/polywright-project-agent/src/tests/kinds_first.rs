//! A panel request that needs kinds the project lacks, end to end with the
//! fake backend and the scripted reasoner: the model designer designs them,
//! the user is asked to add them, and the panel designer runs again, once;
//! every stop ends in one report to the asker, and a restart runs no step
//! again.

use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_context::stage::StagedRun;
use polywright_context::testing::Seed;
use polywright_core::conversation::{Answer, MessageContent, NoticeTone, Question};
use polywright_core::decision::{DecisionCategory, Door};
use polywright_core::kind::{KindDef, KindId};
use polywright_core::store::ItemStore;
use polywright_core::task::{TaskDisposition, TaskStatus};
use polywright_core::{Command, ConversationId, Event, TaskId};
use serde_json::json;

use super::designer::{designed, finish, record, with_designer, write_spec};
use super::support::*;
use crate::kinds_first::{
    ADD_KINDS_TASK, ADD_THEM, NO_MODEL_DESIGNER, NOT_NOW, REPORT_LEAD, RESUMED, ROUTES_FILE,
};
use crate::panels::{NEEDS_KINDS, PANEL_DESIGNER};

/// The panel the user asks for.
const TITLE: &str = "Make a level panel";

/// What the Project Agent dispatches for it.
const TASK: &str = "One panel to lay out the game's levels.";

/// What the user says.
const ASKED: &str = "Make a level panel";

/// The tile set kind the project keeps.
fn tileset() -> KindDef {
    KindDef {
        id: KindId::new("tileset").unwrap(),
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
    }
}

/// A rig whose Project Agent dispatches the panel designer on the level
/// panel, then plays `after`; the model designer has a graph, and the
/// project keeps a tile set kind.
fn rig(after: Vec<Step>) -> Rig {
    let mut steps = vec![
        calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            json!({"specialist": PANEL_DESIGNER, "title": TITLE, "task": TASK}),
        )]),
        reply("I started the panel."),
    ];
    steps.extend(after);
    let mut rig = with_designer(Rig::new(steps)).with_lander();
    rig.catalog.model_designer.graph = json!({"stages": [{"name": "design"}]});
    rig.store.inner.save_kind(&tileset()).unwrap();
    rig
}

/// Finish the panel task `task` with its plan stage saying `kinds` are
/// missing.
fn plans_nothing(h: &Harness, task: &TaskId, kinds: &[&str]) {
    let staged = StagedRun::new(&h.rig.project.root, &task.0);
    std::fs::create_dir_all(staged.dir()).unwrap();
    let said = json!({"missing_kinds": kinds, "why": "Levels need a level kind."});
    std::fs::write(staged.dir().join("no_plan.json"), said.to_string()).unwrap();
    finish(h, task, TaskStatus::Succeeded, "No plan.");
}

/// The model designer's answer: the level kind, linking to the tile set,
/// approved.
fn level() -> String {
    json!({"verdict": "approve", "findings": [], "kinds": [{
        "id": "level", "name": "Level", "description": "A stage of the game.",
        "fields": [{"name": "theme", "type": "string"}],
        "parts": [{"name": "music", "accepts": "audio/*", "contract": "audio@1",
                   "spec": {"seconds": 10}}],
        "refs": [{"name": "tiles", "kind": "tileset"}]
    }]})
    .to_string()
}

/// The card of `task`, once it ended.
fn card(h: &mut Harness, task: &TaskId) -> (TaskStatus, String) {
    let task = task.clone();
    let shown = h.message(
        "the task's card",
        &move |c| matches!(c, MessageContent::TaskFinished { task: ended, .. } if *ended == task),
    );
    match shown.content {
        MessageContent::TaskFinished {
            status, summary, ..
        } => (status, summary),
        other => unreachable!("{other:?}"),
    }
}

/// The user asks for the panel and its plan finds the level kind missing:
/// the conversation, the panel task and the model designer's.
fn waiting(h: &mut Harness) -> (ConversationId, TaskId, TaskId) {
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    plans_nothing(h, &first, &["level"]);
    let (status, summary) = card(h, &first);
    assert!(matches!(status, TaskStatus::Failed { .. }), "{status:?}");
    assert!(summary.contains(NEEDS_KINDS), "{summary}");
    let designer = h.task_started();
    (conversation, first, designer)
}

/// [`waiting`], then the model designer hands back the level kind and
/// the user is asked to add it.
fn asked(h: &mut Harness) -> (ConversationId, TaskId, Question) {
    let (conversation, first, designer) = waiting(h);
    let shown = h.notice_message();
    assert!(shown.contains("waiting on new kinds"), "{shown}");
    finish(h, &designer, TaskStatus::Succeeded, &level());
    (conversation, first, h.question())
}

/// Answer `question` in `conversation` with its option `index`.
fn answer(h: &Harness, conversation: &ConversationId, question: &Question, index: usize) {
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id.clone(),
        answer: Answer::Option(index),
    });
}

/// The next report posted, once the Project Agent was told it.
fn reported(h: &mut Harness) -> String {
    let shown = h.message("the report", &|c| {
        matches!(c, MessageContent::Notice { text, tone: NoticeTone::Warning }
            if text.contains("Nothing more runs for it on its own"))
    });
    let MessageContent::Notice { text, .. } = shown.content else {
        unreachable!()
    };
    let told = h.requests(3)[2].clone();
    assert!(
        format!("{:?}", told.history).contains(REPORT_LEAD),
        "the Project Agent takes it up"
    );
    text
}

/// The routes kept on disk; none when none was ever kept.
fn kept(h: &Harness) -> serde_json::Value {
    let file = h.rig.project.root.join(".polywright").join(ROUTES_FILE);
    let text = std::fs::read_to_string(file).unwrap_or_else(|_| "{}".to_string());
    serde_json::from_str(&text).unwrap()
}

#[test]
fn a_panel_that_needs_a_kind_has_it_designed_added_and_then_made() {
    let mut h = rig(Vec::new()).start();
    let (conversation, first, designer) = waiting(&mut h);
    let shown = h.notice_message();
    assert_eq!(
        shown,
        format!(
            "The panel \"{TITLE}\" is waiting on new kinds: the project has no level kind. The \
             model designer is designing the level kind first; once you add them, the panel \
             designer runs again on this request."
        )
    );
    // The task list says so on the panel's task too.
    let notes = record(&h, &first).result.unwrap().notes;
    assert!(notes.contains(&shown), "{notes:?}");
    // The model designer gets the request, the missing kind and the
    // project's kinds, which its check reads beside its own.
    let request = h.rig.backend.started_task(&designer);
    assert_eq!(request.instructions, ADD_KINDS_TASK);
    assert_eq!(
        request.title,
        format!("Design the level kind for \"{TITLE}\"")
    );
    let context = |name: &str| {
        let found = request.context.iter().find(|(key, _)| key == name);
        found.map(|(_, text)| text.clone()).unwrap()
    };
    assert!(context("request").contains(TASK) && context("request").contains(ASKED));
    assert!(context("request").contains("no level kind. Levels need a level kind."));
    assert_eq!(
        context("sketch"),
        json!([{"id": "level", "name": "Level", "description": ""}]).to_string()
    );
    let desk = StagedRun::new(&h.rig.project.root, &designer.0)
        .desk()
        .unwrap()
        .unwrap();
    assert_eq!(desk.kinds, vec![tileset()]);
    assert_eq!(kept(&h)[&first.0]["step"]["step"], "designing");
    finish(&h, &designer, TaskStatus::Succeeded, &level());
    let question = h.question();
    assert_eq!(
        question.prompt,
        format!(
            "Add this kind to the project, so the panel designer can make \"{TITLE}\"?\n\n- \
             Level (level): A stage of the game.; fields: theme; parts: music (audio@1); links: tiles \
             to tileset"
        )
    );
    let labels: Vec<&str> = question.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, [ADD_THEM, NOT_NOW]);
    assert_eq!(
        (question.door, question.category),
        (Door::OneWay, DecisionCategory::Data)
    );
    answer(&h, &conversation, &question, 0);
    let resumed = h.task_started();
    let shown = h.notice_message();
    assert_eq!(
        shown,
        format!(
            "Added the Level kind. The panel \"{TITLE}\" resumed: the panel designer is running \
             again on the request."
        )
    );
    let kinds = h.rig.store.inner.load_kinds().unwrap();
    assert!(kinds.iter().any(|kind| kind.id.as_str() == "level"));
    let again = h.rig.backend.started_task(&resumed);
    assert_eq!(again.title, format!("{TITLE}{RESUMED}"));
    assert_eq!(again.instructions, TASK);
    assert!(
        again
            .context
            .contains(&("request".to_string(), ASKED.to_string()))
    );
    write_spec(&again, "levels", &super::designer::spec("levels", "Levels"));
    finish(
        &h,
        &resumed,
        TaskStatus::Succeeded,
        &designed(&["levels"], &[]),
    );
    let (status, summary) = card(&mut h, &resumed);
    assert_eq!(status, TaskStatus::Succeeded, "{summary}");
    h.until("the panel lands", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(r)
                if r.id == resumed && r.disposition == TaskDisposition::Landed)
        })
    });
    polywright_testkit::wait_until("the route to be over", &mut || kept(&h) == json!({}));
    // No report, and no turn of the Project Agent's.
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 2);
    h.stop();
}

#[test]
fn declining_the_kinds_ends_the_request_with_a_report() {
    let mut h = rig(vec![reply("I told them.")]).start();
    let (conversation, _, question) = asked(&mut h);
    answer(&h, &conversation, &question, 1);
    let report = reported(&mut h);
    assert!(
        report.starts_with(&format!(
            "The panel \"{TITLE}\" wasn't made: you chose not to add the kinds."
        )),
        "{report}"
    );
    assert!(report.contains(&format!("Asked: {TASK}")));
    assert!(
        report.contains("- The panel designer planned no panel: the project has no level kind.")
    );
    assert!(
        report.contains(
            "- The model designer designed the Level kind, and its review approved them."
        )
    );
    assert!(report.contains(&format!(
        "- You were asked to add the Level kind, and chose \"{NOT_NOW}\"."
    )));
    let kinds = h.rig.store.inner.load_kinds().unwrap();
    assert!(!kinds.iter().any(|kind| kind.id.as_str() == "level"));
    assert_eq!(kept(&h), json!({}));
    assert_eq!(h.rig.backend.started().len(), 2, "nothing more ran");
    h.stop();
}

#[test]
fn a_model_designer_that_fails_ends_the_request_with_a_report() {
    let mut h = rig(vec![reply("I told them.")]).start();
    let (_, _, designer) = waiting(&mut h);
    let failed = TaskStatus::Failed {
        message: "the model was cut off".to_string(),
    };
    finish(&h, &designer, failed, "");
    let report = reported(&mut h);
    assert!(report.contains("wasn't made: the model designer didn't design the kinds."));
    assert!(report.contains("handed back no kinds"), "{report}");
    assert_eq!(kept(&h), json!({}));
    h.stop();
}

#[test]
fn kinds_the_review_sent_back_are_never_asked_about() {
    let mut h = rig(vec![reply("I told them.")]).start();
    let (_, _, designer) = waiting(&mut h);
    let revised = json!({"verdict": "revise", "kinds": [],
        "findings": [{"kind": "level", "problem": "no tiles", "fix": "link the tile set"}]});
    finish(&h, &designer, TaskStatus::Succeeded, &revised.to_string());
    let report = reported(&mut h);
    assert!(report.contains("wasn't made: the model designer's kinds weren't approved."));
    assert!(report.contains("  - level: no tiles (link the tile set)\n  - no kind was designed"));
    let questions = h.count(&|e| question_of(e).is_some());
    assert_eq!(questions, 0);
    h.stop();
}

#[test]
fn a_request_resumed_after_a_restart_runs_no_step_again_and_stops_when_kinds_are_still_missing() {
    let mut h = rig(vec![reply("I told them.")]).start();
    let (conversation, first, question) = asked(&mut h);
    let rig = h.stop();
    assert_eq!(rig.backend.started().len(), 2);
    // Reopened: the question waits, and nothing starts again.
    let mut h = rig.start();
    assert_eq!(h.open(), conversation);
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 2);
    assert_eq!(h.count(&|e| question_of(e).is_some()), 0, "not asked again");
    assert_eq!(kept(&h)[&first.0]["step"]["step"], "asked");
    answer(&h, &conversation, &question, 0);
    let resumed = h.task_started();
    // The second run still finds a kind missing: the request stops there.
    plans_nothing(&h, &resumed, &["tileset-v2"]);
    let report = reported(&mut h);
    assert!(
        report.contains(
            "wasn't made: the panel designer still found kinds missing once they were added."
        ),
        "{report}"
    );
    assert!(report.contains("- You added the Level kind to the project."));
    assert!(
        report.contains(
            "- The panel designer ran again with them, and still found no tileset-v2 kind."
        )
    );
    assert_eq!(kept(&h), json!({}));
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 3, "one round only");
    h.stop();
}

#[test]
fn a_build_without_the_model_designer_reports_at_once() {
    let mut rig = rig(vec![reply("I told them.")]);
    rig.catalog.model_designer.graph = serde_json::Value::Null;
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    plans_nothing(&h, &first, &["level", "tileset-v2"]);
    let report = reported(&mut h);
    assert!(report.contains(&format!(
        "wasn't made: the model designer couldn't start: {NO_MODEL_DESIGNER}."
    )));
    assert!(report.contains("no level and tileset-v2 kinds"), "{report}");
    assert_eq!(kept(&h), json!({}));
    h.stop();
}

#[test]
fn a_panel_task_that_fails_otherwise_starts_nothing() {
    let mut h = rig(Vec::new()).start();
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    let failed = TaskStatus::Failed {
        message: "the run broke".to_string(),
    };
    finish(&h, &first, failed, "");
    card(&mut h, &first);
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 1);
    assert_eq!(h.rig.reasoner.request_count(), 2);
    h.stop();
}

#[test]
fn kinds_that_cant_be_saved_end_the_request_with_a_report() {
    let mut h = rig(vec![reply("I told them.")]).start();
    let (conversation, _, question) = asked(&mut h);
    h.rig.store.fail.set("save_kind");
    answer(&h, &conversation, &question, 0);
    let report = reported(&mut h);
    assert!(
        report.contains("wasn't made: the kinds couldn't be saved."),
        "{report}"
    );
    assert!(report.contains("- You added the Level kind, and they couldn't be saved:"));
    assert_eq!(h.rig.backend.started().len(), 2);
    h.stop();
}

#[test]
fn a_panel_designer_that_cant_start_again_ends_the_request_with_a_report() {
    let mut h = rig(vec![reply("I told them.")]).start();
    let (conversation, _, question) = asked(&mut h);
    h.rig.backend.fail.set("probe_down");
    answer(&h, &conversation, &question, 0);
    let report = reported(&mut h);
    assert!(
        report.contains("wasn't made: the panel designer couldn't start again:"),
        "{report}"
    );
    // The kinds were added all the same: History can take them back.
    let kinds = h.rig.store.inner.load_kinds().unwrap();
    assert!(kinds.iter().any(|kind| kind.id.as_str() == "level"));
    h.stop();
}
