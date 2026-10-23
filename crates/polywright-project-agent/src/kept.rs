//! A panel designer task's plan, kept across a restart (contract §17.8).
//!
//! The planner and builder are Leviath runs, which go on while PolyWright
//! is closed. So that reopening the project picks them up rather than
//! starting over, each panel designer task's plan is saved as it moves on
//! ([`PanelPlan`], in `.polywright/local/pipelines/`): its runs, the
//! planner's briefs, whether its builder waits, and the panels already
//! built, by the worker that built each one. For a new project's starting
//! panels, the creation record keeps the briefs and the landed panels too.
//!
//! On the next open, each task left running with a plan is picked up by its
//! phase ([`Service::pick_up_panels`]):
//!
//! - **Planning:** its planner's run is followed again; its answer starts
//!   the builder, or waits for the scaffold as before.
//! - **Planned:** the plan is back, so its builder starts now, or once the
//!   scaffold lands. Nothing is planned twice.
//! - **Building:** its builder's run is followed again and its workers read
//!   as before, so panels still being built pop in; the ones already in
//!   are known by their workers and never brought in twice.

use std::collections::BTreeSet;
use std::sync::Arc;

use polywright_backend::tools::PanelBrief;
use polywright_core::TaskId;
use polywright_core::creation::PANELS_TASK;
use polywright_core::pipeline::{BuiltPanel, PanelPlan, PlanPhase};
use polywright_core::task::TaskRecord;
use polywright_core::worker::{CreationStep, StepState};

use crate::generate::planned_label;
use crate::pipeline::{Answer, Builder, Building, PanelTask, Phase};
use crate::service::Service;

impl Service {
    /// Start keeping `plan`, the plan of a panel designer task that just
    /// started.
    pub(crate) fn begin_plan(&self, plan: PanelPlan) {
        self.state().plans.insert(plan.task.clone(), plan.clone());
        self.save_plan(&plan);
    }

    /// Change the kept plan of `task` with `change`, and save it; nothing
    /// when `task` keeps none.
    pub(crate) fn keep_plan(&self, task: &TaskId, change: impl FnOnce(&mut PanelPlan)) {
        let plan = {
            let mut state = self.state();
            let Some(plan) = state.plans.get_mut(task) else {
                return;
            };
            change(plan);
            plan.clone()
        };
        self.save_plan(&plan);
    }

    /// Save `plan` once the project has state.
    pub(crate) fn save_plan(&self, plan: &PanelPlan) {
        if self.store.exists()
            && let Err(error) = self.store.save_panel_plan(plan)
        {
            self.store_failed(&error);
        }
    }

    /// The run `run` of `task` was taken: note it as its planner's or its
    /// builder's, by where the task stands.
    pub(crate) fn plan_run(&self, task: &TaskId, run: &str) {
        self.keep_plan(task, |plan| match plan.phase {
            PlanPhase::Planning => plan.planner_run = Some(run.to_string()),
            PlanPhase::Planned | PlanPhase::Building => plan.builder_run = Some(run.to_string()),
        });
    }

    /// The planner of `task` planned `briefs`: keep them, and for a new
    /// project's starting panels, in the creation record too.
    pub(crate) fn plan_planned(&self, task: &TaskId, briefs: &[PanelBrief], starting: bool) {
        let values: Vec<serde_json::Value> = briefs
            .iter()
            .map(|brief| serde_json::to_value(brief).expect("a brief always serializes"))
            .collect();
        self.keep_plan(task, |plan| {
            plan.phase = PlanPhase::Planned;
            plan.briefs.clone_from(&values);
        });
        if starting {
            self.change_record(&mut |record| record.briefs.clone_from(&values));
        }
        self.note_covers(&values);
    }

    /// The builder of `task` has brought in what `building` says: keep its
    /// panels and the workers that built them, and for a new project's
    /// starting panels, the landed ones in the creation record too.
    pub(crate) fn plan_built(&self, task: &TaskId, building: &Building, starting: bool) {
        let landed: BTreeSet<&str> = building.landed.iter().map(|(id, _)| id.as_str()).collect();
        let built: Vec<BuiltPanel> = building
            .built
            .iter()
            .map(|(id, title)| BuiltPanel {
                id: id.clone(),
                title: title.clone(),
                landed: landed.contains(id.as_str()),
            })
            .collect();
        let workers: Vec<String> = building
            .workers
            .iter()
            .filter(|(_, answer)| **answer == Answer::Built)
            .map(|(run, _)| run.clone())
            .collect();
        self.keep_plan(task, |plan| {
            plan.built = built;
            plan.workers = workers;
        });
        if starting {
            self.change_record(&mut |record| {
                for id in &landed {
                    if !record.panels.iter().any(|known| known == id) {
                        record.panels.push((*id).to_string());
                    }
                }
            });
        }
    }

    /// Stop keeping the plan of `task`, which has ended.
    pub(crate) fn end_plan(&self, task: &TaskId) {
        let kept = self.state().plans.remove(task).is_some();
        if kept
            && self.store.exists()
            && let Err(error) = self.store.remove_panel_plan(task)
        {
            self.store_failed(&error);
        }
    }

    /// Pick up the panel designer task `record`, left running last time,
    /// from its kept `plan`; see the module's docs.
    pub(crate) fn pick_up_panels(self: &Arc<Self>, mut record: TaskRecord, mut plan: PanelPlan) {
        let task = record.id.clone();
        let starting = self.creation_record().is_some_and(|creation| {
            creation.task(PANELS_TASK) == Some(&task) && !creation.settled(CreationStep::Panels)
        });
        // Only a new project's starting panels wait for anything.
        plan.hold &= starting;
        let briefs: Vec<PanelBrief> = plan
            .briefs
            .iter()
            .filter_map(|brief| serde_json::from_value(brief.clone()).ok())
            .collect();
        let phase = match (plan.phase, &plan.builder_run) {
            (PlanPhase::Planning, _) => Phase::Planning,
            (PlanPhase::Building, Some(run)) => {
                record.run_id = Some(run.clone());
                Phase::Building(Box::new(self.rebuilt(&record, &plan, &briefs)))
            }
            // A builder that never got a run starts again from the plan.
            (PlanPhase::Planned | PlanPhase::Building, _) => {
                plan.phase = PlanPhase::Planned;
                Phase::Planned(briefs.clone())
            }
        };
        tracing::info!(task = %task.0, phase = ?plan.phase, "picking a panel designer back up");
        let (hold, asked) = (plan.hold, plan.asked);
        {
            let mut state = self.state();
            if starting {
                state.starting_task = Some(task.clone());
            }
            state.panel_tasks.insert(
                task.clone(),
                PanelTask {
                    phase: phase.clone(),
                    hold,
                    asked,
                },
            );
        }
        self.begin_plan(plan);
        match phase {
            Phase::Planning => self.pick_up(record),
            Phase::Building(building) => {
                self.pick_up(record);
                let builder = self.state().tasks.get(&task).map(|live| Builder {
                    task: task.clone(),
                    activity: live.activity,
                    starting,
                    asked,
                });
                builder
                    .iter()
                    .for_each(|builder| self.told(builder, &building));
                self.poll_builders(&task);
            }
            Phase::Planned(briefs) => {
                self.relive(record, true);
                if starting {
                    let detail = Some(planned_label(briefs.len()));
                    self.progress(CreationStep::Panels, StepState::Running, detail);
                }
                if !hold {
                    self.start_builder(&task);
                }
            }
        }
    }

    /// The builder of `record` as `plan` left it, building `briefs`.
    fn rebuilt(&self, record: &TaskRecord, plan: &PanelPlan, briefs: &[PanelBrief]) -> Building {
        let storage = self.panel_storage();
        let building = Building::new(briefs.len(), storage, self.scope_of(record));
        let mut building = building.planning(briefs);
        for panel in &plan.built {
            let named = (panel.id.clone(), panel.title.clone());
            building.owned.insert(panel.id.clone());
            building.built.push(named.clone());
            building.landed.extend(panel.landed.then_some(named));
        }
        for run in &plan.workers {
            building.workers.insert(run.clone(), Answer::Built);
        }
        building
    }
}

/// A new plan for the panel designer task `task`: planning, waiting for
/// the scaffold when `hold`, asked for by the user when `asked`.
pub(crate) fn planning(task: &TaskId, hold: bool, asked: bool) -> PanelPlan {
    PanelPlan {
        task: task.clone(),
        hold,
        asked,
        ..PanelPlan::default()
    }
}

#[cfg(test)]
mod tests;
