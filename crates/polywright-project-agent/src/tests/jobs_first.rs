//! Setting a project up through its jobs, end to end with the fake backend:
//! a project starts at its jobs, plans its panels from them and reviews
//! what they cover; what its panels leave uncovered goes back to the
//! designer once, then is reported.

use polywright_backend::TaskRequest;
use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_core::conversation::{Answer, CreatorMode, MessageContent};
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Command, ConversationId, Event, TaskId};
use serde_json::{Value, json};

use super::creator::{accept_proposal, creator_rig, finished, project_agent_opened, start_creator};
use super::designer::{finish, running_in, with_designer};
use super::support::*;
use crate::gaps::{GAP_TASK, GAPS_BACK, NO_NEW_PANELS};
use crate::panels::PANEL_DESIGNER;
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
                   "parts": [{"name": "sprite", "accepts": "image/png", "contract": "image@1", "spec": {"width": 64, "height": 64}}],
                   "folder": "enemies"}]
    })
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
pub(crate) fn designed(panels: &[(&str, &[&str])]) -> String {
    let panels: Vec<Value> = panels
        .iter()
        .map(|(id, jobs)| json!({"id": id, "title": id, "jobs": jobs}))
        .collect();
    json!({"panels": panels, "failed": [], "notes": ""}).to_string()
}

/// The spec of a panel `id` that edits the kind `edits`, and shows its
/// sprite, or none (a table
/// of the tasks).
pub(crate) fn editing(id: &str, edits: Option<&str>) -> String {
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
pub(crate) fn context(request: &TaskRequest, name: &str) -> String {
    request
        .context
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, text)| text.clone())
        .unwrap_or_else(|| panic!("no {name}"))
}

/// The started request of `task`.
pub(crate) fn started(h: &Harness, task: &TaskId) -> TaskRequest {
    h.rig.backend.started_task(task)
}

/// The latest news of `step` among `events`.
pub(crate) fn latest(events: &[Event], step: CreationStep) -> Option<CreationProgress> {
    events.iter().rev().find_map(|event| match event {
        Event::CreationProgress(progress) if progress.step == step => Some(progress.clone()),
        _ => None,
    })
}

/// Wait until `step` reports `state`.
pub(crate) fn reached(h: &mut Harness, step: CreationStep, state: StepState) -> CreationProgress {
    let want = state.clone();
    h.until("the step", &|seen| {
        latest(seen, step).is_some_and(|progress| progress.state == want)
    });
    latest(&h.all(), step).unwrap()
}

/// Have the designer task `task` write each of `written` (its id and the
/// kind it edits) in its copy, then end saying `answer`; wait for each to
/// land.
pub(crate) fn design(
    h: &mut Harness,
    task: &TaskId,
    written: &[(&str, Option<&str>)],
    answer: &str,
) {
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

/// An existing project set up in place, guided, with nothing to scaffold:
/// the harness, the Project Agent's conversation and the job deriver's task.
pub(crate) fn existing() -> (Harness, ConversationId, TaskId) {
    let mut proposal = game("guide_me");
    proposal["kinds"][0]["discover"] = json!("enemies/*");
    let mut rig = with_designer(creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        proposal,
    )])]))
    .with_lander();
    let designer = rig.catalog.specialists.pop().unwrap();
    rig.catalog = jobs_catalog();
    rig.catalog.specialists.push(designer);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::ExistingProject);
    accept_proposal(&mut h, &creator);
    let (home, _) = project_agent_opened(&mut h);
    let task = h.task_started();
    (h, home, task)
}

#[test]
fn an_existing_project_starts_at_its_jobs_and_its_gaps_go_back_to_the_planner_once() {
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
    // Only new panels are asked for, with the panels there are read-only:
    // the one the kind got as it was saved, and the designer's.
    assert_eq!(request.instructions, GAP_TASK);
    assert!(
        context(&request, "scope")
            .contains("read-only context: don't change their files: enemy, notes."),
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
    assert_eq!(left.detail.as_deref(), Some("1 gap left"));
    let notice = h.message("the gaps", &|content| {
        matches!(content, MessageContent::Notice { text, .. } if text.contains("uncovered"))
    });
    let MessageContent::Notice { text, .. } = notice.content else {
        unreachable!()
    };
    assert!(text.contains("tune-enemy"), "{text}");
    // The kind is edited, and its sprite shown, in the panel it got as it
    // was saved, so neither is a gap.
    assert!(
        !text.contains("The kind enemy is edited in no panel."),
        "{text}"
    );
    assert!(!text.contains("sprite part"), "{text}");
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
    assert_eq!(left.detail.as_deref(), Some("1 gap left"));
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
    assert_eq!(left.detail.as_deref(), Some("1 gap left"));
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
    rig.catalog = jobs_catalog();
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
