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
use polywright_core::store::{ItemStore, StateStore, TranscriptRecord};
use polywright_core::task::{TaskDisposition, TaskStatus};
use polywright_core::{Command, ConversationId, Event, QuestionId, TaskId};
use polywright_testkit::wait_until;
use serde_json::json;

use super::designer::{designed, finish, record, with_designer, with_panel, write_spec};
use super::support::*;
use crate::context::EARLIER_CONTEXT;
use crate::kinds_first::{
    ADD_KINDS_TASK, ADD_THEM, ADDED_FOR_IT, NO_MODEL_DESIGNER, NOT_NOW, REPORT_LEAD, RESUMED,
    ROUTES_FILE, Route, Routes, Step as RouteStep,
};
use crate::panels::{NEEDS_KINDS, PANEL_DESIGNER};

/// The change to a panel the user asks for.
const TITLE: &str = "Add levels to the overview panel";

/// What the Project Agent dispatches for it.
const TASK: &str = "List the game's levels on the overview panel.";

/// What the panel must do, as the dispatch says it.
const ACCEPT: &str = "Every level is listed.";

/// What the user says.
const ASKED: &str = "Add levels to the overview panel";

/// A kind of the project's own, with no fields or parts, named `name`.
fn bare(id: &str, name: &str) -> KindDef {
    KindDef {
        id: KindId::new(id).unwrap(),
        name: name.to_string(),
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

/// The tile set kind the project keeps.
fn tileset() -> KindDef {
    bare("tileset", "Tile set")
}

/// The Project Agent's dispatch of the level panel.
fn dispatch() -> Step {
    calls(vec![call(
        "d",
        DISPATCH_SPECIALIST,
        json!({"specialist": PANEL_DESIGNER, "title": TITLE, "task": TASK,
               "acceptance": [ACCEPT]}),
    )])
}

/// A rig whose Project Agent dispatches the panel designer on the level
/// panel, then plays `after`; the model designer has a graph, and the
/// project keeps a tile set kind.
fn rig(after: Vec<Step>) -> Rig {
    let mut steps = vec![dispatch(), reply("I started the panel.")];
    steps.extend(after);
    let rig = with_designer(Rig::new(steps)).with_lander();
    let mut rig = with_panel(rig, "overview", "Overview");
    rig.catalog.model_designer.graph = model_designer_stub();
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

/// The level kind, linking to the tile set.
fn level_kind() -> serde_json::Value {
    json!({
        "id": "level", "name": "Level", "description": "A stage of the game.",
        "fields": [{"name": "theme", "type": "string"}],
        "parts": [{"name": "music", "accepts": "audio/*", "contract": "audio@1",
                   "spec": {"seconds": 10}}],
        "refs": [{"name": "tiles", "kind": "tileset"}]
    })
}

/// The model designer's answer, `kinds` approved.
fn approved(kinds: serde_json::Value) -> String {
    json!({"verdict": "approve", "findings": [], "kinds": kinds}).to_string()
}

/// The model designer's answer: the level kind, approved.
fn level() -> String {
    approved(json!([level_kind()]))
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

/// The user asks for the panel and its plan finds `kinds` missing: the
/// conversation, the panel task and the model designer's.
fn waiting_for(h: &mut Harness, kinds: &[&str]) -> (ConversationId, TaskId, TaskId) {
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    plans_nothing(h, &first, kinds);
    let (status, summary) = card(h, &first);
    assert!(matches!(status, TaskStatus::Failed { .. }), "{status:?}");
    assert!(summary.contains(NEEDS_KINDS), "{summary}");
    let designer = h.task_started();
    (conversation, first, designer)
}

/// [`waiting_for`] the level kind.
fn waiting(h: &mut Harness) -> (ConversationId, TaskId, TaskId) {
    waiting_for(h, &["level"])
}

/// [`waiting_for`] `kinds`, then the model designer hands back `designed`
/// and the user is asked to add them.
fn asked_for(
    h: &mut Harness,
    kinds: &[&str],
    designed: &str,
) -> (ConversationId, TaskId, Question) {
    let (conversation, first, designer) = waiting_for(h, kinds);
    let shown = h.notice_message();
    assert!(shown.contains("waiting on new kinds"), "{shown}");
    finish(h, &designer, TaskStatus::Succeeded, designed);
    (conversation, first, h.question())
}

/// [`asked_for`] the level kind.
fn asked(h: &mut Harness) -> (ConversationId, TaskId, Question) {
    asked_for(h, &["level"], &level())
}

/// Answer `question` in `conversation` with its option `index`.
fn answer(h: &Harness, conversation: &ConversationId, question: &Question, index: usize) {
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id.clone(),
        answer: Answer::Option(index),
    });
}

/// The next report posted, once the Project Agent was told it in its
/// `turn`th request.
fn reported_in(h: &mut Harness, turn: usize) -> String {
    let shown = h.message("the report", &|c| {
        matches!(c, MessageContent::Notice { text, tone: NoticeTone::Warning }
            if text.contains("Nothing more runs for it on its own"))
    });
    let MessageContent::Notice { text, .. } = shown.content else {
        unreachable!()
    };
    let told = h.requests(turn)[turn - 1].clone();
    assert!(
        format!("{:?}", told.history).contains(REPORT_LEAD),
        "the Project Agent takes it up"
    );
    text
}

/// [`reported_in`] the Project Agent's third request.
fn reported(h: &mut Harness) -> String {
    reported_in(h, 3)
}

/// The routes kept on disk, by the panel task that started each.
fn routes(h: &Harness) -> serde_json::Value {
    let file = h.rig.project.root.join(".polywright").join(ROUTES_FILE);
    let text = std::fs::read_to_string(file).unwrap_or_else(|_| "{}".to_string());
    let kept: serde_json::Value = serde_json::from_str(&text).unwrap();
    kept.get("routes").cloned().unwrap_or_else(|| json!({}))
}

/// The kinds the project keeps, by id and name.
fn kinds(h: &Harness) -> Vec<(String, String)> {
    let kept = h.rig.store.inner.load_kinds().unwrap();
    kept.into_iter()
        .map(|kind| (kind.id.to_string(), kind.name))
        .collect()
}

#[test]
fn a_panel_that_needs_a_kind_has_it_designed_added_and_then_made() {
    let mut h = rig(vec![reply("Noted.")]).start();
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    // The user goes on talking: the request carries their words as they
    // were when it was made.
    h.say(&conversation, "Also, the sky should be purple.");
    h.turn_finished();
    plans_nothing(&h, &first, &["level"]);
    card(&mut h, &first);
    let designer = h.task_started();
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
    assert!(!context("request").contains("purple"), "the words then");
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
    let step = &routes(&h)[&first.0]["step"];
    assert_eq!(step["step"], "designing");
    assert_eq!(step["task"], designer.0.as_str());
    finish(&h, &designer, TaskStatus::Succeeded, &level());
    let question = h.question();
    assert_eq!(
        question.prompt,
        format!(
            "Add this kind to the project, so the panel designer can make \"{TITLE}\"?\n\n- \
             Level (level): A stage of the game.; fields: theme; parts: music (audio@1); links: \
             tiles to tileset"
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
    assert!(kinds(&h).contains(&("level".to_string(), "Level".to_string())));
    // The request as the Project Agent dispatched it, and the user's words
    // then.
    let again = h.rig.backend.started_task(&resumed);
    assert_eq!(again.title, format!("{TITLE}{RESUMED}"));
    assert_eq!(again.instructions, TASK);
    assert_eq!(again.acceptance, [ACCEPT]);
    let words = again.context.iter().find(|(key, _)| key == "request");
    assert_eq!(
        words.unwrap().1,
        format!("{ASKED}\n\n{ADDED_FOR_IT} level.")
    );
    write_spec(
        &again,
        "overview",
        &super::designer::spec("overview", "Overview and levels"),
    );
    finish(
        &h,
        &resumed,
        TaskStatus::Succeeded,
        &designed(&["overview"], &[]),
    );
    let (status, summary) = card(&mut h, &resumed);
    assert_eq!(status, TaskStatus::Succeeded, "{summary}");
    h.until("the panel lands", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(r)
                if r.id == resumed && r.disposition == TaskDisposition::Landed)
        })
    });
    wait_until("the route to be over", &mut || routes(&h) == json!({}));
    // No report, and no turn of the Project Agent's but the user's.
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 3);
    h.stop();
}

#[test]
fn a_second_panel_request_is_its_tasks_request_and_the_first_only_earlier_context() {
    const FILES: &str = "Make me a Files panel listing every file with its size";
    let files = calls(vec![call(
        "f",
        DISPATCH_SPECIALIST,
        json!({"specialist": PANEL_DESIGNER, "title": "Files on the overview panel",
               "task": "List the project's files on the overview panel."}),
    )]);
    let steps = vec![
        files,
        reply("I started the files panel."),
        dispatch(),
        reply("I started the level panel."),
    ];
    let rig = with_designer(Rig::new(steps)).with_lander();
    let mut rig = with_panel(rig, "overview", "Overview");
    rig.catalog.model_designer.graph = model_designer_stub();
    rig.store.inner.save_kind(&tileset()).unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, FILES);
    let built = h.task_started();
    h.turn_finished();
    let request = |h: &Harness, task: &TaskId| {
        let started = h.rig.backend.started_task(task);
        let found = started.context.iter().find(|(key, _)| key == "request");
        found.map(|(_, text)| text.clone()).unwrap()
    };
    assert_eq!(request(&h, &built), FILES);
    h.say(&conversation, ASKED);
    let second = h.task_started();
    // The level panel is what the second task is for; the files panel is
    // only what was said before it.
    let earlier = format!("{EARLIER_CONTEXT}\n\n{FILES}");
    let words = format!("{ASKED}\n\n{earlier}");
    assert_eq!(request(&h, &second), words);
    // When it needs a kind first, it resumes on the same request, the
    // kinds' line with the request, before the earlier words.
    plans_nothing(&h, &second, &["level"]);
    card(&mut h, &second);
    let designer = h.task_started();
    h.notice_message();
    finish(&h, &designer, TaskStatus::Succeeded, &level());
    let question = h.question();
    answer(&h, &conversation, &question, 0);
    let resumed = h.task_started();
    assert_eq!(
        request(&h, &resumed),
        format!("{ASKED}\n\n{ADDED_FOR_IT} level.\n\n{earlier}")
    );
    // The model designer is given the request alone.
    let asked = h.rig.backend.started_task(&designer);
    let told = asked.context.iter().find(|(key, _)| key == "request");
    assert!(!told.unwrap().1.contains(FILES), "{told:?}");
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
    assert!(!kinds(&h).iter().any(|(id, _)| id == "level"));
    assert_eq!(routes(&h), json!({}));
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
    assert_eq!(routes(&h), json!({}));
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
    assert_eq!(h.count(&|e| question_of(e).is_some()), 0);
    h.stop();
}

#[test]
fn kinds_other_than_the_missing_ones_are_never_asked_about() {
    let mut h = rig(vec![reply("I told them.")]).start();
    let (_, _, designer) = waiting(&mut h);
    // Not the level kind, even loosely (`levels` would be).
    let mut levels = level_kind();
    levels["id"] = json!("stage");
    finish(
        &h,
        &designer,
        TaskStatus::Succeeded,
        &approved(json!([levels])),
    );
    let report = reported(&mut h);
    assert!(
        report
            .contains("wasn't made: the model designer's kinds aren't the ones that were missing."),
        "{report}"
    );
    assert!(report.contains(
        "- The model designer designed the Level kind (stage), and none of them is the level \
         kind the panel needs."
    ));
    assert_eq!(h.count(&|e| question_of(e).is_some()), 0);
    h.stop();
}

#[test]
fn a_kind_the_model_designer_names_a_little_otherwise_goes_on_saying_so() {
    // The plan asked for `enemies` and `tileset`; the model designer, who
    // owns naming, made `enemy`, and the project keeps `tileset` already.
    let mut h = rig(Vec::new()).start();
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    plans_nothing(&h, &first, &["enemies"]);
    card(&mut h, &first);
    let designer = h.task_started();
    h.notice_message();
    let enemy = json!({"id": "enemy", "name": "Enemy", "description": "A foe.",
                       "fields": [{"name": "name", "type": "string"}]});
    finish(
        &h,
        &designer,
        TaskStatus::Succeeded,
        &approved(json!([enemy])),
    );
    let question = h.question();
    assert!(
        question.prompt.ends_with(
            "Named differently: the panel asked for the kind enemies, and the model designer \
             proposes it as enemy."
        ),
        "{}",
        question.prompt
    );
    answer(&h, &conversation, &question, 0);
    let resumed = h.task_started();
    let again = h.rig.backend.started_task(&resumed);
    let words = again.context.iter().find(|(key, _)| key == "request");
    assert!(
        words
            .unwrap()
            .1
            .ends_with(&format!("{ADDED_FOR_IT} enemy.")),
        "{words:?}"
    );
    h.stop();
}

#[test]
fn a_missing_kind_named_in_words_goes_on_by_its_id() {
    let mut h = rig(Vec::new()).start();
    // Live run B2's plan stage named the kind in words, word for word, as
    // it was kept before no_plan refused that.
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    plans_nothing(&h, &first, &["enemy (fields: name, hit points)"]);
    let (_, summary) = card(&mut h, &first);
    assert!(
        summary.contains(&format!("{NEEDS_KINDS} the enemy kind.")),
        "{summary}"
    );
    let designer = h.task_started();
    let shown = h.notice_message();
    assert!(shown.contains("the project has no enemy kind."), "{shown}");
    let request = h.rig.backend.started_task(&designer);
    assert_eq!(
        request.title,
        format!("Design the enemy kind for \"{TITLE}\"")
    );
    let enemy = json!({
        "id": "enemy", "name": "Enemy", "description": "A foe.",
        "fields": [{"name": "name", "type": "string"}, {"name": "hit_points", "type": "integer"}]
    });
    finish(
        &h,
        &designer,
        TaskStatus::Succeeded,
        &approved(json!([enemy])),
    );
    let question = h.question();
    assert!(
        question.prompt.contains("- Enemy (enemy)"),
        "{}",
        question.prompt
    );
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
    assert_eq!(routes(&h)[&first.0]["step"]["step"], "asked");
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
    assert_eq!(routes(&h), json!({}));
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
    assert_eq!(routes(&h), json!({}));
    h.stop();
}

#[test]
fn kinds_named_as_no_id_still_fail_the_panel_and_start_nothing() {
    let mut h = rig(Vec::new()).start();
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    plans_nothing(&h, &first, &["3d model"]);
    let (status, summary) = card(&mut h, &first);
    assert!(matches!(status, TaskStatus::Failed { .. }), "{status:?}");
    assert!(
        summary.contains(&format!("{NEEDS_KINDS} the \"3d model\" kind.")),
        "{summary}"
    );
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 1, "no model designer");
    h.stop();
}

#[test]
fn a_request_handed_on_says_nothing_of_the_hand_off_as_left_out() {
    // Live run B2's card said "the model-designer approval flow was not
    // started", false a moment later.
    let mut h = rig(Vec::new()).start();
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    let staged = StagedRun::new(&h.rig.project.root, &first.0);
    std::fs::create_dir_all(staged.dir()).unwrap();
    let said = json!({"missing_kinds": ["level"], "why": "Levels need a level kind."});
    std::fs::write(staged.dir().join("no_plan.json"), said.to_string()).unwrap();
    let summary = json!({"panels": [], "failed": [], "notes": "",
        "left_out": [{"what": "level kind", "why": "the model-designer approval flow was not started"}]});
    finish(&h, &first, TaskStatus::Succeeded, &summary.to_string());
    let (_, shown) = card(&mut h, &first);
    assert!(!shown.contains("approval flow"), "{shown}");
    h.task_started();
    h.stop();
}

#[test]
fn a_panel_task_that_fails_otherwise_starts_nothing() {
    let mut h = rig(vec![reply("The panel failed.")]).start();
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    let failed = TaskStatus::Failed {
        message: "the run broke".to_string(),
    };
    finish(&h, &first, failed, "");
    card(&mut h, &first);
    // Nothing runs for it on its own: the Project Agent is told it failed.
    let told = format!("{:?}", h.requests(3)[2].history);
    assert!(told.contains(crate::task_news::FAILED_LEAD), "{told}");
    assert_eq!(h.rig.backend.started().len(), 1);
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
    assert!(kinds(&h).iter().any(|(id, _)| id == "level"));
    h.stop();
}

#[test]
fn a_kind_the_project_got_meanwhile_is_never_replaced_and_the_request_goes_on() {
    let mut h = rig(Vec::new()).start();
    let (conversation, _, question) = asked(&mut h);
    // Added another way while the question waited.
    h.rig
        .store
        .inner
        .save_kind(&bare("level", "Our level"))
        .unwrap();
    answer(&h, &conversation, &question, 0);
    let resumed = h.task_started();
    assert_eq!(
        h.rig.backend.started_task(&resumed).title,
        format!("{TITLE}{RESUMED}")
    );
    assert!(kinds(&h).contains(&("level".to_string(), "Our level".to_string())));
    h.stop();
}

#[test]
fn kinds_taken_another_way_and_not_covering_the_request_stop_it() {
    let mut h = rig(vec![reply("I told them.")]).start();
    let world = json!({"id": "world", "name": "World"});
    let both = approved(json!([level_kind(), world]));
    let (conversation, _, question) = asked_for(&mut h, &["level", "world"], &both);
    h.rig
        .store
        .inner
        .save_kind(&bare("level", "Our level"))
        .unwrap();
    answer(&h, &conversation, &question, 0);
    let report = reported(&mut h);
    assert!(
        report.contains("wasn't made: the project's kinds changed since they were designed."),
        "{report}"
    );
    assert!(report.contains("keeps the level kind already, made another way"));
    assert!(kinds(&h).contains(&("level".to_string(), "Our level".to_string())));
    assert!(
        !kinds(&h).iter().any(|(id, _)| id == "world"),
        "nothing saved"
    );
    assert_eq!(h.rig.backend.started().len(), 2);
    h.stop();
}

#[test]
fn kinds_that_no_longer_check_beside_the_project_s_stop_the_request() {
    let mut h = rig(vec![reply("I told them.")]).start();
    let (conversation, _, question) = asked(&mut h);
    // The tile set the level links to is gone meanwhile.
    h.rig
        .store
        .inner
        .remove_kind(&KindId::new("tileset").unwrap())
        .unwrap();
    answer(&h, &conversation, &question, 0);
    let report = reported(&mut h);
    assert!(
        report.contains("no longer check beside the project's kinds"),
        "{report}"
    );
    assert!(!kinds(&h).iter().any(|(id, _)| id == "level"));
    h.stop();
}

#[test]
fn a_route_cut_short_by_a_restart_launches_nothing_and_is_reported() {
    let rig = rig(Vec::new());
    rig.store.inner.save_kind(&bare("level", "Level")).unwrap();
    let home = ConversationId("conv_cut".to_string());
    let route = |first: &str, step: RouteStep| Route {
        first: TaskId(first.to_string()),
        conversation: home.clone(),
        args: crate::setup_flow::setup_args(PANEL_DESIGNER, TITLE, TASK.to_string()),
        request: ASKED.to_string(),
        earlier: String::new(),
        missing: vec!["level".to_string()],
        tried: Vec::new(),
        step,
    };
    let kind = |id: &str, name: &str| -> polywright_backend::tools::ProposedKind {
        serde_json::from_value(json!({"id": id, "name": name})).unwrap()
    };
    let routes_kept = Routes::new(&rig.project.root);
    let saved = RouteStep::Accepted {
        kinds: vec![kind("level", "Level")],
    };
    let unsaved = RouteStep::Accepted {
        kinds: vec![kind("world", "World")],
    };
    routes_kept.put(route("p1", saved));
    routes_kept.put(route("p2", unsaved));
    routes_kept.put(route("p3", RouteStep::Designing { task: None }));
    routes_kept.put(route("p4", RouteStep::Resumed { task: None }));
    // One whose step is a task that is under way is left to it.
    let running = RouteStep::Designing {
        task: Some(TaskId("m5".to_string())),
    };
    routes_kept.put(route("p5", running));
    let asked = RouteStep::Asked {
        question: QuestionId("q6".to_string()),
        kinds: Vec::new(),
    };
    routes_kept.put(route("p6", asked));
    drop(routes_kept);
    let mut h = rig.start();
    h.open();
    h.sync();
    assert!(h.rig.backend.started().is_empty(), "nothing launched");
    let saved = h.rig.store.inner.load_transcript(&home).unwrap();
    let reports: Vec<String> = saved
        .iter()
        .filter_map(|kept| match kept {
            TranscriptRecord::Message { message } => match &message.content {
                MessageContent::Notice { text, .. } => Some(text.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(reports.len(), 4, "{reports:#?}");
    let said = |what: &str| reports.iter().any(|text| text.contains(what));
    assert!(said("- You added the Level kind, and they were saved."));
    assert!(said("- You added the World kind; they weren't saved."));
    assert!(said(
        "wasn't made: PolyWright closed before the panel designer ran again."
    ));
    assert!(said(
        "wasn't made: PolyWright closed while the model designer was starting."
    ));
    assert!(said(
        "wasn't made: PolyWright closed while the panel designer was starting again."
    ));
    let left = routes(&h);
    let left: Vec<&String> = left.as_object().unwrap().keys().collect();
    assert_eq!(left, ["p5", "p6"]);
    h.stop();
}

#[test]
fn a_launch_under_way_never_holds_up_the_answers() {
    let mut h = rig(Vec::new()).start();
    let conversation = h.open();
    h.say(&conversation, ASKED);
    let first = h.task_started();
    // The model designer's launch waits on the backend's probe.
    h.rig.backend.fail.set("gate_probe");
    plans_nothing(&h, &first, &["level"]);
    card(&mut h, &first);
    wait_until("the route to be kept before it starts", &mut || {
        routes(&h)[&first.0]["step"] == json!({"step": "designing", "task": null})
    });
    // An answer is taken up meanwhile.
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: QuestionId("q-elsewhere".to_string()),
        answer: Answer::Option(0),
    });
    h.next("the answer refused", &|e| {
        matches!(e, Event::Refused { .. })
    });
    h.rig.backend.fail.clear("gate_probe");
    h.rig.backend.probes.add_permits(16);
    let designer = h.task_started();
    wait_until("its task to be kept", &mut || {
        routes(&h)[&first.0]["step"]["task"] == designer.0.as_str()
    });
    h.stop();
}

#[test]
fn after_a_report_only_the_user_s_next_message_can_start_another_route() {
    let mut h = rig(vec![
        // Taking the report up, the Project Agent dispatches the panel
        // again on its own.
        dispatch(),
        reply("I tried again."),
        // That one fails with no route to start: the Project Agent hears.
        reply("The panel still needs a level kind."),
        // The user asks again.
        dispatch(),
        reply("Started it."),
    ])
    .start();
    let (conversation, _, question) = asked(&mut h);
    answer(&h, &conversation, &question, 1);
    reported(&mut h);
    let again = h.task_started();
    plans_nothing(&h, &again, &["level"]);
    card(&mut h, &again);
    h.message("the Project Agent's words on it", &|c| {
        *c == MessageContent::Text {
            text: "The panel still needs a level kind.".to_string(),
        }
    });
    assert_eq!(h.rig.backend.started().len(), 3, "no model designer");
    h.say(&conversation, "Yes, add a level kind and try again.");
    let asked_again = h.task_started();
    plans_nothing(&h, &asked_again, &["level"]);
    card(&mut h, &asked_again);
    let designer = h.task_started();
    let request = h.rig.backend.started_task(&designer);
    assert_eq!(request.instructions, ADD_KINDS_TASK);
    h.stop();
}
