//! What stands in for the retired panel path, with the catalog as
//! PolyWright ships it: a setup's kinds get their own panels and nothing
//! else runs, and every way into the proposal window or the panel designer
//! is closed.

use polywright_backend::AgentCatalog;
use polywright_backend::tools::{DispatchArgs, PROPOSE_PROJECT};
use polywright_core::conversation::{ConversationKind, CreatorMode};
use polywright_core::creation::CreationRecord;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::worker::{CreationProgress, Event, ProposalCommand, SetupPause};
use serde_json::json;

use super::*;
use crate::tests::creator::{
    accept_proposal, creator_rig, finished, progress, start_creator, step,
};
use crate::tests::designer::finish;
use crate::tests::kinds::with_story;
use crate::tests::support::*;

fn home() -> ConversationId {
    ConversationId("conv_home".to_owned())
}

/// A unit on the shipped catalog whose project holds the story's kinds,
/// set up as far as the hand-over: the interview ended, the Project
/// Agent's conversation `home` open, its panels not made yet.
fn handed_over() -> Unit {
    let mut rig = Rig::new(Vec::new());
    rig.catalog = shipped();
    with_story(&rig);
    let unit = rig.unit();
    let interview = ConversationId("c".to_owned());
    let mut record = CreationRecord::started(CreatorMode::NewProject, "Story", &interview, "p");
    record.agent = Some(home());
    for done in [CreationStep::SaveConfig, CreationStep::Scaffold] {
        record.progressed(CreationProgress::new(done, StepState::Done, None));
    }
    unit.service.begin_record(record);
    let fresh = unit.service.fresh(&home(), ConversationKind::ProjectAgent);
    unit.service.state().conversations.insert(home(), fresh);
    unit
}

/// The ids of the panels the workspace lists.
fn listed(unit: &Unit) -> Vec<String> {
    let workspace = unit.rig.store.load_workspace().unwrap();
    workspace.views.into_iter().map(|view| view.id).collect()
}

/// The Panels step as the record has it: its state and its detail.
fn panels_step(unit: &Unit) -> Option<(StepState, Option<String>)> {
    let record = unit.service.creation_record().unwrap();
    let known = record.step(CreationStep::Panels)?;
    Some((known.state.clone(), known.detail.clone()))
}

#[test]
fn a_new_project_s_kinds_each_get_their_own_panel_and_nothing_else_runs() {
    let game = json!({
        "name": "Slimes",
        "description": "A tiny platformer.",
        "kind": "2D platformer game",
        "tools": ["javascript"],
        "rationale": "The user wants a game.",
        "autonomy": "balanced",
        "starting_setup": "index.html and app.js that show hello world.",
        "kinds": [{"id": "enemy", "name": "Enemy",
                   "fields": [{"name": "title", "type": "string"}],
                   "folder": "enemies"}]
    });
    let mut rig = creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, game)])]).with_lander();
    // A job deriver in the catalog changes nothing: no jobs are worked out.
    rig.catalog = AgentCatalog {
        job_deriver: jobs_catalog().job_deriver,
        ..shipped()
    };
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A platformer");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    finished(&mut h);
    let workspace = h.rig.store.load_workspace().unwrap();
    let panels: Vec<&str> = workspace
        .views
        .iter()
        .map(|view| view.id.as_str())
        .collect();
    assert_eq!(panels, ["enemy"]);
    let steps = progress(&h.all());
    let done = step(CreationStep::Panels, StepState::Done, Some("1 panel"));
    assert!(steps.contains(&done), "{steps:?}");
    let old = [CreationStep::Jobs, CreationStep::GapReview];
    assert!(
        steps.iter().all(|said| !old.contains(&said.step)),
        "{steps:?}"
    );
    let started: Vec<String> = h
        .rig
        .backend
        .started()
        .into_iter()
        .map(|r| r.specialist)
        .collect();
    assert_eq!(started, ["scaffolder"]);
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert!(record.finished && !record.jobs_first);
    h.stop();
}

#[test]
fn the_panels_are_made_once_for_the_setup_s_own_conversation() {
    let unit = handed_over();
    // Another conversation's task ending makes nothing.
    unit.service
        .own_panels(&ConversationId("elsewhere".to_owned()));
    assert!(listed(&unit).is_empty());
    assert_eq!(panels_step(&unit), None);

    unit.service.own_panels(&home());
    assert_eq!(listed(&unit), ["character", "location", "shot"]);
    assert_eq!(
        panels_step(&unit),
        Some((StepState::Done, Some("3 panels".to_owned())))
    );
    assert!(unit.service.creation_record().unwrap().finished);
    // A kind that has its panel already (made as the kind was saved)
    // counts the same.
    let had = handed_over();
    assert!(had.service.automatic_panel("shot").unwrap().is_some());
    had.service.own_panels(&home());
    assert_eq!(listed(&had).len(), 3);
    assert_eq!(
        panels_step(&had),
        Some((StepState::Done, Some("3 panels".to_owned())))
    );
    // Over, it is not done again, and with nothing recorded there is
    // nothing to do.
    unit.service.own_panels(&home());
    assert_eq!(listed(&unit).len(), 3);
    assert!(!unit.service.legacy_panels() && !unit.service.jobs_first());
    let mut bare = Rig::new(Vec::new());
    bare.catalog = shipped();
    let bare = bare.unit();
    bare.service.own_panels(&home());
    assert!(listed(&bare).is_empty());
    // Nor when the step is over while setting up is not (an agent of the
    // setup is still being designed).
    let settled = handed_over();
    settled
        .service
        .progress(CreationStep::Panels, StepState::Skipped, None);
    settled.service.own_panels(&home());
    assert!(listed(&settled).is_empty());
}

#[test]
fn a_kind_whose_panel_cannot_be_made_is_named_with_why() {
    let unit = handed_over();
    unit.rig.store.fail.set("save_workspace");
    unit.service.own_panels(&home());
    let (state, detail) = panels_step(&unit).unwrap();
    assert_eq!(state, StepState::Failed(OWN_PANELS_FAILED.to_owned()));
    let detail = detail.unwrap();
    for kind in ["character: ", "location: ", "shot: "] {
        assert!(detail.contains(kind), "{detail}");
    }
    let said = unit.events().into_iter().find_map(|event| match event {
        Event::MessageAdded { message, .. } => match message.content {
            MessageContent::Notice { text, tone } => Some((text, tone)),
            _ => None,
        },
        _ => None,
    });
    let (text, tone) = said.expect("a notice");
    assert_eq!(tone, NoticeTone::Warning);
    assert!(
        text.starts_with("These kinds have no panel of their own yet:\n- character: "),
        "{text}"
    );
    assert!(
        text.ends_with("Ask the Project Agent for a panel of the kind once that is fixed."),
        "{text}"
    );
    // Setting up still ends: the project opens.
    assert!(unit.service.creation_record().unwrap().finished);
}

#[test]
fn a_setup_read_back_makes_its_panels_only_once_continued() {
    let unit = handed_over();
    // Opening a project is no gesture: nothing is written from it.
    unit.service.arm_pause();
    unit.service.own_panels(&home());
    assert!(listed(&unit).is_empty());
    assert_eq!(panels_step(&unit), None);
    let paused = unit
        .events()
        .into_iter()
        .any(|event| matches!(event, Event::CreationPaused(SetupPause::ReadBack)));
    assert!(paused);
    unit.service.continue_setup();
    assert_eq!(listed(&unit).len(), 3);
    assert!(unit.service.creation_record().unwrap().finished);
}

#[test]
fn the_panel_designer_is_not_dispatched_and_proposals_are_gone() {
    let unit = handed_over();
    let dispatch = |specialist: &str| -> DispatchArgs {
        serde_json::from_value(dispatch_args(specialist)).unwrap()
    };
    assert_eq!(
        unit.service.routed(dispatch("panel_designer")).unwrap_err(),
        DESIGNER_GONE
    );
    assert!(unit.service.routed(dispatch("coder")).is_ok());

    // A proposal command opens nothing, and says what to do instead.
    unit.events();
    unit.service.proposal_command(ProposalCommand::Start {
        words: "A board".to_owned(),
        reworks: None,
    });
    let events = unit.events();
    let said = events
        .iter()
        .any(|event| matches!(event, Event::Notice { text, .. } if text == PROPOSALS_GONE));
    assert!(said, "{events:?}");
    let kept = crate::proposals::Proposals::new(&unit.rig.project.root);
    assert!(kept.all().is_empty());
    // The proposals a project kept are not read, and none is listed.
    unit.service.list_proposals();
    unit.service.offer_panel_update();
    let listed = unit
        .events()
        .into_iter()
        .any(|event| matches!(event, Event::Proposal(_) | Event::MessageAdded { .. }));
    assert!(!listed);
}

#[test]
fn a_setup_begun_through_its_jobs_is_carried_on_without_them() {
    // A record kept by a build that worked the jobs out first, read back
    // at its hand-over: no job deriver, no designer and no review start.
    // Its kinds get their panels once the user continues, and it ends.
    let mut record = crate::tests::resume::handed_over(None, true);
    record.jobs_first = true;
    let mut rig = crate::tests::resume::resumable(&record, &[], Vec::new());
    rig.catalog = AgentCatalog {
        job_deriver: jobs_catalog().job_deriver,
        ..shipped()
    };
    with_story(&rig);
    let mut h = rig.start();
    crate::tests::resume::reopen(&mut h);
    crate::tests::resume::continue_paused(&mut h);
    assert_eq!(finished(&mut h), crate::tests::resume::agent());
    let workspace = h.rig.store.load_workspace().unwrap();
    assert_eq!(workspace.views.len(), 3);
    assert!(h.rig.backend.started().is_empty());
    let kept = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert!(kept.finished && !kept.jobs_first);
    h.stop();
}
