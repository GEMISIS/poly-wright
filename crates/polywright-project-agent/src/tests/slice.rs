//! Setting a project up slice first, end to end with the fake backend: a
//! new game plans a slice, asks to spend on it, builds it in pieces, works
//! out its jobs, plans its panels from them and reviews what they cover;
//! a project that already exists starts at its jobs, and what its panels
//! leave uncovered goes back to the designer once, then is reported.

use chrono::{DateTime, Utc};
use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_backend::{TaskEvent, TaskRequest};
use polywright_core::conversation::{Answer, CreatorMode, MessageContent, NoticeTone};
use polywright_core::item::ItemKey;
use polywright_core::jobs::Need;
use polywright_core::settings::UserSettings;
use polywright_core::store::{ItemStore, StateStore, TranscriptRecord};
use polywright_core::task::{RunOutput, TaskResult, TaskStatus};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Command, ConversationId, Event, TaskId};
use serde_json::{Value, json};

use super::creator::{accept_proposal, creator_rig, finished, project_agent_opened, start_creator};
use super::designer::{finish, running_in, with_designer};
use super::kinds::with_story;
use super::support::*;
use crate::gaps::{GAP_TASK, GAPS_BACK, NO_GAPS, NO_NEW_PANELS};
use crate::panels::PANEL_DESIGNER;
use crate::slice::{APPROVE_PROMPT, FROM_JOBS, JOBS_TASK_TEXT, SLICE_TASK, WAITING_APPROVAL};
use crate::slice_build::CODE_TASK;
use polywright_context::testing::Seed;
use polywright_core::panel::{self, PanelStorage};
use polywright_testkit::wait_until;

/// [`game`], with a track kind whose music holds to `audio@1` at 60 s,
/// as live run 16's level music did.
fn game_with_music(autonomy: &str) -> Value {
    game_with_music_of(autonomy, 60)
}

/// [`game_with_music`], its music holding to `seconds`.
fn game_with_music_of(autonomy: &str, seconds: u32) -> Value {
    let mut game = game(autonomy);
    game["kinds"].as_array_mut().unwrap().push(json!({
        "id": "track", "name": "Track", "description": "A level's theme music.",
        "parts": [{"name": "music", "accepts": "audio/*", "contract": "audio@1",
                   "spec": {"seconds": seconds, "loop": true}}],
        "folder": "music"
    }));
    game
}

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
                   "parts": [{"name": "sprite", "accepts": "image/png", "contract": "image@1", "spec": {"width": 64, "height": 64}}],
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
                   "what": "A green slime."}],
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

/// The designer's answer: each of `panels` written, with the jobs it
/// covers.
fn designed(panels: &[(&str, &[&str])]) -> String {
    let panels: Vec<Value> = panels
        .iter()
        .map(|(id, jobs)| json!({"id": id, "title": id, "jobs": jobs}))
        .collect();
    json!({"panels": panels, "failed": [], "notes": ""}).to_string()
}

/// The spec of a panel `id` that edits the kind `edits`, and shows its
/// sprite, or none (a table
/// of the tasks).
fn editing(id: &str, edits: Option<&str>) -> String {
    match edits {
        Some(kind) => format!(
            "panel_id: {id}\ntitle: {id}\nlayout: {{ template: editor, main: main, side: picture \
             }}\nselections:\n  picked: {{ kind: {kind}, default: first }}\ncomponents:\n  - \
             slot: main\n    component: view.field_grid\n    bind: {{ item: $picked }}\n    \
             controllers: [ctl.field_edit]\n  - slot: picture\n    component: \
             view.image_canvas\n    bind: {{ item: $picked, asset: sprite }}\n"
        ),
        None => super::designer::spec(id, id),
    }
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

/// Have the designer task `task` write each of `written` (its id and the
/// kind it edits) in its copy, then end saying `answer`; wait for each to
/// land.
fn design(h: &mut Harness, task: &TaskId, written: &[(&str, Option<&str>)], answer: &str) {
    let request = started(h, task);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    running_in(h, task, "run_design", "plan");
    for (id, edits) in written {
        super::designer::write_spec(&request, id, &editing(id, *edits));
    }
    finish(h, task, TaskStatus::Succeeded, answer);
    for (id, _) in written {
        let path = panel::panel_path(&h.rig.project.root, PanelStorage::Committed, id);
        wait_until("the panel to land", &mut || path.exists());
    }
}

/// A new game, accepted under `autonomy`, until the slice planner starts:
/// the harness, the Project Agent's conversation and the planner's task.
fn planning(autonomy: &str) -> (Harness, ConversationId, TaskId) {
    planning_game(game(autonomy))
}

/// [`planning`] for the proposal `game`.
fn planning_game(game: Value) -> (Harness, ConversationId, TaskId) {
    planning_game_with(game, UserSettings::default())
}

/// [`planning_game`] on a machine whose settings are `settings`.
fn planning_game_with(game: Value, settings: UserSettings) -> (Harness, ConversationId, TaskId) {
    let mut rig = with_designer(creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        game,
    )])]))
    .settings(settings)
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

    // The items are saved at once; the media's agent isn't there, which is
    // said, and the rest go on: all of the code starts as one task, once
    // the media is over, with its wiring, the smoke commands, what the
    // media didn't make and the items' values.
    let code = h.task_started();
    let coder = started(&h, &code);
    assert_eq!(coder.specialist, "coder");
    assert!(coder.instructions.starts_with(CODE_TASK));
    for part in [
        "Goal 1: The level and its spawn point.\nThe files it makes: src/level.js.",
        "Then wire them together: Load the slime's sprite in the level.",
        &format!(
            "{}\n- enemy/slime's sprite: couldn't start: there is no agent \"ghost-artist\"",
            crate::slice_landed::MISSING
        ),
        &format!(
            "{}\n- enemy/slime (values file: data/enemy/slime.json): hp = 3",
            crate::slice_landed::VALUES
        ),
    ] {
        assert!(coder.instructions.contains(part), "{}", coder.instructions);
    }
    assert!(coder.instructions.ends_with("node src/level.js"));
    assert_eq!(
        coder.acceptance,
        [
            "Goal 1 is done: The level and its spawn point. (in src/level.js)",
            "The goals are wired together: Load the slime's sprite in the level.",
            crate::slice_build::READS_VALUES,
            crate::slice_build::KEEPS_DOCS,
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
    // The slime's sprite, which its missing agent never made, is drawn
    // since: a part with no file would be a gap.
    let mut drawn = h.rig.store.inner.load_item(&slime).unwrap().unwrap();
    let sprite = "art/slime.png";
    drawn
        .parts
        .push(super::kinds::part("sprite", sprite, "image/png", &png()));
    h.rig.store.inner.save_item(&drawn).unwrap();
    design(
        &mut h,
        &designer,
        &[("enemies", Some("enemy"))],
        &designed(&[("enemies", &["tune-enemy"])]),
    );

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
    // The designer's panel edits nothing and covers no job.
    let designer = h.task_started();
    design(
        &mut h,
        &designer,
        &[("notes", None)],
        &designed(&[("notes", &[])]),
    );
    let review = reached(&mut h, CreationStep::GapReview, StepState::Running);
    assert_eq!(
        review.detail.as_deref(),
        Some("Sending 1 gap back to the panel designer")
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
    // Its desk lets it write new panels only, never the one there is.
    let desk = polywright_context::stage::StagedRun::new(&h.rig.project.root, &again.0)
        .desk()
        .unwrap()
        .unwrap();
    assert!(desk.panels.is_empty());
    // It writes a new one. Still nothing covers the gaps: they are
    // reported, once.
    design(
        &mut h,
        &again,
        &[("more-notes", None)],
        &designed(&[("more-notes", &[])]),
    );
    let left = reached(&mut h, CreationStep::GapReview, StepState::Done);
    assert_eq!(left.detail.as_deref(), Some("3 gaps left"));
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
    // Nor is its sprite shown anywhere.
    assert!(
        text.contains(
            "- The enemy's sprite part (image/png) is shown in no panel: no component that \
             shows it is bound to it."
        ),
        "{text}"
    );
    assert_eq!(finished(&mut h), home);
    h.stop();
}

#[test]
fn a_planned_panel_that_was_not_added_is_reported_never_planned_again() {
    let (mut h, home, deriver) = existing();
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    // Two panels are planned, one for the job; only the other is written.
    let designer = h.task_started();
    design(
        &mut h,
        &designer,
        &[("notes", None)],
        &designed(&[("notes", &[]), ("enemies", &["tune-enemy"])]),
    );
    // No job is left that no panel was planned for: no gap round.
    let left = reached(&mut h, CreationStep::GapReview, StepState::Done);
    assert_eq!(left.detail.as_deref(), Some("3 gaps left"));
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
fn a_gap_round_that_plans_no_new_panel_writes_nothing_and_the_review_finishes() {
    let (mut h, home, deriver) = existing();
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    let designer = h.task_started();
    design(
        &mut h,
        &designer,
        &[("notes", None)],
        &designed(&[("notes", &[])]),
    );
    reached(&mut h, CreationStep::GapReview, StepState::Running);
    let again = h.task_started();
    // It writes no new panel.
    finish(&h, &again, TaskStatus::Succeeded, &designed(&[]));
    let left = reached(&mut h, CreationStep::GapReview, StepState::Done);
    assert_eq!(left.detail.as_deref(), Some("3 gaps left"));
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
    assert_eq!(runs, 1, "it ran once");
    assert_eq!(finished(&mut h), home);
    h.stop();
}

#[test]
fn the_slice_s_media_is_made_in_one_take_at_its_spec_by_the_project_s_own_agent() {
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
    assert_eq!(request.constraints, [crate::slice_build::ONE_TAKE]);
    assert!(request.instructions.starts_with("A green slime."));
    assert!(
        request
            .instructions
            .ends_with("It fills the item's sprite part.")
    );
    // A sprite is one file: no count to make.
    assert!(request.acceptance.is_empty(), "{:?}", request.acceptance);
    // What it is told holds the spec's numbers (the enemy's 64x64 sprite)
    // and no budget words of the plan's.
    let told = format!(
        "{}\n{}\n{}",
        request.instructions,
        request.constraints.join("\n"),
        request
            .context
            .iter()
            .map(|(name, text)| format!("{name}: {text}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(
        told.contains("\"height\":64") && told.contains("\"width\":64"),
        "{told}"
    );
    for gone in ["cheap", "low-effort", "few frames", "units"] {
        assert!(!told.contains(gone), "still says {gone:?}: {told}");
    }
    finish(&h, &media, TaskStatus::Succeeded, "Drew it.");
    let deriver = h.task_started();
    assert_eq!(started(&h, &deriver).specialist, "job-deriver");
    let _ = home;
    h.stop();
}

#[test]
fn a_slice_s_music_that_lands_short_is_held_with_the_finding_and_the_limit_is_learned() {
    // Live run 16, end to end: the slice asks the composer for the track at
    // its 60 s; Lyria hands back 30.8 s; landing holds the piece with the
    // contract's finding, the slice says so of the piece and goes on, and
    // the user's settings now say what Lyria makes, so the next design on
    // this machine asking for more is caught before it runs.
    use super::media_lands::{
        composer, ended, finish as hand_back, lyria, passed, seen_limit, the_wav,
    };
    use super::wrong_files::wav;
    let (mut h, _, planner) = planning_game(game_with_music("autonomous"));
    let mut composer = composer();
    composer.produces = vec![polywright_core::kind::KindRef {
        kind: polywright_core::kind::KindId::new("track").unwrap(),
        slot: Some("music".to_owned()),
    }];
    h.rig.store.inner.save_specialist(&composer).unwrap();
    let models = vec![super::kinds::muse(), lyria()];
    h.rig.backend.inner.on_models(Ok(models));
    let plan = json!({
        "summary": "One level and its theme.",
        "items": [{"kind": "track", "item": "theme", "fields": {}}],
        "media": [{"item": "track/theme", "slot": "music", "agent": "composer",
                   "what": "A looping chiptune theme."}],
        "code": [], "wire": "", "checks": [], "notes": ""
    });
    finish(&h, &planner, TaskStatus::Succeeded, &plan.to_string());
    let media = h.task_started();
    let request = started(&h, &media);
    assert_eq!(request.specialist, "composer");
    // Lyria's listing names no duration, so the stage is sent none: the
    // spec's length is the contract's, and the brief states it.
    let compose = request.graph["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stage| stage["name"] == "compose")
        .unwrap();
    assert_eq!(compose["model"]["params"], Value::Null);
    assert_eq!(seen_limit(&h, "lyria-3-clip-preview"), None);
    h.rig.backend.inner.on_run_file(Ok(wav(30.8)));
    hand_back(&h, &media, &passed("A 60 s loop."), vec![the_wav(30.8)]);
    let record = ended(&mut h, &media);
    let held = matches!(&record.status,
        TaskStatus::Failed { message } if message.starts_with("Nothing landed"));
    assert!(held, "{:?}", record.status);
    let notes = record.result.unwrap().notes.join("\n");
    assert!(
        notes.contains(
            "expected a sound of about 60 s (within 3%, 58.2-61.8 s), found one of 30.8 s"
        ),
        "{notes}"
    );
    assert!(!h.rig.project.root.join("music/theme-music.wav").exists());
    assert_eq!(seen_limit(&h, "lyria-3-clip-preview"), Some((60.0, 30.8)));
    // The shortfall would go back to the composer to repair, but the one
    // model that makes music was just seen to make 30.8 s of 60: a repair
    // would come back the same, so none is sent, and the piece is held
    // with why for the setup's summary and the gap review.
    let deriver = h.task_started();
    assert_eq!(started(&h, &deriver).specialist, "job-deriver");
    let saved = h.rig.store.inner.load_tasks().unwrap();
    let saved = saved.into_iter().find(|saved| saved.id == media).unwrap();
    let notes = saved.result.unwrap().notes.join("\n");
    assert!(
        notes.contains(
            "track/theme's music could not be made to its contract by composer: no repair \
             could be sent, and repairing stopped: Not started, so nothing was spent"
        ),
        "{notes}"
    );
    // The slice goes on to its jobs, saying how the piece went.
    let creation = h.rig.store.inner.load_creation().unwrap().unwrap();
    let part = format!("{}media_0", polywright_core::creation::SLICE_PART);
    let piece = &creation.slice_done[&part];
    assert!(piece.starts_with("failed: Nothing landed"), "{piece}");
    let held = &creation.slice_done[&format!("{part}/music")];
    assert!(
        held.starts_with("track/theme's music could not be made to its contract"),
        "{held}"
    );
    let ledger: Value = serde_json::from_slice(
        &std::fs::read(h.rig.project.root.join(".polywright/local/repairs.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(ledger["track/theme#music"]["exhausted"], json!(true));
    assert_eq!(ledger["track/theme#music"]["repairs"], json!([]));
    h.stop();
}

#[test]
fn a_slice_s_music_set_within_what_its_model_was_measured_to_make_lands() {
    // The second project on a machine whose setup measured Lyria at 30.8 s:
    // the model designer held the track to 30 s, so the slice's music
    // is asked at 30 s and lands as made.
    use super::media_lands::{composer, ended, finish as hand_back, lyria, passed, the_wav};
    use super::wrong_files::wav;
    let mut limits = polywright_core::capability::limits::Limits::new();
    let at = chrono::Utc::now();
    polywright_core::capability::limits::note_probe(
        &mut limits,
        "lyria-3-clip-preview",
        (2.0, 30.8),
        at,
    );
    let settings = UserSettings {
        limits,
        ..UserSettings::default()
    };
    let (mut h, _, planner) = planning_game_with(game_with_music_of("autonomous", 30), settings);
    let mut composer = composer();
    composer.produces = vec![polywright_core::kind::KindRef {
        kind: polywright_core::kind::KindId::new("track").unwrap(),
        slot: Some("music".to_owned()),
    }];
    h.rig.store.inner.save_specialist(&composer).unwrap();
    h.rig
        .backend
        .inner
        .on_models(Ok(vec![super::kinds::muse(), lyria()]));
    let plan = json!({
        "summary": "One level and its theme.",
        "items": [{"kind": "track", "item": "theme", "fields": {}}],
        "media": [{"item": "track/theme", "slot": "music", "agent": "composer",
                   "what": "A looping chiptune theme."}],
        "code": [], "wire": "", "checks": [], "notes": ""
    });
    finish(&h, &planner, TaskStatus::Succeeded, &plan.to_string());
    let media = h.task_started();
    assert_eq!(started(&h, &media).specialist, "composer");
    h.rig.backend.inner.on_run_file(Ok(wav(30.0)));
    hand_back(&h, &media, &passed("A 30 s loop."), vec![the_wav(30.0)]);
    let record = ended(&mut h, &media);
    assert_eq!(record.status, TaskStatus::Succeeded, "{:?}", record.status);
    let landed = h.rig.project.root.join("music/theme-music.wav");
    h.until("the music lands", &|_: &[Event]| landed.exists());
    h.stop();
}

#[test]
fn a_slot_of_many_pictures_is_drawn_as_its_part_says_never_as_a_count_of_the_plan_s() {
    // Its design plans on a text model and draws on a picture model, so
    // one task draws the part's pieces a file a piece: which and how many
    // is the part's spec's to say (its `pieces`), never the plan's.
    let (mut h, _, planner) = planning("autonomous");
    let mut artist = super::routing::mine("artist", Vec::new(), false);
    artist.graph = crate::slice_build::tests::one_picture(|graph| {
        graph["stages"][0]["model"] = json!({"models": [{"model": "muse-spark-1.3"}]});
    });
    artist.produces = vec![polywright_core::kind::KindRef {
        kind: polywright_core::kind::KindId::new("enemy").unwrap(),
        slot: Some("sprite".to_owned()),
    }];
    h.rig.store.inner.save_specialist(&artist).unwrap();
    let models = vec![super::kinds::muse(), super::kinds::brush()];
    h.rig.backend.inner.on_models(Ok(models));
    let mut kinds = h.rig.store.inner.load_kinds().unwrap();
    let enemy = kinds.iter_mut().find(|kind| kind.id.as_str() == "enemy");
    let part = &mut enemy.unwrap().parts[0];
    part.many = true;
    part.spec.insert(
        "pieces".to_owned(),
        json!([
            {"name": "idle", "look": "standing still"},
            {"name": "angry", "look": "teeth bared"},
            {"name": "asleep"},
        ]),
    );
    for kind in &kinds {
        h.rig.store.inner.save_kind(kind).unwrap();
    }
    let mut plan: Value = serde_json::from_str(&slice()).unwrap();
    plan["media"][0]["agent"] = json!("artist");
    plan["code"] = json!([]);
    plan["wire"] = json!("");
    plan["checks"] = json!([]);
    finish(&h, &planner, TaskStatus::Succeeded, &plan.to_string());
    let run = h.task_started();
    let request = started(&h, &run);
    assert!(
        request
            .instructions
            .ends_with("It fills the item's sprite part."),
        "{}",
        request.instructions
    );
    assert!(request.acceptance.is_empty(), "{:?}", request.acceptance);
    let tasks = h.rig.store.inner.load_tasks().unwrap();
    let record = tasks.into_iter().find(|task| task.id == run).unwrap();
    let landing = record.landing.unwrap().items.unwrap();
    assert_eq!(
        (landing.slot.as_deref(), landing.count),
        (Some("sprite"), None)
    );
    assert_eq!(landing.pieces.unwrap().pieces.len(), 3);
    let draws = request.graph["stages"].as_array().unwrap().iter();
    let draws = draws.filter(|stage| stage["name"].as_str().unwrap().starts_with("draw_"));
    assert_eq!(draws.count(), 3);
    // The brief the run is sent names every piece, with its look.
    let brief = request.context.iter().find(|(input, _)| input == "pieces");
    let brief = &brief.unwrap().1;
    for said in [
        "3 separate pictures",
        "piece 1 (idle): standing still: save it as .pw-pieces/1.png",
        "piece 2 (angry): teeth bared",
        "piece 3 (asleep): save it as .pw-pieces/3.png",
    ] {
        assert!(brief.contains(said), "{said}: {brief}");
    }
    h.stop();
}

#[test]
fn what_a_media_piece_takes_is_its_part_s_spec_s() {
    use polywright_core::kind::{Contract, ContractRef};
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    for kind in super::animation::animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let unit = rig.unit();
    let media = |item: &str, slot: &str, states: &[&str]| polywright_backend::tools::SliceMedia {
        item: item.to_owned(),
        slot: slot.to_owned(),
        agent: "artist".to_owned(),
        what: "Seven of them, cheap.".to_owned(),
        states: states.iter().map(|state| (*state).to_owned()).collect(),
    };
    let takes =
        |item: &str, slot: &str, states: &[&str]| unit.service.takes(&media(item, slot, states));
    let pictures = |n: u32| crate::slice_build::Takes {
        pictures: n,
        seconds: None,
    };
    // A still is one picture, whatever its words say; so is a part whose
    // spec can't be read (a kind, slot or key there isn't).
    let mut catalog = unit.rig.store.inner.load_kinds().unwrap();
    let shot = catalog.iter_mut().find(|kind| kind.id.as_str() == "shot");
    let boards = shot.unwrap();
    let many = boards.parts.iter().position(|part| part.many).unwrap();
    let slot = boards.parts[many].name.clone();
    assert_eq!(takes("shot/opening", &slot, &[]), pictures(1));
    assert_eq!(takes("shot/opening", "nope", &[]), pictures(1));
    assert_eq!(takes("ghost/x", &slot, &[]), pictures(1));
    assert_eq!(takes("opening", &slot, &[]), pictures(1));
    // A sprite's frames: those of the states asked for, else every state's.
    let knight = unit
        .service
        .media_spec(&media("hero/knight", "sprite", &[]));
    let knight = knight.unwrap().animation().unwrap();
    let every = knight.total_frames();
    assert_eq!(takes("hero/knight", "sprite", &[]), pictures(every));
    assert_eq!(takes("hero/knight", "", &[]), pictures(every));
    let walk = knight.state("walk").unwrap().frames;
    assert!(walk < every);
    assert_eq!(takes("hero/knight", "sprite", &["walk"]), pictures(walk));
    // A sound's or clip's seconds are its spec's; none when it gives none.
    boards.parts[many].contract = Some(ContractRef::current(Contract::Audio));
    boards.parts[many].accepts = vec!["audio/*".to_owned()];
    boards.parts[many].spec = serde_json::json!({"seconds": 60, "loop": true})
        .as_object()
        .cloned()
        .unwrap();
    for kind in &catalog {
        unit.rig.store.inner.save_kind(kind).unwrap();
    }
    let sound = takes("shot/opening", &slot, &[]);
    assert_eq!((sound.pictures, sound.seconds), (1, Some(60.0)));
    let shot = catalog.iter_mut().find(|kind| kind.id.as_str() == "shot");
    let boards = shot.unwrap();
    boards.parts[many].contract = Some(ContractRef::current(Contract::Video));
    boards.parts[many].accepts = vec!["video/*".to_owned()];
    boards.parts[many].spec = serde_json::json!({"width": 640, "height": 360})
        .as_object()
        .cloned()
        .unwrap();
    for kind in &catalog {
        unit.rig.store.inner.save_kind(kind).unwrap();
    }
    assert_eq!(takes("shot/opening", &slot, &[]), pictures(1));
    // A tile sheet's tiles are its pictures, as the item names them; with
    // none named, its spec isn't complete, so it takes one.
    let shot = catalog.iter_mut().find(|kind| kind.id.as_str() == "shot");
    let boards = shot.unwrap();
    boards.parts[many].contract = Some(ContractRef::current(Contract::TileSheet));
    boards.parts[many].accepts = vec!["image/*".to_owned()];
    boards.parts[many].spec = serde_json::json!({"tile_size": 16})
        .as_object()
        .cloned()
        .unwrap();
    for kind in &catalog {
        unit.rig.store.inner.save_kind(kind).unwrap();
    }
    assert_eq!(takes("shot/opening", &slot, &[]), pictures(1));
    let key = ItemKey::parse("shot/opening").unwrap();
    let mut opening = unit.rig.store.inner.load_item(&key).unwrap().unwrap();
    let tiles = ["grass", "dirt", "water"].map(|name| json!({"name": name, "shape": "fill"}));
    opening.fields.insert("tiles".to_string(), json!(tiles));
    unit.rig.store.inner.save_item(&opening).unwrap();
    assert_eq!(takes("shot/opening", &slot, &[]), pictures(3));
    // A kind with no media part, and no slot named: one picture.
    let note: polywright_core::kind::KindDef = toml::from_str(
        "id = \"note\"\nname = \"Note\"\n[[parts]]\nname = \"text\"\naccepts = \
         [\"text/markdown\"]\ncontract = \"text@1\"\n",
    )
    .unwrap();
    unit.rig.store.inner.save_kind(&note).unwrap();
    assert_eq!(takes("note/a", "", &[]), pictures(1));
    // A project whose kinds can't be read takes one picture.
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(takes("shot/opening", &slot, &[]), pictures(1));
}

#[test]
fn the_states_a_media_piece_asks_for_are_those_its_plan_lists() {
    let rig = Rig::new(Vec::new());
    for kind in super::animation::animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let unit = rig.unit();
    let listing = |item: &str, slot: &str, states: &[&str]| polywright_backend::tools::SliceMedia {
        item: item.to_owned(),
        slot: slot.to_owned(),
        agent: "hero-animator".to_owned(),
        // Live run 7's words: the idle it names is not asked for, nor the
        // walk it rules out; only the states listed are.
        what: "The knight's hop, 3 frames; idle and walk done in code.".to_owned(),
        states: states.iter().map(|state| (*state).to_owned()).collect(),
    };
    let media = |item: &str, slot: &str| listing(item, slot, &["walk", " idle ", "fly"]);
    // The kind's own names, in the plan's order; one it doesn't declare is
    // left out.
    let asked = vec!["walk".to_owned(), "idle".to_owned()];
    assert_eq!(unit.service.asked_states(&media("hero/knight", "")), asked);
    assert_eq!(
        unit.service.asked_states(&media("hero/knight", "sprite")),
        asked
    );
    // None listed asks for every state, whatever the words name.
    assert!(
        unit.service
            .asked_states(&listing("hero/knight", "", &[]))
            .is_empty()
    );
    // A slot that isn't animated, a key that isn't one, a kind there
    // isn't, and kinds that can't be read ask for every state.
    for (item, slot) in [("hero/knight", "nope"), ("knight", ""), ("ghost/x", "")] {
        assert!(
            unit.service.asked_states(&media(item, slot)).is_empty(),
            "{item}"
        );
    }
    // So does an item whose own field breaks its spec: nothing is drawn by
    // a spec that doesn't resolve.
    let key = ItemKey::parse("hero/knight").unwrap();
    let mut knight = polywright_core::item::ItemRecord::new(key.kind.clone(), key.id.clone());
    knight.fields.insert("frame_size".to_string(), json!(7));
    unit.rig.store.inner.save_item(&knight).unwrap();
    assert!(
        unit.service
            .asked_states(&media("hero/knight", ""))
            .is_empty()
    );
    unit.rig.store.fail.set("load_kinds");
    assert!(
        unit.service
            .asked_states(&media("hero/knight", ""))
            .is_empty()
    );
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
    design(
        &mut h,
        &designer,
        &[("sounds", None)],
        &designed(&[("sounds", &[])]),
    );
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

/// A project agent `id` that paints `kind`'s `slot` in one picture,
/// planning on Muse and drawing on a brush.
fn painter(id: &str, kind: &str, slot: &str) -> polywright_core::specialist::ProjectSpecialist {
    let mut painter = super::routing::mine(id, Vec::new(), false);
    painter.graph = crate::slice_build::tests::one_picture(|graph| {
        graph["stages"][0]["model"] = json!({"models": [{"model": "muse-spark-1.3"}]});
    });
    painter.produces = vec![polywright_core::kind::KindRef {
        kind: polywright_core::kind::KindId::new(kind).unwrap(),
        slot: Some(slot.to_owned()),
    }];
    painter
}

/// The media task `task` hands back the one 64 by 64 picture its part
/// specifies, which lands on its item.
fn paint(h: &Harness, task: &TaskId) {
    let mut png = Vec::new();
    image::RgbaImage::new(64, 64)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    h.rig.backend.inner.on_run_file(Ok(png));
    running_in(h, task, "run", "sprite");
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: passed_report("Painted it."),
                outputs: vec![RunOutput {
                    name: "image-1.png".to_string(),
                    path: "image-1.png".to_string(),
                    mime: "image/png".to_string(),
                    sha256: None,
                    size: None,
                    part: true,
                }],
                ..TaskResult::default()
            }),
        },
    );
}

/// When `task`'s start and end were posted in `home`'s transcript, the
/// run log a reader checks the order of pieces by; the end is `None`
/// while it runs.
fn posted(
    h: &Harness,
    home: &ConversationId,
    task: &TaskId,
) -> (DateTime<Utc>, Option<DateTime<Utc>>) {
    let (mut started, mut finished) = (None, None);
    for record in h.rig.store.transcript(home) {
        let TranscriptRecord::Message { message } = record else {
            continue;
        };
        match &message.content {
            MessageContent::TaskStarted { task: posted, .. } if posted == task => {
                started = Some(message.at);
            }
            MessageContent::TaskFinished { task: posted, .. } if posted == task => {
                finished = Some(message.at);
            }
            _ => {}
        }
    }
    (started.expect("it started"), finished)
}

/// A new game whose slice has two sprites and a tile set that read only
/// their items, a level backdrop that links the tile set, and one code
/// task, approved and planned: the harness, the Project Agent's
/// conversation, and the three media tasks that start at once, by title.
fn pond_slice() -> (
    Harness,
    ConversationId,
    std::collections::BTreeMap<String, TaskId>,
) {
    let (mut h, home, planner) = planning("autonomous");
    let tiles: polywright_core::kind::KindDef = toml::from_str(
        "id = \"tile-set\"\nname = \"Tile set\"\n[[parts]]\nname = \"tiles\"\n\
         accepts = [\"image/png\"]\ncontract = \"image@1\"\nspec = { width = 64, height = 64 }\n\
         [layout]\nfolder = \"art/tiles\"\n",
    )
    .unwrap();
    let level: polywright_core::kind::KindDef = toml::from_str(
        "id = \"level\"\nname = \"Level\"\n[[parts]]\nname = \"backdrop\"\n\
         accepts = [\"image/png\"]\ncontract = \"image@1\"\nspec = { width = 64, height = 64 }\n\
         [[refs]]\nname = \"tileset\"\nkind = \"tile-set\"\n[layout]\nfolder = \"art/levels\"\n",
    )
    .unwrap();
    h.rig.store.inner.save_kind(&tiles).unwrap();
    h.rig.store.inner.save_kind(&level).unwrap();
    for agent in [
        painter("artist", "enemy", "sprite"),
        painter("tiler", "tile-set", "tiles"),
        painter("scenic", "level", "backdrop"),
    ] {
        h.rig.store.inner.save_specialist(&agent).unwrap();
    }
    let models = vec![super::kinds::muse(), super::kinds::brush()];
    h.rig.backend.inner.on_models(Ok(models));
    let plan = json!({
        "summary": "One pond level with a hero and a slime.",
        "items": [
            {"kind": "enemy", "item": "hero", "fields": {"hp": 3}},
            {"kind": "enemy", "item": "slime", "fields": {"hp": 3}},
            {"kind": "tile-set", "item": "pond"},
            {"kind": "level", "item": "one",
             "links": [{"name": "tileset", "items": ["tile-set/pond"]}]}
        ],
        "media": [
            {"item": "enemy/hero", "slot": "sprite", "agent": "artist", "what": "A hero."},
            {"item": "enemy/slime", "slot": "sprite", "agent": "artist", "what": "A slime."},
            {"item": "tile-set/pond", "slot": "tiles", "agent": "tiler", "what": "Pond tiles."},
            {"item": "level/one", "slot": "backdrop", "agent": "scenic", "what": "The pond."}
        ],
        "code": [{"what": "Load the level.", "files": ["src/level.js"]}],
        "wire": "", "checks": [], "notes": ""
    });
    finish(&h, &planner, TaskStatus::Succeeded, &plan.to_string());
    // The items are saved at once; the three pieces that read nothing
    // else start together, the level's backdrop among them not.
    let mut first = std::collections::BTreeMap::new();
    for _ in 0..3 {
        let task = h.task_started();
        first.insert(started(&h, &task).title, task);
    }
    let titles: Vec<&String> = first.keys().collect();
    assert_eq!(
        titles,
        [
            "Slice: enemy/hero",
            "Slice: enemy/slime",
            "Slice: tile-set/pond"
        ]
    );
    (h, home, first)
}

#[test]
fn a_slice_piece_starts_the_moment_what_it_reads_has_landed_while_the_rest_still_run() {
    // Live run 18's shape: characters and a tile set drawn at once, the
    // level drawn from the tile set, the code from all of it. The level
    // waits for the tile set alone, never for the characters.
    let (mut h, home, first) = pond_slice();
    let (hero, slime, tiles) = (
        &first["Slice: enemy/hero"],
        &first["Slice: enemy/slime"],
        &first["Slice: tile-set/pond"],
    );
    // The tiles land: the level starts at once, told what landed, while
    // both sprites are still being drawn and no code has started.
    paint(&h, tiles);
    let level = h.task_started();
    let request = started(&h, &level);
    assert_eq!(request.title, "Slice: level/one");
    assert!(
        request.instructions.contains(crate::slice_landed::LANDED),
        "{}",
        request.instructions
    );
    assert!(
        request
            .instructions
            .contains("- tile-set/pond's tiles: art/tiles/pond-tiles.png (image/png, 64x64)"),
        "{}",
        request.instructions
    );
    let titles = |h: &Harness| -> Vec<String> {
        h.rig
            .backend
            .started()
            .into_iter()
            .map(|request| request.title)
            .collect()
    };
    assert!(
        !titles(&h).contains(&"Slice: code".to_string()),
        "{:?}",
        titles(&h)
    );
    for sprite in [hero, slime] {
        assert_eq!(posted(&h, &home, sprite).1, None, "a sprite still runs");
    }
    // The sprites land, then the level: the code starts last, told of all
    // four.
    paint(&h, hero);
    paint(&h, slime);
    paint(&h, &level);
    let code = h.task_started();
    let coder = started(&h, &code);
    assert_eq!(coder.title, "Slice: code");
    for landed in [
        "- enemy/hero's sprite: enemies/hero-sprite.png",
        "- enemy/slime's sprite: enemies/slime-sprite.png",
        "- tile-set/pond's tiles: art/tiles/pond-tiles.png",
        "- level/one's backdrop: art/levels/one-backdrop.png",
    ] {
        assert!(
            coder.instructions.contains(landed),
            "{landed}\n{}",
            coder.instructions
        );
    }
    assert!(!coder.instructions.contains(crate::slice_landed::MISSING));
    // The run log says so in its timestamps: the level started after the
    // tiles ended and before either sprite did; the code, after every
    // piece it reads.
    let (hero_at, slime_at, tiles_at) = (
        posted(&h, &home, hero),
        posted(&h, &home, slime),
        posted(&h, &home, tiles),
    );
    let (level_at, code_at) = (posted(&h, &home, &level), posted(&h, &home, &code));
    let log = format!(
        "hero {hero_at:?}\nslime {slime_at:?}\ntiles {tiles_at:?}\nlevel {level_at:?}\ncode \
         {code_at:?}"
    );
    println!("{log}");
    assert!(level_at.0 >= tiles_at.1.unwrap(), "{log}");
    assert!(level_at.0 <= hero_at.1.unwrap(), "{log}");
    assert!(level_at.0 <= slime_at.1.unwrap(), "{log}");
    let last = [hero_at, slime_at, tiles_at, level_at]
        .into_iter()
        .map(|(_, ended)| ended.unwrap())
        .max()
        .unwrap();
    assert!(code_at.0 >= last, "{log}");
    assert_eq!(code_at.1, None);
    let creation = h.rig.store.inner.load_creation().unwrap().unwrap();
    for at in 0..4 {
        let part = crate::slice_build::media_part(at);
        assert_eq!(
            creation.slice_done[&part],
            crate::slice_build::DONE,
            "{part}"
        );
    }
    h.stop();
}

#[test]
fn a_slice_piece_whose_input_was_not_made_is_blocked_and_the_code_runs_with_what_landed() {
    let (mut h, _home, first) = pond_slice();
    let (hero, slime, tiles) = (
        &first["Slice: enemy/hero"],
        &first["Slice: enemy/slime"],
        &first["Slice: tile-set/pond"],
    );
    // The tiles fail: the level, drawn from them, never starts. The
    // sprites land and the code starts, told what is missing and why.
    finish(
        &h,
        tiles,
        TaskStatus::Failed {
            message: "the brush broke".to_string(),
        },
        "",
    );
    paint(&h, hero);
    paint(&h, slime);
    let code = h.task_started();
    let coder = started(&h, &code);
    assert_eq!(coder.title, "Slice: code");
    let titles: Vec<String> = h
        .rig
        .backend
        .started()
        .into_iter()
        .map(|request| request.title)
        .collect();
    assert!(
        !titles.contains(&"Slice: level/one".to_string()),
        "{titles:?}"
    );
    let blocked = "blocked: tile-set/pond's tiles wasn't made: failed: the brush broke";
    let missing = format!(
        "{}\n- tile-set/pond's tiles: failed: the brush broke\n- level/one's backdrop: {blocked}",
        crate::slice_landed::MISSING
    );
    assert!(
        coder.instructions.contains(&missing),
        "{}",
        coder.instructions
    );
    let creation = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(
        creation.slice_done[&crate::slice_build::media_part(3)],
        blocked
    );
    // The slice says how many never ran for want of their input.
    finish(
        &h,
        &code,
        TaskStatus::Failed {
            message: "it crashed".to_string(),
        },
        "",
    );
    let built = reached(&mut h, CreationStep::SliceBuild, StepState::Done);
    assert_eq!(
        built.detail.as_deref(),
        Some("6 pieces, 3 didn't finish (1 blocked)")
    );
    h.stop();
}

#[test]
fn a_tile_map_planned_as_a_stub_is_laid_out_by_the_agent_that_makes_it() {
    // Live run 5: the planner wrote the level's tile map as its size alone,
    // and it was saved as the level's map, with no cells.
    let (mut h, _, planner) = planning("autonomous");
    let level: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "level"
name = "Level"
[[parts]]
name = "tilemap"
accepts = ["application/json"]
description = "Tile map layout for this level, laid out on a tile grid."
contract = "tile_map@1"
spec = { width = 3, height = 2, tileset = "tileset" }
[[refs]]
name = "tileset"
kind = "tileset"
[layout]
folder = "levels"
file = "{id}-{slot}.{ext}"
"#,
    )
    .unwrap();
    let tileset: polywright_core::kind::KindDef = toml::from_str(
        "id = \"tileset\"\nname = \"Tile set\"\n[[parts]]\nname = \"tiles\"\n\
         accepts = [\"image/*\"]\ncontract = \"tile_sheet@1\"\nspec = { tile_size = 16 }\n",
    )
    .unwrap();
    h.rig.store.inner.save_kind(&tileset).unwrap();
    h.rig.store.inner.save_kind(&level).unwrap();
    let mut designer = super::routing::mine("level-designer", Vec::new(), false);
    designer.produces = vec![polywright_core::kind::KindRef {
        kind: level.id.clone(),
        slot: Some("tilemap".to_owned()),
    }];
    h.rig.store.inner.save_specialist(&designer).unwrap();
    let plan = json!({
        "summary": "One pond level.",
        "items": [{"kind": "level", "item": "pond-hop",
                   "text": {"slot": "tilemap",
                            "content": "{\"tile_size\":16,\"width\":3,\"height\":2}"}}]
    });
    finish(&h, &planner, TaskStatus::Succeeded, &plan.to_string());
    let media = h.task_started();
    let request = started(&h, &media);
    assert_eq!(request.specialist, "level-designer");
    assert_eq!(request.constraints, [crate::data_parts::WHOLE_DATA]);
    assert_eq!(
        request.acceptance,
        [format!(
            "The item's tilemap part is written whole: {}",
            crate::data_parts::EVERY_CELL
        )]
    );
    assert!(
        request
            .instructions
            .starts_with("Write level/pond-hop's tilemap whole, as its contract and spec say"),
        "{}",
        request.instructions
    );
    assert!(request.instructions.contains("needs the property \"grid\""));
    assert!(
        request
            .instructions
            .contains("It holds to its contract, exactly: {")
    );
    // The stub was never saved as the level's map.
    let saved = h
        .rig
        .store
        .inner
        .load_item(&ItemKey::parse("level/pond-hop").unwrap())
        .unwrap()
        .unwrap();
    assert!(saved.parts.is_empty(), "{:?}", saved.parts);
    h.stop();
}
