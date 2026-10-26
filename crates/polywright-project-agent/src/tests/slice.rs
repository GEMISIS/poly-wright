//! Setting a project up slice first, end to end with the fake backend: a
//! new game plans a slice, asks to spend on it, builds it in pieces, works
//! out its jobs, plans its panels from them and reviews what they cover;
//! a project that already exists starts at its jobs, and what its panels
//! leave uncovered goes back to the planner once, then is reported.

use polywright_backend::TaskRequest;
use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_core::conversation::{Answer, CreatorMode, MessageContent, NoticeTone};
use polywright_core::item::ItemKey;
use polywright_core::jobs::Need;
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::TaskStatus;
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Command, ConversationId, Event, TaskId};
use serde_json::{Value, json};

use super::creator::{accept_proposal, creator_rig, finished, project_agent_opened, start_creator};
use super::designer::{answer, finish, running_in, with_designer};
use super::support::*;
use crate::gaps::{GAP_TASK, GAPS_BACK, NO_GAPS, NO_NEW_PANELS};
use crate::panels::PANEL_DESIGNER;
use crate::slice::{APPROVE_PROMPT, FROM_JOBS, JOBS_TASK_TEXT, SLICE_TASK, WAITING_APPROVAL};
use crate::slice_build::CODE_TASK;
use polywright_core::panel::{self, PanelStorage};
use polywright_testkit::wait_until;

/// A small game: one kind of its own, no agents, nothing to scaffold.
pub(crate) fn game(autonomy: &str) -> Value {
    json!({
        "name": "Slimes",
        "description": "A tiny platformer.",
        "kind": "2D platformer game",
        "tools": ["javascript"],
        "rationale": "The user wants a game.",
        "autonomy": autonomy,
        "starting_setup": "",
        "kinds": [{"id": "enemy", "name": "Enemy",
                   "fields": [{"name": "hp", "type": "integer", "default": "3",
                               "minimum": 1.0, "maximum": 10.0}],
                   "parts": [{"name": "sprite", "accepts": "image/png"}],
                   "folder": "enemies"}]
    })
}

/// The slice the planner hands back: one enemy, its sprite by an agent the
/// project doesn't have, one piece of code, wiring and a check.
pub(crate) fn slice() -> String {
    json!({
        "summary": "One level with a slime.",
        "items": [{"kind": "enemy", "item": "slime", "fields": {"hp": 3}}],
        "media": [{"item": "enemy/slime", "slot": "sprite", "agent": "ghost-artist",
                   "what": "A green slime.", "units": 3}],
        "code": [{"what": "The level and its spawn point.", "files": ["src/level.js"]}],
        "wire": "Load the slime's sprite in the level.",
        "checks": ["node src/level.js"],
        "notes": ""
    })
    .to_string()
}

/// The jobs the deriver hands back.
pub(crate) fn jobs() -> String {
    json!({
        "jobs": [
            {"id": "tune-enemy", "title": "Tune an enemy", "what": "Change its hp.",
             "frequency": "per_item", "need": "panel", "kinds": ["enemy"]},
            {"id": "make-music", "title": "Make music", "frequency": "occasional",
             "need": "agent"}
        ],
        "notes": ""
    })
    .to_string()
}

/// A plan of one panel, `id`, covering `jobs`.
fn plan_of(id: &str, jobs: &[&str]) -> String {
    json!({"panels": [{"id": id, "title": id, "brief": "b", "jobs": jobs}], "notes": ""})
        .to_string()
}

/// A panel document `id` that edits `edits`.
fn editing(edits: &[&str]) -> Value {
    json!({"pipeui": 1, "ui": {"kind": "text", "text": "x"}, "edits": edits})
}

/// The context `name` a task was started with.
fn context(request: &TaskRequest, name: &str) -> String {
    request
        .context
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, text)| text.clone())
        .unwrap_or_else(|| panic!("no {name}"))
}

/// The started request of `task`.
fn started(h: &Harness, task: &TaskId) -> TaskRequest {
    h.rig.backend.started_task(task)
}

/// The latest news of `step` among `events`.
fn latest(events: &[Event], step: CreationStep) -> Option<CreationProgress> {
    events.iter().rev().find_map(|event| match event {
        Event::CreationProgress(progress) if progress.step == step => Some(progress.clone()),
        _ => None,
    })
}

/// Wait until `step` reports `state`.
fn reached(h: &mut Harness, step: CreationStep, state: StepState) -> CreationProgress {
    let want = state.clone();
    h.until("the step", &|seen| {
        latest(seen, step).is_some_and(|progress| progress.state == want)
    });
    latest(&h.all(), step).unwrap()
}

/// Plan and build the panels of a designer task with `plan`, its builder
/// answering with the panel `id` editing `edits`.
fn design(h: &mut Harness, plan: &str, id: &str, edits: &[&str]) {
    let task = h.task_started();
    assert_eq!(started(h, &task).specialist, PANEL_DESIGNER);
    finish(h, &task, TaskStatus::Succeeded, plan);
    build(h, &task, id, edits);
}

/// Build the planned panels of designer task `task`: its builder answers
/// with the panel `id` editing `edits`, which lands.
fn build(h: &mut Harness, task: &TaskId, id: &str, edits: &[&str]) {
    let task = task.clone();
    wait_until("the designer's builder run to start", &mut || {
        h.rig
            .backend
            .started()
            .iter()
            .filter(|request| request.task == task)
            .count()
            >= 2
    });
    h.rig
        .backend
        .inner
        .set_worker_outputs(Ok(vec![answer(id, id, editing(edits), false)]));
    running_in(h, &task, &format!("run_{id}"), "build");
    let path = panel::panel_path(&h.rig.project.root, PanelStorage::Committed, id);
    wait_until("the panel to land", &mut || path.exists());
    finish(
        h,
        &task,
        TaskStatus::Succeeded,
        r#"{"panels": [], "failed": []}"#,
    );
}

/// A new game, accepted under `autonomy`, until the slice planner starts:
/// the harness, the Project Agent's conversation and the planner's task.
fn planning(autonomy: &str) -> (Harness, ConversationId, TaskId) {
    let mut rig = with_designer(creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        game(autonomy),
    )])]))
    .with_lander();
    let designer = rig.catalog.specialists.pop().unwrap();
    rig.catalog = slice_catalog();
    rig.catalog.specialists.push(designer);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A platformer");
    accept_proposal(&mut h, &creator);
    let (home, _) = project_agent_opened(&mut h);
    let task = h.task_started();
    (h, home, task)
}

#[test]
fn a_new_game_builds_a_cheap_slice_then_plans_its_panels_from_the_jobs_it_shows() {
    let (mut h, home, planner) = planning("guide_me");
    let all = h.all();
    // The steps it adds are shown from the start.
    for step in [CreationStep::ApproveSlice, CreationStep::GapReview] {
        assert_eq!(latest(&all, step).unwrap().state, StepState::Pending);
    }
    let request = started(&h, &planner);
    assert_eq!(request.specialist, "slice-planner");
    assert!(request.instructions.starts_with(SLICE_TASK));
    assert!(
        request
            .instructions
            .contains("For game work, a slice is one playable level")
    );
    assert!(context(&request, "kinds").contains("enemy"));
    assert!(context(&request, "request").contains("Name: Slimes"));
    finish(&h, &planner, TaskStatus::Succeeded, &slice());

    // Guide me: the slice's spending is asked about, with its plan and cost.
    let question = h.question();
    assert!(
        question.prompt.starts_with(APPROVE_PROMPT),
        "{}",
        question.prompt
    );
    for part in [
        "One level with a slime.",
        "Items: enemy/slime.",
        "- enemy/slime (ghost-artist): A green slime.",
        "- Code: The level and its spawn point.",
        "Estimated cost: about $",
    ] {
        assert!(
            question.prompt.contains(part),
            "{part}\n{}",
            question.prompt
        );
    }
    let waiting = reached(&mut h, CreationStep::ApproveSlice, StepState::Running);
    assert_eq!(waiting.detail.as_deref(), Some(WAITING_APPROVAL));
    let done = reached(&mut h, CreationStep::SlicePlan, StepState::Done);
    assert_eq!(
        done.detail.as_deref(),
        Some("1 items, 1 media, 1 code pieces")
    );
    h.send(Command::AnswerQuestion {
        conversation: home.clone(),
        question: question.id,
        answer: Answer::Option(0),
    });

    // The items are saved at once; all of the code starts as one task, with
    // its wiring and the smoke commands; the media's agent isn't there,
    // which is said, and the rest go on.
    let code = h.task_started();
    let coder = started(&h, &code);
    assert_eq!(coder.specialist, "coder");
    assert!(coder.instructions.starts_with(CODE_TASK));
    for part in [
        "Goal 1: The level and its spawn point.\nThe files it makes: src/level.js.",
        "Then wire them together: Load the slime's sprite in the level.",
        "- enemy/slime (sprite): A green slime.",
    ] {
        assert!(coder.instructions.contains(part), "{}", coder.instructions);
    }
    assert!(coder.instructions.ends_with("node src/level.js"));
    assert_eq!(
        coder.acceptance,
        [
            "Goal 1 is done: The level and its spawn point. (in src/level.js)",
            "The goals are wired together: Load the slime's sprite in the level.",
            "This runs and passes: node src/level.js",
        ]
    );
    let slime = ItemKey::parse("enemy/slime").unwrap();
    assert!(h.rig.store.inner.load_item(&slime).unwrap().is_some());
    finish(
        &h,
        &code,
        TaskStatus::Failed {
            message: "it crashed".to_string(),
        },
        "",
    );
    let built = reached(&mut h, CreationStep::SliceBuild, StepState::Done);
    assert_eq!(built.detail.as_deref(), Some("3 pieces, 2 didn't finish"));

    // The jobs are worked out from what the slice made, and kept.
    let deriver = h.task_started();
    let deriving = started(&h, &deriver);
    assert_eq!(deriving.specialist, "job-deriver");
    assert_eq!(deriving.instructions, JOBS_TASK_TEXT);
    let built = context(&deriving, "slice");
    assert!(built.starts_with("One level with a slime."), "{built}");
    assert!(
        built.contains("- slice_code: failed: it crashed"),
        "{built}"
    );
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    let derived = reached(&mut h, CreationStep::Jobs, StepState::Done);
    assert_eq!(derived.detail.as_deref(), Some("2 jobs, 1 need panels"));
    let kept = h.rig.store.inner.load_jobs().unwrap().unwrap();
    assert_eq!(kept.jobs[1].need, Need::Agent);
    assert_eq!(kept.seen.kinds, ["enemy"]);

    // The panels are planned from the jobs and the real items.
    let designer = h.task_started();
    let planned = started(&h, &designer);
    assert!(context(&planned, "request").ends_with(FROM_JOBS));
    let given = context(&planned, "jobs");
    assert!(
        given.contains("- tune-enemy (per item, needs a panel): Tune an enemy."),
        "{given}"
    );
    assert!(given.contains("Real items:\n- enemy/slime"), "{given}");
    finish(
        &h,
        &designer,
        TaskStatus::Succeeded,
        &plan_of("enemies", &["tune-enemy"]),
    );
    build(&mut h, &designer, "enemies", &["enemy"]);

    // Everything has a place: setting up is over.
    let review = reached(&mut h, CreationStep::GapReview, StepState::Done);
    assert_eq!(review.detail.as_deref(), Some(NO_GAPS));
    assert_eq!(finished(&mut h), home);
    let covers = h.rig.store.inner.load_jobs().unwrap().unwrap().covers;
    assert_eq!(covers["enemies"], ["tune-enemy"]);
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert!(record.finished && record.approved);
    h.stop();
}

#[test]
fn autonomous_builds_the_slice_at_once_and_says_what_it_costs() {
    let (mut h, _home, planner) = planning("autonomous");
    finish(&h, &planner, TaskStatus::Succeeded, &slice());
    let notice = h.message("the report", &|content| {
        matches!(content, MessageContent::Notice { text, .. } if text.starts_with("Building"))
    });
    let MessageContent::Notice { text, tone } = notice.content else {
        unreachable!()
    };
    assert_eq!(tone, NoticeTone::Success);
    assert!(text.contains("Estimated cost: about $"), "{text}");
    let approved = reached(&mut h, CreationStep::ApproveSlice, StepState::Done);
    assert_eq!(
        approved.detail.as_deref(),
        Some(crate::slice::AUTO_APPROVED)
    );
    let code = h.task_started();
    let media = started(&h, &code);
    assert_eq!(media.specialist, "coder", "the media piece could not start");
    h.stop();
}

#[test]
fn the_user_can_skip_the_slice_or_have_it_planned_again() {
    let (mut h, home, planner) = planning("balanced");
    finish(&h, &planner, TaskStatus::Succeeded, &slice());
    let question = h.question();
    // Their own words plan it again, with what they said.
    h.send(Command::AnswerQuestion {
        conversation: home.clone(),
        question: question.id,
        answer: Answer::Text("No music, please.".to_string()),
    });
    let again = h.task_started();
    let request = started(&h, &again);
    assert_eq!(request.specialist, "slice-planner");
    assert!(
        context(&request, "request").ends_with(
            "What the user asked to change about the last slice plan: No music, please."
        )
    );
    finish(&h, &again, TaskStatus::Succeeded, &slice());
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation: home,
        question: question.id,
        answer: Answer::Option(1),
    });
    reached(&mut h, CreationStep::SliceBuild, StepState::Skipped);
    let deriver = h.task_started();
    let deriving = started(&h, &deriver);
    assert_eq!(deriving.specialist, "job-deriver");
    assert_eq!(context(&deriving, "slice"), "", "no slice was built");
    // No jobs came back: the panels are planned from the design.
    finish(&h, &deriver, TaskStatus::Succeeded, "not jobs");
    let failed = reached(
        &mut h,
        CreationStep::Jobs,
        StepState::Failed(crate::slice::NO_JOBS.to_string()),
    );
    assert_eq!(failed.detail.as_deref(), Some("succeeded"));
    let designer = h.task_started();
    let planned = started(&h, &designer);
    assert_eq!(planned.specialist, PANEL_DESIGNER);
    assert!(!planned.context.iter().any(|(name, _)| name == "jobs"));
    h.stop();
}

#[test]
fn a_slice_that_never_comes_back_leaves_the_jobs_to_the_design() {
    let (mut h, _home, planner) = planning("guide_me");
    finish(
        &h,
        &planner,
        TaskStatus::Failed {
            message: "no".to_string(),
        },
        "",
    );
    let failed = reached(
        &mut h,
        CreationStep::SlicePlan,
        StepState::Failed(crate::slice::NO_SLICE.to_string()),
    );
    assert_eq!(failed.detail.as_deref(), Some("failed: no"));
    reached(&mut h, CreationStep::SliceBuild, StepState::Skipped);
    let deriver = h.task_started();
    assert_eq!(started(&h, &deriver).specialist, "job-deriver");
    h.stop();
}

/// An existing project with a kind of its own, accepted, until its job
/// deriver starts.
fn existing() -> (Harness, ConversationId, TaskId) {
    let mut proposal = game("guide_me");
    proposal["kinds"][0]["discover"] = json!("enemies/*");
    let mut rig = with_designer(creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        proposal,
    )])]))
    .with_lander();
    let designer = rig.catalog.specialists.pop().unwrap();
    rig.catalog = slice_catalog();
    rig.catalog.specialists.push(designer);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::ExistingProject);
    accept_proposal(&mut h, &creator);
    let (home, _) = project_agent_opened(&mut h);
    let task = h.task_started();
    (h, home, task)
}

#[test]
fn an_existing_project_is_its_own_slice_and_its_gaps_go_back_to_the_planner_once() {
    let (mut h, home, deriver) = existing();
    let all = h.all();
    assert_eq!(
        latest(&all, CreationStep::SlicePlan),
        None,
        "no slice is shown"
    );
    assert_eq!(
        latest(&all, CreationStep::Jobs).unwrap().state,
        StepState::Running
    );
    assert_eq!(started(&h, &deriver).specialist, "job-deriver");
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    // The planner's panel edits nothing and covers no job.
    design(&mut h, &plan_of("notes", &[]), "notes", &[]);
    let review = reached(&mut h, CreationStep::GapReview, StepState::Running);
    assert_eq!(
        review.detail.as_deref(),
        Some("Sending 1 gap back to the panel planner")
    );
    let again = h.task_started();
    let request = started(&h, &again);
    let asked = context(&request, "request");
    assert!(asked.contains(GAPS_BACK), "{asked}");
    // Only the job no panel was planned for goes back; the rest is
    // reported.
    assert!(
        !asked.contains("- The kind enemy is edited in no panel."),
        "{asked}"
    );
    assert!(
        asked.contains("- The job tune-enemy needs a panel and has none."),
        "{asked}"
    );
    // Only new panels are asked for, with the panel there is read-only.
    assert_eq!(request.instructions, GAP_TASK);
    assert!(
        context(&request, "scope").contains("read-only context: don't change their files: notes."),
        "{}",
        context(&request, "scope")
    );
    // The planner plans the panel there is again, and a new one: only the
    // new one is built. Still nothing covers the gaps: they are reported,
    // once.
    let both = json!({"panels": [
        {"id": "notes", "title": "notes", "brief": "b", "jobs": []},
        {"id": "more-notes", "title": "more-notes", "brief": "b", "jobs": []}
    ], "notes": ""});
    finish(&h, &again, TaskStatus::Succeeded, &both.to_string());
    build(&mut h, &again, "more-notes", &[]);
    let builder = h
        .rig
        .backend
        .started()
        .into_iter()
        .rfind(|request| request.task == again)
        .unwrap();
    let briefs = context(&builder, "briefs");
    assert!(briefs.contains("more-notes"), "{briefs}");
    assert!(!briefs.contains("\"notes\""), "{briefs}");
    let left = reached(&mut h, CreationStep::GapReview, StepState::Done);
    assert_eq!(left.detail.as_deref(), Some("2 gaps left"));
    let notice = h.message("the gaps", &|content| {
        matches!(content, MessageContent::Notice { text, .. } if text.contains("uncovered"))
    });
    let MessageContent::Notice { text, .. } = notice.content else {
        unreachable!()
    };
    assert!(
        text.contains("- The kind enemy is edited in no panel."),
        "{text}"
    );
    assert_eq!(finished(&mut h), home);
    h.stop();
}

#[test]
fn a_planned_panel_that_was_not_added_is_reported_never_planned_again() {
    let (mut h, home, deriver) = existing();
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    // Two panels are planned, one for the job; only the other is built.
    let plan = json!({"panels": [
        {"id": "notes", "title": "notes", "brief": "b", "jobs": []},
        {"id": "enemies", "title": "enemies", "brief": "b", "jobs": ["tune-enemy"]}
    ], "notes": ""});
    let designer = h.task_started();
    assert_eq!(started(&h, &designer).specialist, PANEL_DESIGNER);
    finish(&h, &designer, TaskStatus::Succeeded, &plan.to_string());
    build(&mut h, &designer, "notes", &[]);
    // No job is left that no panel was planned for: no gap round.
    let left = reached(&mut h, CreationStep::GapReview, StepState::Done);
    assert_eq!(left.detail.as_deref(), Some("2 gaps left"));
    let notice = h.message("the gaps", &|content| {
        matches!(content, MessageContent::Notice { text, .. } if text.contains("uncovered"))
    });
    let MessageContent::Notice { text, .. } = notice.content else {
        unreachable!()
    };
    assert!(
        text.contains(
            "- The job tune-enemy has no panel: enemies was planned for it, but not added."
        ),
        "{text}"
    );
    let designers: std::collections::BTreeSet<TaskId> = h
        .rig
        .backend
        .started()
        .into_iter()
        .filter(|request| request.specialist == PANEL_DESIGNER)
        .map(|request| request.task)
        .collect();
    assert_eq!(designers.len(), 1, "only the starting panels' designer ran");
    assert_eq!(finished(&mut h), home);
    h.stop();
}

#[test]
fn a_gap_round_that_plans_no_new_panel_builds_nothing_and_the_review_finishes() {
    let (mut h, home, deriver) = existing();
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    design(&mut h, &plan_of("notes", &[]), "notes", &[]);
    reached(&mut h, CreationStep::GapReview, StepState::Running);
    let again = h.task_started();
    // It plans only the panel there is again: no builder starts.
    finish(&h, &again, TaskStatus::Succeeded, &plan_of("notes", &[]));
    let left = reached(&mut h, CreationStep::GapReview, StepState::Done);
    assert_eq!(left.detail.as_deref(), Some("2 gaps left"));
    let panels = latest(&h.all(), CreationStep::Panels).unwrap();
    assert_eq!(panels.state, StepState::Done);
    assert_eq!(panels.detail.as_deref(), Some(NO_NEW_PANELS));
    let runs = h
        .rig
        .backend
        .started()
        .iter()
        .filter(|request| request.task == again)
        .count();
    assert_eq!(runs, 1, "only its planner ran");
    assert_eq!(finished(&mut h), home);
    h.stop();
}

#[test]
fn the_slice_s_media_is_made_cheaply_by_the_project_s_own_agent() {
    let (mut h, home, planner) = planning("autonomous");
    let artist = super::routing::mine("artist", Vec::new(), false);
    h.rig.store.inner.save_specialist(&artist).unwrap();
    let mut plan: Value = serde_json::from_str(&slice()).unwrap();
    plan["media"][0]["agent"] = json!("artist");
    plan["code"] = json!([]);
    plan["wire"] = json!("");
    plan["checks"] = json!([]);
    finish(&h, &planner, TaskStatus::Succeeded, &plan.to_string());
    let media = h.task_started();
    let request = started(&h, &media);
    assert_eq!(request.specialist, "artist");
    assert_eq!(request.constraints, [crate::slice_build::CHEAP]);
    assert!(request.instructions.starts_with("A green slime."));
    assert!(
        request
            .instructions
            .ends_with("It fills the item's sprite part.")
    );
    finish(&h, &media, TaskStatus::Succeeded, "Drew it.");
    let deriver = h.task_started();
    assert_eq!(started(&h, &deriver).specialist, "job-deriver");
    let _ = home;
    h.stop();
}

/// A project already set up, whose jobs were worked out when it had no
/// kinds or agents, with the panel designer and a coder to dispatch: the
/// harness and its conversation, once a coder task has ended.
fn grown(answer: usize) -> (Harness, ConversationId) {
    let rig = Rig::new(vec![
        calls(vec![call(
            "d",
            polywright_backend::tools::DISPATCH_SPECIALIST,
            dispatch_args("coder"),
        )]),
        reply("Started it."),
    ])
    .with_lander();
    let mut rig = with_designer(rig);
    let designer = rig.catalog.specialists.pop().unwrap();
    rig.catalog = slice_catalog();
    rig.catalog.specialists.push(designer);
    let jobs = polywright_core::jobs::Jobs::default();
    rig.store.inner.save_jobs(&jobs).unwrap();
    let sfx = super::routing::mine("sfx", Vec::new(), false);
    rig.store.inner.save_specialist(&sfx).unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Fix the jump");
    let task = h.task_started();
    finish(&h, &task, TaskStatus::Succeeded, "Fixed.");
    let question = h.question();
    assert!(
        question.prompt.contains("the project gained the agent sfx"),
        "{}",
        question.prompt
    );
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id,
        answer: Answer::Option(answer),
    });
    (h, conversation)
}

#[test]
fn an_agent_added_later_is_offered_a_panel_update_through_the_jobs() {
    let (mut h, conversation) = grown(0);
    let deriver = h.task_started();
    assert_eq!(started(&h, &deriver).specialist, "job-deriver");
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    let designer = h.task_started();
    let request = started(&h, &designer);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    assert!(
        request.instructions.contains("planned: the agent sfx."),
        "{}",
        request.instructions
    );
    assert!(context(&request, "jobs").contains("tune-enemy"));
    let kept = h.rig.store.inner.load_jobs().unwrap().unwrap();
    assert_eq!(kept.offered.agents, ["sfx"], "never offered again");
    // What its panels leave uncovered is said.
    finish(
        &h,
        &designer,
        TaskStatus::Succeeded,
        &plan_of("sounds", &[]),
    );
    build(&mut h, &designer, "sounds", &[]);
    let notice = h.message("the gaps", &|content| {
        matches!(content, MessageContent::Notice { text, .. } if text.contains("uncovered"))
    });
    let MessageContent::Notice { text, .. } = notice.content else {
        unreachable!()
    };
    assert!(
        text.contains("- The job tune-enemy needs a panel and has none."),
        "{text}"
    );
    let _ = conversation;
    h.stop();
}

#[test]
fn a_panel_update_declined_is_not_offered_again() {
    let (h, conversation) = grown(1);
    let rig = &h.rig;
    wait_until("the offer to be kept", &mut || {
        rig.store
            .inner
            .load_jobs()
            .unwrap()
            .is_some_and(|jobs| jobs.offered.agents == ["sfx"])
    });
    let _ = conversation;
    assert_eq!(h.rig.backend.started().len(), 1, "only the coder ran");
    h.stop();
}
