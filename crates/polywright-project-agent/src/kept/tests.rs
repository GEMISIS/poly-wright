//! Panel designer tasks picked up after a restart from their kept plans,
//! called on the service directly.

use std::sync::atomic::Ordering;

use polywright_core::conversation::CreatorMode;
use polywright_core::creation::CreationRecord;
use polywright_core::store::StateStore;
use polywright_core::worker::{CreationProgress, Event};
use polywright_core::{ConversationId, TaskId};
use serde_json::{Value, json};

use super::*;
use crate::tests::designer::{built, left_running};
use crate::tests::support::Unit;

/// A brief for the panel `id`, as the planner writes it.
fn brief(id: &str) -> Value {
    json!({"id": id, "title": id, "brief": format!("The {id} panel."), "facts": "A todo app.", "recipe": ""})
}

/// The plan kept for `task`, if any.
fn kept(unit: &Unit, task: &TaskId) -> Option<PanelPlan> {
    let plans = unit.rig.store.inner.load_panel_plans().unwrap();
    plans.into_iter().find(|plan| plan.task == *task)
}

/// A plan for `task` at `phase`, with briefs for `ids`.
fn at(task: &TaskId, phase: PlanPhase, ids: &[&str]) -> PanelPlan {
    PanelPlan {
        task: task.clone(),
        phase,
        planner_run: Some("run_plan".to_string()),
        briefs: ids.iter().map(|id| brief(id)).collect(),
        ..PanelPlan::default()
    }
}

/// End `task`'s run, so its watcher lets go before `unit` is dropped.
fn end(unit: &Unit, task: &TaskId) {
    unit.rig.backend.emit(
        task,
        polywright_backend::TaskEvent::Finished {
            task: task.clone(),
            status: polywright_core::task::TaskStatus::Cancelled,
            result: None,
        },
    );
    let service = Arc::clone(&unit.service);
    polywright_testkit::wait_until("the task to end", &mut || {
        !service.state().tasks.contains_key(task)
    });
    unit.events();
}

/// The panels' counts the UI was told, for `task`.
fn told(events: &[Event], task: &TaskId) -> Vec<(usize, usize, Vec<String>)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::PanelsBuilding {
                task: about,
                planned,
                built,
                landed,
                ..
            } if about == task => Some((
                *planned,
                *built,
                landed.iter().map(|(id, _)| id.clone()).collect(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn a_planned_task_builds_from_its_kept_briefs_without_planning_again() {
    let (rig, task) = left_running("run_plan");
    rig.store
        .inner
        .save_panel_plan(&at(&task, PlanPhase::Planned, &["tests", "roadmap"]))
        .unwrap();
    let unit = rig.unit();
    unit.service.resume_tasks();
    let builder = unit.rig.backend.wait_started(1)[0].clone();
    assert_eq!(builder.task, task);
    let brief = |id: &str| {
        let path = format!("{}/{id}.md", crate::builder_briefs::BUILDER_BRIEFS_DIR);
        std::fs::read_to_string(builder.workdir.join(path)).unwrap()
    };
    assert!(brief("tests").contains("The tests panel."));
    assert!(brief("roadmap").contains("The roadmap panel."));
    // The planner's run is not followed again.
    assert!(unit.rig.backend.followed().is_empty());
    let plan = kept(&unit, &task).unwrap();
    assert_eq!(plan.phase, PlanPhase::Building);
    assert_eq!(plan.builder_run, None);
    end(&unit, &task);
    assert!(kept(&unit, &task).is_none(), "forgotten once it ended");
}

#[test]
fn a_builder_mid_way_pops_in_what_is_left_and_nothing_twice() {
    let (rig, task) = left_running("run_build");
    // The starting panels: room for both.
    let mut left = rig.store.inner.load_tasks().unwrap().remove(0);
    left.instructions = crate::generate::DESIGN_TASK.to_string();
    rig.store.inner.save_task(&left).unwrap();
    let mut plan = at(&task, PlanPhase::Building, &["tests", "roadmap"]);
    plan.builder_run = Some("run_build".to_string());
    plan.built = vec![BuiltPanel {
        id: "tests".to_string(),
        title: "Tests".to_string(),
        landed: true,
    }];
    plan.workers = vec!["run_tests".to_string()];
    rig.store.inner.save_panel_plan(&plan).unwrap();
    rig.backend.inner.set_worker_outputs(Ok(vec![
        built("tests", "Tests"),
        built("roadmap", "Roadmap"),
    ]));
    let unit = rig.unit();
    unit.service.builders_poll_ms.store(5, Ordering::SeqCst);
    unit.service.resume_tasks();
    let service = Arc::clone(&unit.service);
    let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // The service keeps the roadmap before it saves the plan and says
        // so: wait for what it says, which comes last, not for what it
        // keeps.
        let mut events = Vec::new();
        polywright_testkit::wait_until("the roadmap to be told", &mut || {
            events.extend(unit.link.drain());
            told(&events, &task)
                .last()
                .is_some_and(|count| count.1 == 2)
        });
        assert!(matches!(
            &service.state().panel_tasks[&task].phase,
            Phase::Building(building) if building.built.len() == 2
        ));
        assert_eq!(
            unit.rig.backend.followed(),
            [(task.clone(), "run_build".to_string())]
        );
        let counts = told(&events, &task);
        assert_eq!(counts[0], (2, 1, vec!["tests".to_string()]));
        assert_eq!(counts.last().unwrap().1, 2);
        let plan = kept(&unit, &task).unwrap();
        let ids: Vec<&str> = plan.built.iter().map(|panel| panel.id.as_str()).collect();
        assert_eq!(ids, ["tests", "roadmap"]);
        assert_eq!(plan.workers, ["run_roadmap", "run_tests"]);
        // The tests panel's worker was not brought in again.
        let worktree = crate::tests::designer::worktree(&unit.rig, &task);
        assert!(
            !polywright_core::panel::panel_path(
                &worktree,
                polywright_core::panel::PanelStorage::Committed,
                "tests"
            )
            .exists()
        );
    }));
    end(&unit, &task);
    checked.unwrap();
}

#[test]
fn a_builder_that_never_got_a_run_starts_again_from_the_plan() {
    let (rig, task) = left_running("run_plan");
    rig.store
        .inner
        .save_panel_plan(&at(&task, PlanPhase::Building, &["tests"]))
        .unwrap();
    let unit = rig.unit();
    unit.service.resume_tasks();
    assert_eq!(unit.rig.backend.wait_started(1)[0].task, task);
    assert!(unit.rig.backend.followed().is_empty());
    end(&unit, &task);
}

#[test]
fn a_planner_still_running_is_followed_and_stale_plans_are_dropped() {
    let (rig, task) = left_running("run_plan");
    let mut planning = at(&task, PlanPhase::Planning, &[]);
    // Not a new project's starting panels: nothing to wait for.
    planning.hold = true;
    rig.store.inner.save_panel_plan(&planning).unwrap();
    let gone = TaskId("task_gone".to_string());
    rig.store
        .inner
        .save_panel_plan(&at(&gone, PlanPhase::Planned, &["x"]))
        .unwrap();
    let unit = rig.unit();
    unit.service.resume_tasks();
    let backend = unit.rig.backend.clone();
    polywright_testkit::wait_until("the planner to be followed", &mut || {
        !backend.followed().is_empty()
    });
    assert_eq!(
        unit.rig.backend.followed(),
        [(task.clone(), "run_plan".to_string())]
    );
    let state = unit.service.state();
    assert_eq!(state.panel_tasks[&task].phase, Phase::Planning);
    assert!(!state.panel_tasks[&task].hold);
    drop(state);
    assert!(kept(&unit, &gone).is_none());
    assert!(!kept(&unit, &task).unwrap().hold);
    end(&unit, &task);
}

#[test]
fn a_new_project_s_planned_panels_wait_for_their_scaffold_again() {
    let (rig, task) = left_running("run_plan");
    let unit = rig.unit();
    let interview = ConversationId("conv_i".to_string());
    let mut creation =
        CreationRecord::started(CreatorMode::NewProject, "Todo", &interview, "call_1");
    creation.progressed(CreationProgress {
        step: CreationStep::Panels,
        state: StepState::Running,
        detail: None,
    });
    creation.tasks.insert(PANELS_TASK.to_string(), task.clone());
    unit.service.begin_record(creation);
    let mut plan = at(&task, PlanPhase::Planned, &["tests"]);
    plan.hold = true;
    let record = unit.rig.store.inner.load_tasks().unwrap().remove(0);
    unit.service.pick_up_panels(record, plan);
    assert_eq!(unit.service.state().starting_task, Some(task.clone()));
    let events = unit.events();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::CreationProgress(CreationProgress { step: CreationStep::Panels, detail: Some(detail), .. })
            if *detail == planned_label(1)
    )));
    assert!(unit.rig.backend.started().is_empty(), "it waits");
    // The scaffold lands: it builds.
    unit.service.release_panels(&task);
    assert_eq!(unit.rig.backend.wait_started(1)[0].task, task);
    assert!(!kept(&unit, &task).unwrap().hold);
    end(&unit, &task);
}

#[test]
fn a_new_project_s_builder_is_told_and_its_landed_panels_recorded() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let task = TaskId("task_s".to_string());
    let interview = ConversationId("conv_i".to_string());
    let creation = CreationRecord::started(CreatorMode::NewProject, "Todo", &interview, "c");
    unit.service.begin_record(creation);
    unit.service.begin_plan(planning(&task, true, false));
    let briefs: Vec<PanelBrief> = vec![serde_json::from_value(brief("roadmap")).unwrap()];
    unit.service.plan_planned(&task, &briefs, true);
    let mut building = Building::new(
        1,
        polywright_core::panel::PanelStorage::Committed,
        crate::fence::Scope::default(),
    );
    building
        .built
        .push(("roadmap".to_string(), "Roadmap".to_string()));
    building
        .landed
        .push(("roadmap".to_string(), "Roadmap".to_string()));
    building.workers.insert("run_r".to_string(), Answer::Built);
    unit.service.plan_built(&task, &building, true);
    unit.service.plan_built(&task, &building, true);
    let record = unit.service.creation_record().unwrap();
    assert_eq!(record.briefs, [brief("roadmap")]);
    assert_eq!(record.panels, ["roadmap"]);
    let plan = kept(&unit, &task).unwrap();
    assert_eq!(plan.phase, PlanPhase::Planned);
    assert!(plan.built[0].landed);
    // A run noted while planning is the planner's, after that the builder's.
    unit.service.plan_run(&task, "run_b");
    assert_eq!(
        kept(&unit, &task).unwrap().builder_run.as_deref(),
        Some("run_b")
    );
    unit.service.end_plan(&task);
    assert!(kept(&unit, &task).is_none());
    // A task that keeps no plan changes nothing.
    unit.service.plan_run(&task, "run_c");
    unit.service.end_plan(&task);
    assert!(kept(&unit, &task).is_none());
}

#[test]
fn a_plan_that_cannot_be_saved_or_removed_says_so() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let task = TaskId("task_f".to_string());
    unit.rig.store.fail.set("save_panel_plan");
    unit.rig.store.fail.set("remove_panel_plan");
    unit.service.begin_plan(planning(&task, false, true));
    unit.service.end_plan(&task);
    let warnings = unit
        .events()
        .into_iter()
        .filter(|event| matches!(event, Event::Notice { .. }))
        .count();
    assert_eq!(warnings, 2);
    // Without state yet, nothing is saved, and nothing complains.
    let unit = crate::tests::support::Rig::new(Vec::new())
        .without_state()
        .unit();
    unit.service.begin_plan(planning(&task, false, true));
    unit.service.end_plan(&task);
    assert!(kept(&unit, &task).is_none());
    assert!(
        !unit
            .events()
            .iter()
            .any(|event| matches!(event, Event::Notice { .. }))
    );
}

#[test]
fn a_stale_plan_that_cannot_be_removed_is_left_for_next_time() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let gone = TaskId("task_gone".to_string());
    unit.rig
        .store
        .inner
        .save_panel_plan(&at(&gone, PlanPhase::Planned, &["x"]))
        .unwrap();
    unit.rig.store.fail.set("remove_panel_plan");
    unit.service.resume_tasks();
    unit.events();
    assert!(kept(&unit, &gone).is_some());
}
