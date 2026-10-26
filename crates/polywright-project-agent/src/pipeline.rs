//! A panel designer task's two runs, and its panels popping in as they are
//! built.
//!
//! The panel designer is two Leviath graphs run as one task, under one task
//! card. The planner (the graph the Project Agent dispatches) only reads, and
//! answers with a brief per panel ([`PanelsPlanned`]). PolyWright keeps the
//! plan, so it knows how many panels are coming, and then runs the panel
//! builder on it, in a fresh copy of the project: at once for a later
//! request, and once its scaffold has landed for a new project's starting
//! panels, whose planner starts as soon as the scaffolder has a plan.
//!
//! While the builder runs, PolyWright reads its workers' answers every
//! [`BUILDERS_EVERY_MS`], and the panel file each answer stands for. Each
//! panel inside the run's scope that can be drawn is written back into the
//! task's workspace as PolyWright keeps panels and, when there is a landing
//! engine, landed in the project at once with the files it binds, so it
//! shows in the workspace while the others are still being built. With a
//! landing engine, a panel is checked against its assets as the project
//! will hold them once it lands, so it never lands without one it reads.
//!
//! A worker whose panel is in ends on its own once its submission is
//! accepted (Leviath #990), and is left to: a cancelled worker counts as
//! failed and its answer is dropped (by design, Leviath #1010), so the
//! builder's later stages would say the panel was never built. Only one
//! still going [`ACCEPTED_GRACE`] after its panel was accepted is stopped,
//! a backstop for a worker that keeps going regardless.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use pipeui_core::host::{AssetReader, PortError, PortErrorKind};
use polywright_backend::tools::{PANEL_BUILDER_STAGE, PanelBrief, PanelsPlanned};
use polywright_backend::{StageTime, TaskRequest, WorkerOutput};
use polywright_core::conversation::ConversationKind;
use polywright_core::landing::{FileChange, Lander, Workspace};
use polywright_core::panel::{self, PanelFile, PanelStorage};
use polywright_core::panel_versions::{ChangedBy, PanelState};
use polywright_core::pipeline::PlanPhase;
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{CreationStep, Event, StepState};
use polywright_core::{ActivityId, ConversationId, TaskId};

use crate::builder_briefs::briefs_input;
use crate::fence::{Fenced, PANEL_DIRS, Scope, fenced_in};
use crate::generate::{CHECKING, countdown, planned_label, storage_word};
use crate::panel_assets::{FolderAssets, panel_folder};
use crate::panel_check::{CheckSite, own_program, with_check_tool, write_briefs};
use crate::panels::{Gathered, PANEL_DESIGNER, PanelAt, answer_id, bound_files, checked, write};
use crate::service::{Service, State};
use crate::tasks::{Begin, failed};
use crate::{context, kept};

/// How often a panel builder's workers are read, in milliseconds.
pub(crate) const BUILDERS_EVERY_MS: u64 = 2_500;

/// How long a builder whose panel was accepted may keep going before it is
/// stopped: a backstop, since Leviath ends a worker whose output it accepted
/// (#990), and stopping one drops its answer (#1010).
pub(crate) const ACCEPTED_GRACE: Duration = Duration::from_secs(60);

/// What the panel builder is asked to do.
pub(crate) const BUILD_TASK: &str =
    "Build the panels in `briefs`: one builder per panel, all at once.";

/// The scaffolder's region its plan is in.
pub(crate) const PLAN_REGION: &str = "plan";

/// The stage a panel designer task shows between its plan and its builder.
pub(crate) const PLANNED_STAGE: &str = "Planned: waiting for the starting setup to land";

/// Why a panel designer task ended when its builder could not start.
pub(crate) const NO_BUILDER: &str = "The panel builder couldn't start: ";

/// Where a panel designer task stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Its planner is running.
    Planning,
    /// Its plan is in, and its builder waits to start.
    Planned(Vec<PanelBrief>),
    /// Its builder is running.
    Building(Box<Building>),
}

/// A panel designer task's plan and panels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PanelTask {
    /// Where it stands.
    pub(crate) phase: Phase,
    /// Whether its builder waits: a new project's starting panels wait for
    /// its scaffold to land.
    pub(crate) hold: bool,
    /// Whether the user asked for it in this session: the Project Agent
    /// dispatched it.
    pub(crate) asked: bool,
}

/// What a panel builder has built so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Building {
    /// How many panels were planned; none known after a restart.
    pub(crate) planned: usize,
    /// When it started.
    pub(crate) started: Instant,
    /// Where its panels are kept.
    pub(crate) storage: PanelStorage,
    /// What the run may change.
    pub(crate) scope: Scope,
    /// The panels it may own: those in its scope, and the new ones it had
    /// room for.
    pub(crate) owned: BTreeSet<String>,
    /// The panels built, as their id and title, in the order they were
    /// built.
    pub(crate) built: Vec<(String, String)>,
    /// Those of them landed in the project.
    pub(crate) landed: Vec<(String, String)>,
    /// What came of each worker's answer, by its run.
    pub(crate) workers: BTreeMap<String, Answer>,
    /// The workers whose panel was accepted while they were still going, by
    /// run, and when: each is stopped if it is still going `grace` later.
    pub(crate) accepted: BTreeMap<String, Instant>,
    /// How long such a worker may keep going: [`ACCEPTED_GRACE`].
    pub(crate) grace: Duration,
    /// Why the workers' answers could not be read, the last time they
    /// could not.
    pub(crate) unread: Option<String>,
    /// The version each existing panel it rebuilds was at when it started,
    /// by id: its builder built on that one.
    pub(crate) bases: BTreeMap<String, String>,
    /// The looks its checks asked for that are answered or being
    /// answered, each as its panel's id and file hash.
    pub(crate) looking: BTreeSet<String>,
    /// The planned panels, as their id and title; none known after a
    /// restart from a plan that kept no briefs.
    pub(crate) briefs: Vec<(String, String)>,
    /// The panels PolyWright finished from what their builder left when it
    /// ended without an accepted submission ([`crate::recover`]).
    pub(crate) recovered: BTreeSet<String>,
    /// The planned panels no builder finished, nor PolyWright from what
    /// they left, each with why.
    pub(crate) unfinished: Vec<(String, String)>,
    /// What the look found would only polish each panel it accepted, by
    /// id: kept with the panel, in the task's summary, for a later pass.
    pub(crate) polish: BTreeMap<String, Vec<String>>,
}

/// What came of one worker's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Its panel was built.
    Built,
    /// It could not be used.
    Refused {
        /// The answer, which a worker still going may replace.
        content: String,
        /// Its panel file's text when it was refused, which a worker still
        /// going may fix and submit again with the same answer.
        panel: Option<String>,
        /// The panel's id, or what it is called before PolyWright can tell.
        id: String,
        /// Why.
        why: String,
        /// Whether it was outside the run's scope.
        outside: bool,
        /// Whether its worker has ended, so it will not be fixed.
        ended: bool,
    },
}

impl Building {
    /// A builder that starts now on `planned` panels, within `scope`.
    pub(crate) fn new(planned: usize, storage: PanelStorage, scope: Scope) -> Self {
        Self {
            planned,
            started: Instant::now(),
            storage,
            owned: scope.panels.clone(),
            scope,
            built: Vec::new(),
            landed: Vec::new(),
            workers: BTreeMap::new(),
            accepted: BTreeMap::new(),
            grace: ACCEPTED_GRACE,
            unread: None,
            bases: BTreeMap::new(),
            looking: BTreeSet::new(),
            briefs: Vec::new(),
            recovered: BTreeSet::new(),
            unfinished: Vec::new(),
            polish: BTreeMap::new(),
        }
    }

    /// This builder, building the panels `briefs`.
    pub(crate) fn planning(mut self, briefs: &[PanelBrief]) -> Self {
        self.briefs = briefs
            .iter()
            .map(|brief| (brief.id.clone(), brief.title.clone()))
            .collect();
        self
    }

    /// The panels refused so far and not built since, inside the run's
    /// scope: each one's id, why, and what its builder submitted (its panel
    /// file, or its answer when it had none).
    pub(crate) fn refusals(&self) -> Vec<(String, String, String)> {
        let built: BTreeSet<&str> = self.built.iter().map(|(id, _)| id.as_str()).collect();
        self.workers
            .values()
            .filter_map(|answer| match answer {
                Answer::Refused {
                    content,
                    panel,
                    id,
                    why,
                    outside: false,
                    ..
                } if !built.contains(id.as_str()) => {
                    let submitted = panel.as_ref().unwrap_or(content);
                    Some((id.clone(), why.clone(), submitted.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// How many answers could not be used, from workers that have ended.
    fn given_up(&self) -> usize {
        self.workers
            .values()
            .filter(|answer| matches!(answer, Answer::Refused { ended: true, .. }))
            .count()
    }

    /// How many planned panels are still to come: neither built nor
    /// refused for good.
    pub(crate) fn left(&self) -> usize {
        self.planned
            .saturating_sub(self.built.len())
            .saturating_sub(self.given_up())
    }

    /// How many planned panels could not be built or used.
    pub(crate) fn failed(&self) -> usize {
        let unbuilt = self.planned.saturating_sub(self.built.len());
        self.given_up().min(unbuilt)
    }

    /// What it came to, for the task's summary.
    pub(crate) fn gathered(self) -> Gathered {
        let mut gathered = Gathered {
            added: self.built,
            landed: self.landed,
            recovered: self.recovered,
            unfinished: self.unfinished,
            polish: self.polish,
            bases: self.bases,
            storage: self.storage,
            owned: self.owned,
            unread: self.unread,
            ..Gathered::default()
        };
        // A panel refused, then built again, was built.
        for answer in self.workers.into_values() {
            if let Answer::Refused {
                id, why, outside, ..
            } = answer
                && !gathered.added.iter().any(|(built, _)| *built == id)
            {
                let list = match outside {
                    true => &mut gathered.outside,
                    false => &mut gathered.refused,
                };
                list.push((id, why));
            }
        }
        gathered
    }
}

impl Service {
    /// Track a panel designer task that just started in the conversation
    /// `owner`: its planner runs. One started while a new project is set up
    /// (from the creator's conversation, or for the Project Agent's
    /// generation) makes the starting panels; one from the creator's
    /// conversation waits to build until the scaffold lands.
    pub(crate) fn track_designer(
        &self,
        state: &mut State,
        task: &TaskId,
        specialist: &str,
        owner: &ConversationId,
        asked: bool,
    ) {
        if specialist != PANEL_DESIGNER {
            return;
        }
        let conversation = state.conversations.get(owner);
        let creating = conversation
            .is_some_and(|conversation| matches!(conversation.kind, ConversationKind::Creator(_)));
        let generating = conversation
            .and_then(|conversation| conversation.generation.as_ref())
            .is_some();
        if creating || (generating && !asked) {
            state.starting_task = Some(task.clone());
        }
        state.panel_tasks.insert(
            task.clone(),
            PanelTask {
                phase: Phase::Planning,
                hold: creating,
                asked,
            },
        );
        let plan = kept::planning(task, creating, asked);
        state.plans.insert(task.clone(), plan.clone());
        self.save_plan(&plan);
    }

    /// The run of panel designer task `task` ended with `status` and
    /// `result`. When that was its planner and it planned panels, keep the
    /// plan and start its builder, now or once its hold is released, and
    /// answer `true`: the task goes on. Otherwise `false`: it ends here.
    /// A task picked up after a restart is known by its answer.
    pub(crate) fn planner_finished(
        self: &Arc<Self>,
        task: &TaskId,
        status: &TaskStatus,
        result: Option<&TaskResult>,
    ) -> bool {
        let plan = result
            .filter(|_| *status == TaskStatus::Succeeded)
            .and_then(|result| serde_json::from_str::<PanelsPlanned>(result.summary.trim()).ok())
            .map(|plan| self.buildable(task, plan))
            .filter(|plan| !plan.panels.is_empty());
        let mut state = self.state();
        let designer = state
            .tasks
            .get(task)
            .is_some_and(|live| live.record.specialist == PANEL_DESIGNER);
        let planning = state
            .panel_tasks
            .get(task)
            .is_none_or(|known| known.phase == Phase::Planning);
        let (Some(plan), true, true) = (plan, designer, planning) else {
            return false;
        };
        let count = plan.panels.len();
        let briefs = plan.panels.clone();
        let known = state.panel_tasks.entry(task.clone()).or_insert(PanelTask {
            phase: Phase::Planning,
            hold: false,
            asked: false,
        });
        known.phase = Phase::Planned(plan.panels);
        let held = known.hold;
        let starting = state.starting_task.as_ref() == Some(task);
        let live = state.tasks.get_mut(task).expect("a planner's task is live");
        live.record.status = TaskStatus::Running {
            stage: Some(PLANNED_STAGE.to_string()),
        };
        let record = live.record.clone();
        drop(state);
        tracing::info!(task = %task.0, panels = count, "the panel designer planned its panels");
        self.plan_planned(task, &briefs, starting);
        // What the planner said the user should know (a view that needs a
        // client first) is said again when the task ends.
        let notes = plan.notes.trim().to_string();
        if !notes.is_empty() {
            self.keep_plan(task, |kept| kept.notes = notes);
        }
        self.save_task(&record);
        self.emit(Event::TaskUpdated(Box::new(record)));
        if starting {
            let detail = Some(planned_label(count));
            self.progress(CreationStep::Panels, StepState::Running, detail);
        }
        if !held {
            self.start_builder(task);
        }
        true
    }

    /// Let panel designer task `task` build: its scaffold has landed. Its
    /// builder starts now if its plan is in, or as soon as it is.
    pub(crate) fn release_panels(self: &Arc<Self>, task: &TaskId) {
        let mut state = self.state();
        let known = state.panel_tasks.get_mut(task).into_iter();
        known.for_each(|known| known.hold = false);
        drop(state);
        self.keep_plan(task, |plan| plan.hold = false);
        self.start_builder(task);
    }

    /// Start panel designer task `task`'s builder on its plan, when the plan
    /// is in and nothing holds it. When it cannot start, the task ends as
    /// failed.
    pub(crate) fn start_builder(self: &Arc<Self>, task: &TaskId) {
        match self.prepare_builder(task) {
            Ok(Some(request)) => {
                self.poll_builders(task);
                self.spawn_watcher(task.clone(), Begin::Start(Box::new(request)));
            }
            Ok(None) => {}
            Err(problem) => {
                let status = failed(format!("{NO_BUILDER}{problem}"));
                self.task_finished(task, status, None);
            }
        }
    }

    /// The builder's request for `task`, in a fresh copy of the project,
    /// with its record and state moved on to building; `None` when its plan
    /// is not in yet or something holds it.
    fn prepare_builder(&self, task: &TaskId) -> Result<Option<TaskRequest>, String> {
        let (briefs, mut record, activity, asked) = {
            let state = self.state();
            let ready = state.panel_tasks.get(task).filter(|known| !known.hold);
            let briefs = ready.and_then(|known| match &known.phase {
                Phase::Planned(briefs) => Some((briefs.clone(), known.asked)),
                _ => None,
            });
            let live = state.tasks.get(task);
            let (Some((briefs, asked)), Some(live)) = (briefs, live) else {
                return Ok(None);
            };
            (briefs, live.record.clone(), live.activity, asked)
        };
        let scope = self.scope_of(&record);
        // A builder that rebuilds an existing panel builds on it as it is now.
        let current: BTreeMap<String, PanelState> = briefs
            .iter()
            .filter(|brief| scope.panels.contains(&brief.id))
            .filter_map(|brief| {
                self.panel_state(&brief.id)
                    .map(|state| (brief.id.clone(), state))
            })
            .collect();
        self.fresh_workspace(&mut record)?;
        write_briefs(&record.workdir, &briefs);
        crate::panel_smoke::write_agents(&record.workdir, &self.known_agents());
        let storage = self.panel_storage();
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        let conversation = record
            .conversation
            .as_ref()
            .map_or(String::new(), |id| id.0.clone());
        let mut graph = self.catalog.panel_builder.graph.clone();
        let site = CheckSite {
            work: record.workdir.clone(),
            project: self.project.root.clone(),
            storage,
            look_wait: crate::look_desk::LOOK_WAIT,
        };
        with_check_tool(&mut graph, &own_program(), &site);
        // PolyWright's own check only reads, so it never waits on the user.
        let allow = crate::panel_check::check_tools(crate::panel_check::SERVER);
        let mut context = vec![
            ("project".to_string(), project),
            ("storage".to_string(), storage_word(storage).to_string()),
            ("scope".to_string(), scope.words()),
            (
                "briefs".to_string(),
                briefs_input(&record.workdir, &briefs, &current, &self.kinds_input()),
            ),
        ];
        // How much the user wants to be consulted, and the recipes that suit
        // what the project is and what the briefs build, to read whole.
        let mut about: String = briefs
            .iter()
            .map(|brief| format!("{}\n{}", brief.title, brief.recipe))
            .collect::<Vec<_>>()
            .join("\n");
        about.push_str(&format!("\n{}", context[0].1));
        let recipes = crate::fence::recipe_index(&about);
        context.extend([
            (
                crate::tasks::AUTONOMY.to_string(),
                crate::policy::for_specialists(&self.preferences()),
            ),
            ("recipes".to_string(), recipes),
        ]);
        // Who makes each kind's media, for the panels' New and Make again.
        let media = self.media_text();
        context.extend(media.map(|text| (crate::media::MEDIA.to_string(), text)));
        let request = TaskRequest {
            task: task.clone(),
            specialist: record.specialist.clone(),
            title: record.title.clone(),
            instructions: BUILD_TASK.to_string(),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            workdir: record.workdir.clone(),
            graph,
            context,
            metadata: BTreeMap::from([
                ("polywright.project".to_string(), self.project.name.clone()),
                ("polywright.task".to_string(), task.0.clone()),
                ("polywright.conversation".to_string(), conversation),
            ]),
            unattended: !self.catalog.panel_builder.read_only,
            run_without_asking: self.user_settings().run_without_asking,
            allow,
            attachments: Vec::new(),
        };
        record.status = TaskStatus::Starting;
        let mut building = Building::new(briefs.len(), storage, scope).planning(&briefs);
        building.bases = current
            .iter()
            .map(|(id, state)| (id.clone(), state.hash()))
            .collect();
        let starting = {
            let mut state = self.state();
            let known = state.panel_tasks.get_mut(task).into_iter();
            known.for_each(|known| known.phase = Phase::Building(Box::new(building.clone())));
            let live = state.tasks.get_mut(task).into_iter();
            live.for_each(|live| live.record = record.clone());
            state.starting_task.as_ref() == Some(task)
        };
        let panels = briefs.len();
        tracing::info!(task = %task.0, panels, "the panel builder is starting");
        self.keep_plan(task, |plan| {
            plan.phase = PlanPhase::Building;
            plan.builder_run = None;
        });
        self.save_task(&record);
        self.emit(Event::TaskUpdated(Box::new(record)));
        let builder = Builder {
            task: task.clone(),
            activity,
            starting,
            asked,
        };
        self.told(&builder, &building);
        Ok(Some(request))
    }

    /// Give `record`'s task a fresh copy of the project to build in: its
    /// scaffold may have landed since its planner's copy was made.
    fn fresh_workspace(&self, record: &mut TaskRecord) -> Result<(), String> {
        let old = self.lander.find(&record.id).into_iter();
        for error in old.filter_map(|old| self.lander.close(&old).err()) {
            tracing::warn!(%error, "the panel planner's workspace could not be removed");
        }
        let workspace = self
            .lander
            .open(&record.id)
            .map_err(|error| error.to_string())?;
        record.workdir = workspace.dir;
        Ok(())
    }

    /// Read `task`'s builder's workers every [`Service::builders_poll_ms`]
    /// while it builds, on the async runtime, each read on a blocking
    /// thread.
    pub(crate) fn poll_builders(self: &Arc<Self>, task: &TaskId) {
        let service = Arc::clone(self);
        let task = task.clone();
        self.runtime.spawn(async move {
            loop {
                let every = service.builders_poll_ms.load(Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(every)).await;
                if !service.building(&task) {
                    break;
                }
                let reader = Arc::clone(&service);
                let read = task.clone();
                let _ = tokio::task::spawn_blocking(move || reader.pop_in(&read)).await;
            }
        });
    }

    /// Whether `task`'s builder is running.
    pub(crate) fn building(&self, task: &TaskId) -> bool {
        let state = self.state();
        let phase = state.panel_tasks.get(task).map(|known| &known.phase);
        matches!(phase, Some(Phase::Building(_)))
    }

    /// The run of panel designer task `task` ended with `status`, and it
    /// was not its planner's: read its workers' answers one last time,
    /// unless it was cancelled. A task picked up after a restart is read as
    /// a builder, within its scope.
    pub(crate) fn builder_finished(&self, task: &TaskId, status: &TaskStatus) {
        let record = {
            let state = self.state();
            let live = state.tasks.get(task);
            let record = live.map(|live| live.record.clone());
            let untracked = !state.panel_tasks.contains_key(task);
            record.filter(|record| record.specialist == PANEL_DESIGNER && untracked)
        };
        let picked_up = record.filter(|_| *status != TaskStatus::Cancelled);
        picked_up.into_iter().for_each(|record| {
            let building = Building::new(0, self.panel_storage(), self.scope_of(&record));
            self.state().panel_tasks.insert(
                task.clone(),
                PanelTask {
                    phase: Phase::Building(Box::new(building)),
                    hold: false,
                    asked: false,
                },
            );
        });
        if *status != TaskStatus::Cancelled {
            self.pop_in(task);
            self.recover(task);
        }
    }

    /// Read `task`'s builder's workers' answers once, and bring in each new
    /// panel: checked, written into the task's workspace, landed in the
    /// project when there is a landing engine, and its worker stopped if
    /// it is still going. Then tell the UI what changed.
    pub(crate) fn pop_in(&self, task: &TaskId) {
        let _reading = self.popping.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((run, record, builder, mut building)) = self.builder_of(task) else {
            return;
        };
        // The looks its builders' checks wait for, first: they hold a
        // builder's turn.
        let storage = building.storage;
        self.answer_looks(&record.workdir, storage, &mut building.looking);
        let outputs = self.runtime.block_on(self.backend.worker_outputs(run));
        let mut news = News::default();
        match outputs {
            Ok(outputs) => {
                building.unread = None;
                let workspace = self.landing_workspace(&record);
                let answers = outputs
                    .iter()
                    .filter(|output| output.stage == PANEL_BUILDER_STAGE);
                for output in answers {
                    let landing = workspace.as_ref();
                    news.join(self.bring_in(&mut building, &record, landing, output));
                }
            }
            Err(error) => {
                tracing::debug!(%error, "the panel builder's workers could not be read");
                building.unread = Some(error.to_string());
            }
        }
        // What is left unfinished changes as builders check, with no news.
        self.tell_check(&record, &building);
        self.keep_building(&builder, &building, news);
    }

    /// Keep `building`, what `builder`'s task has built, and tell what
    /// `news` changed.
    pub(crate) fn keep_building(&self, builder: &Builder, building: &Building, news: News) {
        let task = &builder.task;
        {
            let mut state = self.state();
            let known = state.panel_tasks.get_mut(task).into_iter();
            known.for_each(|known| known.phase = Phase::Building(Box::new(building.clone())));
        }
        if news.landed {
            self.load_workspace();
        }
        if news.changed {
            self.plan_built(task, building, builder.starting);
            self.told(builder, building);
        }
    }

    /// The builder of `task` while it builds: its run, its record, who it
    /// tells, and what it has built so far.
    pub(crate) fn builder_of(
        &self,
        task: &TaskId,
    ) -> Option<(String, TaskRecord, Builder, Building)> {
        let state = self.state();
        let known = state.panel_tasks.get(task);
        let building = known.and_then(|known| match &known.phase {
            Phase::Building(building) => Some((known.asked, (**building).clone())),
            _ => None,
        });
        let live = state.tasks.get(task);
        let run = live.and_then(|live| live.record.run_id.clone());
        match (building, live, run) {
            (Some((asked, building)), Some(live), Some(run)) => {
                let builder = Builder {
                    task: task.clone(),
                    activity: live.activity,
                    starting: state.starting_task.as_ref() == Some(task),
                    asked,
                };
                Some((run, live.record.clone(), builder, building))
            }
            _ => None,
        }
    }

    /// The landing engine and `record`'s workspace in it, when it has one.
    pub(crate) fn landing_workspace(
        &self,
        record: &TaskRecord,
    ) -> Option<(Arc<dyn Lander>, Workspace)> {
        let workspace = self.lander.find(&record.id)?;
        Some((Arc::clone(&self.lander), workspace))
    }

    /// Bring in one worker's answer `output` into `building`, unless it was
    /// already: check it against the run's scope and its assets as the
    /// project will hold them ([`LandingAssets`], or the files of `record`'s
    /// workspace when there is no `workspace` to land through), write its
    /// panel there, and land it through `workspace` when there is one. A
    /// worker still going [`Building::grace`] after its panel was accepted
    /// is stopped.
    pub(crate) fn bring_in(
        &self,
        building: &mut Building,
        record: &TaskRecord,
        workspace: Option<&(Arc<dyn Lander>, Workspace)>,
        output: &WorkerOutput,
    ) -> News {
        let ended = !output.running;
        let root = &record.workdir;
        let at = PanelAt::own(root, building.storage);
        let id = answer_id(&output.content);
        let known = building.workers.get_mut(&output.run_id);
        match known {
            Some(Answer::Built) => {
                self.overstayed(building, output);
                return News::default();
            }
            Some(Answer::Refused {
                content,
                panel,
                ended: was,
                ..
            }) if *content == output.content && *panel == at.text(&id) => {
                let changed = *was != ended;
                *was = ended;
                return News {
                    changed,
                    landed: false,
                };
            }
            _ => {}
        }
        let mut owned = building.owned.clone();
        let mut assets = None;
        let mut polish = Vec::new();
        let refusal = match building.scope.refuses(&id, &mut owned) {
            Some(why) => Err((id, why, true)),
            None => {
                // A file that isn't JSON is mended first, not dropped.
                self.mend_panel(&at, &id);
                assets = workspace
                    .and_then(|(lander, workspace)| landing_assets(lander, workspace, &id, &owned));
                let storage = building.storage;
                let project = &self.project.root;
                let landing =
                    |id: &str| LandingAssets::new(root, project, storage, id, assets.as_ref());
                looked_right(root, &at, &id)
                    .and_then(|notes| {
                        polish = notes;
                        checked(&self.validate_panel, &output.content, at, landing)
                    })
                    .and_then(|panel| self.kinds_fit(panel))
                    .and_then(|panel| {
                        let smoke = self.smoke_fit(&panel, &landing(&panel.id), root)?;
                        Ok((panel, smoke))
                    })
                    .and_then(|(panel, smoke)| {
                        write(root, building.storage, panel).map(|panel| (panel, smoke))
                    })
                    .map_err(|(id, why)| (id, why, false))
            }
        };
        let (panel, smoke) = match refusal {
            Ok(built) => built,
            Err((id, why, outside)) => {
                let task = &record.id.0;
                tracing::warn!(%task, panel = %id, outside, ended, %why, "a builder's panel was refused");
                let answer = Answer::Refused {
                    content: output.content.clone(),
                    panel: at.text(&id),
                    id,
                    why,
                    outside,
                    ended,
                };
                building.workers.insert(output.run_id.clone(), answer);
                self.tell_check(record, building);
                return News {
                    changed: true,
                    landed: false,
                };
            }
        };
        // A panel that replaces one the project has waits for the builder's
        // check, and lands with the rest of the task: only a new one pops in.
        let new = !building.scope.existing.contains(&panel.id);
        let landed = new
            && workspace.is_some_and(|(lander, workspace)| {
                let storage = building.storage;
                let landing = Landing {
                    storage,
                    owned: &owned,
                    assets: assets.as_ref(),
                    task: &record.title,
                };
                self.land_panel(lander.as_ref(), workspace, &panel, &landing)
            });
        let named = (panel.id.clone(), panel.title.clone());
        building.owned = owned;
        building
            .workers
            .insert(output.run_id.clone(), Answer::Built);
        building.built.retain(|(id, _)| *id != named.0);
        building.built.push(named.clone());
        building.landed.retain(|(id, _)| *id != named.0);
        building.landed.extend(landed.then_some(named));
        match polish.is_empty() {
            true => building.polish.remove(&panel.id),
            false => building.polish.insert(panel.id.clone(), polish),
        };
        self.preview_panel(root, &panel, smoke);
        let secs = building.started.elapsed().as_secs_f64();
        let task = &record.id.0;
        tracing::info!(%task, panel = %panel.id, landed, secs, "a panel was built");
        self.tell_check(record, building);
        if output.running {
            // Its panel is in, and it ends its turn on its own: stopping it
            // now would have Leviath drop its answer as failed.
            building
                .accepted
                .insert(output.run_id.clone(), Instant::now());
        }
        News {
            changed: true,
            landed,
        }
    }

    /// Stop the worker of `output`, whose panel `building` accepted, when it
    /// is still going [`Building::grace`] after: it would only resubmit its
    /// panel. Once it has ended, or been stopped, it is not watched again.
    fn overstayed(&self, building: &mut Building, output: &WorkerOutput) {
        let run = &output.run_id;
        let Some(since) = building.accepted.get(run) else {
            return;
        };
        if output.running && since.elapsed() < building.grace {
            return;
        }
        building.accepted.remove(run);
        if output.running {
            tracing::info!(%run, "a panel builder still going after its panel was accepted is stopped");
            let stopped = self.backend.cancel_run(run.clone());
            if let Err(error) = self.runtime.block_on(stopped) {
                tracing::debug!(%error, "a finished panel builder could not be stopped");
            }
        }
    }

    /// Land `panel`'s files from `workspace` in the project, as `landing`
    /// says: its panel file, the files it binds, and its own folder, as far
    /// as the task changed them and the fence lets them through, and of its
    /// folder only what it was checked against when that is known. Says
    /// whether its panel file landed.
    fn land_panel(
        &self,
        lander: &dyn Lander,
        workspace: &Workspace,
        panel: &PanelFile,
        landing: &Landing<'_>,
    ) -> bool {
        let Landing {
            storage,
            owned,
            assets,
            task,
        } = *landing;
        let file = panel_file(storage, &panel.id);
        let bound = bound_files(&panel.doc);
        let folders = panel_folders(&panel.id);
        let written = BTreeSet::from([panel.id.as_str()]);
        let landing = lander.changes(workspace).and_then(|changes| {
            let paths: Vec<String> = changes
                .iter()
                .map(changed_path)
                .filter(|path| {
                    let checked = assets.is_none_or(|assets| assets.contains(*path));
                    *path == file
                        || bound.contains(*path)
                        || (checked && folders.iter().any(|folder| path.starts_with(folder)))
                })
                .filter(|path| fenced_in(&workspace.dir, path, &written, owned) == Fenced::Kept)
                .map(str::to_string)
                .collect();
            // The panel it replaces, if any, and the one it lands, are kept
            // as versions.
            let ids = [panel.id.clone()];
            let _changing = self.panel_change();
            self.before_panel_change(&ids);
            let landed = lander.land(workspace, Some(&paths));
            let by = ChangedBy::Task {
                title: task.to_string(),
            };
            self.after_panel_change(&ids, by, "");
            landed
        });
        match landing {
            Ok(landing) => !landing
                .conflicts
                .iter()
                .any(|conflict| conflict.path == file),
            Err(error) => {
                tracing::warn!(%error, panel = %panel.id, "a built panel could not land");
                false
            }
        }
    }

    /// Tell the UI how `builder`'s panels stand in `building`: its
    /// activity, and while it makes a new project's starting panels the
    /// Panels step, count them down; once none is left, it is checking its
    /// work.
    pub(crate) fn told(&self, builder: &Builder, building: &Building) {
        self.emit(Event::PanelsBuilding {
            task: builder.task.clone(),
            planned: building.planned,
            built: building.built.len(),
            landed: building.landed.clone(),
            failed: building.failed(),
            asked: builder.asked,
        });
        let detail = match building.left() {
            0 => CHECKING.to_string(),
            left => countdown(left, building.planned),
        };
        self.emit(Event::ActivityUpdated {
            id: builder.activity,
            detail: detail.clone(),
        });
        if builder.starting {
            self.progress(CreationStep::Panels, StepState::Running, Some(detail));
        }
    }

    /// Log how long each stage of `task`'s run took, on its own task.
    pub(crate) fn log_stage_times(self: &Arc<Self>, task: &TaskId) {
        let run = {
            let state = self.state();
            let live = state.tasks.get(task);
            live.and_then(|live| live.record.run_id.clone())
        };
        run.into_iter().for_each(|run| {
            let task = task.0.clone();
            self.spawn(Box::new(move |service| {
                let times = service
                    .runtime
                    .block_on(service.backend.stage_times(run.clone()));
                match times {
                    Ok(times) => times.iter().for_each(|time| log_stage(&task, &run, time)),
                    Err(error) => {
                        tracing::debug!(%error, %run, "a run's stage times could not be read");
                    }
                }
            }));
        });
    }

    /// When `task` is a panel designer whose plan is in but whose builder
    /// has not started, it has no run to cancel: end it as cancelled, and
    /// say so. `false` for any other task.
    pub(crate) fn cancel_planned(self: &Arc<Self>, task: &TaskId) -> bool {
        let planned = matches!(
            self.state().panel_tasks.get(task).map(|known| &known.phase),
            Some(Phase::Planned(_))
        );
        if planned {
            let service = Arc::clone(self);
            let task = task.clone();
            self.spawn(Box::new(move |_| {
                service.task_finished(&task, TaskStatus::Cancelled, None);
            }));
        }
        planned
    }

    /// The plan the scaffolder `scaffold` wrote, when it can be read: the
    /// new project's planner gets it as its `scaffold_plan` input.
    pub(crate) fn scaffold_plan(&self, scaffold: Option<String>) -> Option<String> {
        let run = scaffold?;
        let region = self.backend.run_region(run, PLAN_REGION.to_string());
        let plan = self.runtime.block_on(region).ok().flatten()?;
        Some(plan.trim().to_string())
    }
}

/// Log how long the stage `time` of `task`'s run `run` took.
fn log_stage(task: &str, run: &str, time: &StageTime) {
    let stage = &time.stage;
    let wall_secs = time.wall_ms.map(secs);
    let model_secs = secs(time.model_ms);
    let calls = time.calls;
    tracing::info!(task, run, %stage, ?wall_secs, model_secs, calls, "a stage's time");
}

/// `ms` milliseconds, in seconds.
fn secs(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

/// Who a panel builder tells how its panels stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Builder {
    /// Its task.
    pub(crate) task: TaskId,
    /// Its task's activity.
    pub(crate) activity: ActivityId,
    /// Whether it makes a new project's starting panels, on the Panels
    /// step.
    pub(crate) starting: bool,
    /// Whether the user asked for it.
    pub(crate) asked: bool,
}

/// What one answer changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct News {
    /// Whether the panels' count changed.
    pub(crate) changed: bool,
    /// Whether a panel landed in the project.
    pub(crate) landed: bool,
}

impl News {
    /// Add `other`'s news.
    pub(crate) fn join(&mut self, other: News) {
        self.changed |= other.changed;
        self.landed |= other.landed;
    }
}

/// How a built panel lands.
#[derive(Debug, Clone, Copy)]
struct Landing<'a> {
    /// Where its panels are kept.
    storage: PanelStorage,
    /// The panels the run may own.
    owned: &'a BTreeSet<String>,
    /// The files in its folders it was checked against, by path in the
    /// project ([`landing_assets`]), when they are known.
    assets: Option<&'a BTreeSet<String>>,
    /// The title of the task that lands it.
    task: &'a str,
}

/// Whether the panel `id`'s file `at`, in the builder's workspace at
/// `work`, may be accepted for its look: refused, with what to change, when
/// PolyWright judged this very file and something blocks it; otherwise
/// what the look found would only polish it, to keep with it. A builder's
/// submission is judged before Leviath records it, so this refuses only a
/// panel that reached PolyWright another way.
fn looked_right(work: &Path, at: &PanelAt<'_>, id: &str) -> Result<Vec<String>, (String, String)> {
    let verdict = at
        .text(id)
        .and_then(|text| crate::look_desk::verdict_on(work, id, &text));
    let Some(verdict) = verdict else {
        return Ok(Vec::new());
    };
    match verdict.repair_text(id) {
        Some(wrong) => Err((id.to_string(), wrong)),
        None => Ok(verdict.polish_notes().to_vec()),
    }
}

/// The folders the panel `id` may keep files in, each ending in `/`,
/// relative to the project root.
pub(crate) fn panel_folders(id: &str) -> Vec<String> {
    PANEL_DIRS.iter().map(|dir| format!("{dir}{id}/")).collect()
}

/// The files in the panel `id`'s folders that `workspace` changed and that
/// the fence lets land for a run that may own `owned`, by path in the
/// project; `None` when its changes cannot be read.
fn landing_assets(
    lander: &Arc<dyn Lander>,
    workspace: &Workspace,
    id: &str,
    owned: &BTreeSet<String>,
) -> Option<BTreeSet<String>> {
    let folders = panel_folders(id);
    let written = BTreeSet::from([id]);
    let changes = lander.changes(workspace);
    let changes = changes
        .inspect_err(|error| tracing::debug!(%error, "a built panel's changes could not be read"))
        .ok()?;
    let paths = changes
        .iter()
        .map(changed_path)
        .filter(|path| folders.iter().any(|folder| path.starts_with(folder)))
        .filter(|path| fenced_in(&workspace.dir, path, &written, owned) == Fenced::Kept)
        .map(str::to_string)
        .collect();
    Some(paths)
}

/// A built panel's assets as the project will hold them once it lands:
/// those that land from the workspace's folder, the rest from the
/// project's. One that the workspace has but that will not land, nor is in
/// the project, is refused, saying so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LandingAssets {
    /// The panel's folder in the workspace.
    pub(crate) work: FolderAssets,
    /// Its folder in the project.
    pub(crate) project: FolderAssets,
    /// The files in its folder that land, by path in it; when they are not
    /// known, every file is read from the workspace.
    pub(crate) landing: Option<BTreeSet<String>>,
}

impl LandingAssets {
    /// The assets of the panel `id`, kept in `storage`, built in the
    /// workspace at `work` for the project at `project`, of which the files
    /// in `landing` (by path in the project) land.
    pub(crate) fn new(
        work: &Path,
        project: &Path,
        storage: PanelStorage,
        id: &str,
        landing: Option<&BTreeSet<String>>,
    ) -> Self {
        let folder = panel_file(storage, id);
        let folder = format!("{}/", folder.trim_end_matches(".json"));
        Self {
            work: FolderAssets {
                dir: panel_folder(work, storage, id),
            },
            project: FolderAssets {
                dir: panel_folder(project, storage, id),
            },
            landing: landing.map(|landing| {
                landing
                    .iter()
                    .filter_map(|path| path.strip_prefix(&folder))
                    .map(str::to_string)
                    .collect()
            }),
        }
    }
}

impl AssetReader for LandingAssets {
    fn read(&self, panel: &str, path: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        let Some(landing) = &self.landing else {
            return self.work.read(panel, path);
        };
        if landing.contains(path) {
            return self.work.read(panel, path);
        }
        match self.project.read(panel, path)? {
            None if self.work.read(panel, path)?.is_some() => Err(PortError::new(
                PortErrorKind::Denied,
                format!(
                    "{path} is in the panel's folder but would not land with it: the run may not \
                     keep it there"
                ),
            )),
            read => Ok(read),
        }
    }
}

/// The path a change is to.
pub(crate) fn changed_path(change: &FileChange) -> &str {
    match change {
        FileChange::Added(path) | FileChange::Modified(path) | FileChange::Deleted(path) => path,
    }
}

/// The panel file of the panel `id`, kept in `storage`, relative to the
/// project root.
pub(crate) fn panel_file(storage: PanelStorage, id: &str) -> String {
    let path = panel::panel_path(Path::new(""), storage, id);
    path.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
pub(crate) mod tests;
