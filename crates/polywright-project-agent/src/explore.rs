//! The project explorer: reading a project before setting it up.
//!
//! For a project that already exists, and for a new one whose folder is not
//! empty, PolyWright reads the folder before the Project Creator says a word.
//! First its scan walks every folder and counts every file, reading none
//! ([`polywright_core::project_map`]); then the explorer, a read-only Leviath
//! graph on the role lists, reads what matters in every top-level area and hands back
//! its map, which is merged with the scan's. When the explorer can't run
//! (the task runner is missing, or it fails), the scan's map stands alone.
//!
//! The map runs on its own run, in the project folder itself: it only
//! reads, so it needs no workspace, and it runs before `.polywright/`
//! exists, so it has no task record either. Anything it asks is refused:
//! it has nothing to ask about.
//!
//! The map is kept in memory until the project has its `.polywright/`, then
//! in `.polywright/local/` ([`project_map::PROJECT_MAP_FILE`]). It reaches
//! every agent that plans the project as a pinned `project_map` region: the
//! creator's interview, the Project Agent, the agent creator and the
//! specialists that work in the project. Its domains also decide whether version control is worth
//! showing at all ([`Service::shows_version_control`]).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use polywright_backend::tools::SuggestPanelArgs;
use polywright_backend::{InteractionAnswer, TaskEvent, TaskRequest, TaskSink};
use polywright_core::project_map::{self, ProjectMap};
use polywright_core::suggestion::{self, MAX_SUGGESTIONS, Reading, Suggestion};
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::worker::Event;
use polywright_core::{ActivityKind, ActivityOutcome, ConversationId, TaskId};
use serde_json::Value;

use crate::creator::READ_FIRST;
use crate::focus;
use crate::service::Service;
use crate::tasks::{AUTONOMY, backend_problem};

/// The region, and the graph input, the map travels in.
pub(crate) const PROJECT_MAP: &str = "project_map";

/// The most tokens the `project_map` region holds.
pub(crate) const PROJECT_MAP_TOKENS: usize = 6_000;

/// What the status bar says while the explorer reads.
pub(crate) const EXPLORING: &str = "Reading the project";

/// The explorer's run's title.
pub(crate) const EXPLORE_TITLE: &str = "Map the project";

/// What the status bar says when the explorer couldn't map the project.
pub(crate) const EXPLORE_FAILED: &str =
    "PolyWright couldn't read the whole project, so setup starts from its file list:";

/// What the explorer is told when it asks for anything.
pub(crate) const READ_ONLY: &str = "The explorer only reads, and asks nothing: write what the \
    files can't answer down as an open question.";

/// What the explorer's failure says when it ran too long.
pub(crate) const TOO_LONG: &str = "it took too long, and was stopped.";

/// What the explorer's failure says when its answer is not a map.
pub(crate) const NOT_A_MAP: &str = "its answer wasn't a project map.";

/// How long the explorer may read before it is stopped.
pub(crate) const EXPLORE_WAIT: Duration = Duration::from_secs(20 * 60);

/// How often a waiting explorer checks that its map is still wanted.
pub(crate) const EXPLORE_POLL: Duration = Duration::from_secs(1);

/// How long a scan of the project is reused before the project is walked
/// again.
pub(crate) const SCAN_FRESH: Duration = Duration::from_secs(30);

/// What the explorer's failure says when the task runner stopped reporting
/// on its run.
pub(crate) const LOST: &str = "the task runner stopped reporting on it.";

/// What the explorer's failure says when its map was no longer wanted:
/// the interview it was for closed, or PolyWright did.
pub(crate) const NOT_NEEDED: &str = "the interview it was for closed, so it was stopped.";

/// The explore stage's iterations for a project of one area.
pub(crate) const BASE_ITERATIONS: u64 = 24;

/// The iterations it gets for each more top-level area.
pub(crate) const ITERATIONS_PER_AREA: u64 = 3;

/// The most iterations it gets, however large the project.
pub(crate) const MAX_ITERATIONS: u64 = 90;

/// What suggest_panel answers: the suggestion is on screen, and the user's
/// to add.
pub(crate) const SUGGESTED: &str = "Suggested: it shows to the user as a card with an Add \
    button. Don't open a proposal for it unless the user asks: adding the card opens one.";

/// What suggest_panel answers when the title or the reason is blank.
pub(crate) const SUGGESTION_BLANK: &str = "A suggestion needs a `title` and a `why`, each a few words: call suggest_panel again with both.";

/// The stage of the explorer's graph that reads.
pub(crate) const EXPLORE_STAGE: &str = "explore";

impl Service {
    /// The project's map: the explorer's from this session or kept with
    /// the project, otherwise what a scan of it shows now.
    pub(crate) fn project_map(&self) -> ProjectMap {
        if let Some(map) = self.state().project_map.clone() {
            return map;
        }
        project_map::load(&self.project.root).unwrap_or_else(|| self.scanned_map())
    }

    /// What a scan of the project shows: the last one, when it is at most
    /// [`SCAN_FRESH`] old, so a setup report or a turn doesn't walk the
    /// whole project again.
    pub(crate) fn scanned_map(&self) -> ProjectMap {
        let recent = self.state().scanned.clone();
        if let Some((_, map)) = recent.filter(|(at, _)| at.elapsed() < SCAN_FRESH) {
            return map;
        }
        let scan = project_map::scan(&self.project.root);
        let map = ProjectMap::scanned(&scan, &self.kept_registry());
        self.state().scanned = Some((Instant::now(), map.clone()));
        map
    }

    /// Whether version control is worth showing for this project: it is in
    /// a repository already, its work is code, or nothing says what its
    /// work is yet (a new or empty folder).
    pub(crate) fn shows_version_control(&self) -> bool {
        let map = self.project_map();
        self.vcs.is_repo()
            || self.vcs.enclosing_repo().is_some()
            || map.domains.is_empty()
            || map.is_code()
    }

    /// The `project_map` input of a graph that takes one. For an agent that
    /// works by focus, the map leads with what it is for: orientation,
    /// never limits ([`focus::ORIENTATION`]).
    pub(crate) fn project_map_input(&self, launch: &mut crate::tasks::Launch) {
        let graph = &launch.definition.graph;
        if !focus::takes(graph, PROJECT_MAP) {
            return;
        }
        let map = self.project_map().text();
        let text = match focus::takes(graph, focus::FOCUS) {
            true => format!("{}\n\n{map}", focus::ORIENTATION),
            false => map,
        };
        launch.context.push((PROJECT_MAP.to_string(), text));
    }

    /// Map the project on a job of its own for the creator's interview
    /// `creator`, then, when `read_first` (the existing-project creator),
    /// start its first turn with the map in hand.
    pub(crate) fn explore(self: &Arc<Self>, creator: ConversationId, read_first: bool) {
        self.spawn(Box::new(move |service| {
            let map = service.explored_map(&creator);
            service.keep_project_map(map);
            if read_first {
                let next = {
                    let mut state = service.state();
                    let interview = crate::turn::conversation(&mut state, &creator);
                    interview.queue.push_back(READ_FIRST.to_string().into());
                    service.decide(&mut state, &creator)
                };
                service.resume(&creator, next);
            }
        }));
    }

    /// LoadSuggestions: what a look through the project shows, and the
    /// panels worth adding, from the map as it stands: the one the explorer
    /// read when there is one, else the scan's. No model is asked.
    pub(crate) fn say_found(&self, reading: Reading) {
        let map = self.project_map();
        let reading = match map.explored {
            true => Reading::Read,
            false => reading,
        };
        let suggested = self.state().suggested.clone();
        self.emit(Event::Found(suggestion::found_with(
            &map, reading, &suggested,
        )));
    }

    /// suggest_panel: keep the panel the Project Agent suggests for this
    /// session, and say what was found again with it in front. It opens
    /// nothing and waits for nothing. One suggested already is kept once,
    /// and past [`MAX_SUGGESTIONS`] the oldest gives way.
    pub(crate) fn suggest_panel(&self, args: &SuggestPanelArgs) -> Result<String, String> {
        if args.title.trim().is_empty() || args.why.trim().is_empty() {
            return Err(SUGGESTION_BLANK.to_string());
        }
        let suggestion = Suggestion::from_agent(&args.title, &args.why);
        {
            let mut state = self.state();
            let kept = &mut state.suggested;
            if kept.iter().all(|known| known.id != suggestion.id) {
                kept.push(suggestion);
                let over = kept.len().saturating_sub(MAX_SUGGESTIONS);
                kept.drain(..over);
            }
        }
        self.say_found(Reading::NotAsked);
        Ok(SUGGESTED.to_string())
    }

    /// LookDeeper: the user asked for the project to be read. The explorer
    /// maps it on a job of its own, the map is kept, and what it shows is
    /// said again; an explorer that could not run leaves the scan's.
    pub(crate) fn look_deeper(self: &Arc<Self>) {
        self.say_found(Reading::Reading);
        self.spawn(Box::new(|service| {
            let asked = service.open_conversation_id();
            let map = service.explored_map(&asked);
            service.keep_project_map(map);
            service.say_found(Reading::NotAsked);
        }));
    }

    /// The open conversation's id, or a new id when none is open: what the
    /// explorer's run is filed under.
    fn open_conversation_id(&self) -> ConversationId {
        let current = self.state().current.clone();
        current.unwrap_or_else(ConversationId::generate)
    }

    /// Keep `map` for this session, and with the project once it has its
    /// `.polywright/`.
    pub(crate) fn keep_project_map(&self, map: ProjectMap) {
        if let Err(error) = project_map::save(&self.project.root, &map) {
            self.warn(format!("Couldn't keep the project's map: {error}"));
        }
        self.state().project_map = Some(map);
    }

    /// The scan's map, with the explorer's merged in when it can run,
    /// shown in the status bar while it reads.
    fn explored_map(&self, creator: &ConversationId) -> ProjectMap {
        let scanned = self.scanned_map();
        if self.catalog.project_explorer.graph.is_null() || scanned.is_empty() {
            return scanned;
        }
        let activity = self.announce(EXPLORING.to_string(), ActivityKind::Background, false);
        let (map, outcome) = match self.run_explorer(&scanned, creator) {
            Ok(report) => (
                scanned.explored(report, &self.project.root),
                ActivityOutcome::Succeeded,
            ),
            Err(problem) => {
                let message = format!("{EXPLORE_FAILED} {problem}");
                (scanned, ActivityOutcome::Failed { message })
            }
        };
        self.emit(Event::ActivityFinished {
            id: activity,
            outcome,
        });
        map
    }

    /// Run the explorer on the project, and wait for its map; the message
    /// says why there is none.
    fn run_explorer(
        &self,
        scanned: &ProjectMap,
        creator: &ConversationId,
    ) -> Result<ProjectMap, String> {
        if let Some(problem) = backend_problem(&self.probe_backend()) {
            return Err(problem);
        }
        let definition = self.catalog.project_explorer.clone();
        let mut graph = definition.graph;
        scale(&mut graph, scanned);
        let task = TaskId::generate();
        let project = crate::context::project_block(self.manifest().as_ref(), &self.project.name);
        let autonomy = crate::policy::for_specialists(&self.preferences());
        let request = TaskRequest {
            inputs: Vec::new(),
            task: task.clone(),
            specialist: definition.id,
            title: EXPLORE_TITLE.to_string(),
            instructions: explore_task(scanned),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            workdir: self.project.root.clone(),
            graph,
            context: vec![
                ("prescan".to_string(), scanned.text()),
                ("environment".to_string(), self.check_environment()),
                ("project".to_string(), project),
                (AUTONOMY.to_string(), autonomy),
            ],
            attachments: Vec::new(),
            metadata: BTreeMap::from([
                ("polywright.project".to_string(), self.project.name.clone()),
                ("polywright.task".to_string(), task.0.clone()),
            ]),
            unattended: false,
            run_without_asking: false,
            allow: Vec::new(),
            blueprint: None,
        };
        let (sender, events) = std::sync::mpsc::channel();
        let sink: TaskSink = Arc::new(move |event| {
            let _ = sender.send(event);
        });
        self.runtime
            .block_on(self.backend.start(request, sink))
            .map_err(|error| error.to_string())?;
        // One deadline for the whole run, however often it reports.
        let wait = self.state().explore_wait.unwrap_or(EXPLORE_WAIT);
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let ended = match events.recv_timeout(left.min(EXPLORE_POLL)) {
                Ok(TaskEvent::Finished { status, result, .. }) => return report(&status, result),
                Ok(TaskEvent::NeedsInput { interaction, .. }) => {
                    let deny = InteractionAnswer::Deny {
                        feedback: Some(READ_ONLY.to_string()),
                    };
                    let answered = self.backend.answer(task.clone(), interaction.id, deny);
                    let _ = self.runtime.block_on(answered);
                    None
                }
                Ok(_) => None,
                Err(RecvTimeoutError::Disconnected) => return Err(LOST.to_string()),
                Err(RecvTimeoutError::Timeout) if left.is_zero() => Some(TOO_LONG),
                Err(RecvTimeoutError::Timeout) => None,
            };
            let why = ended.or_else(|| (!self.still_setting_up(creator)).then_some(NOT_NEEDED));
            if let Some(why) = why {
                let _ = self.runtime.block_on(self.backend.cancel(task));
                return Err(why.to_string());
            }
        }
    }

    /// Whether the map is still wanted: PolyWright is not closing, and the
    /// creator's interview `creator` is still the conversation open, or
    /// the one the project is planned in while the Project Agent's is
    /// shown ([`crate::planning`]).
    fn still_setting_up(&self, creator: &ConversationId) -> bool {
        let open = self.state().current.as_ref() == Some(creator);
        !self.closing.load(Ordering::SeqCst) && (open || self.plans_in(creator))
    }
}

/// The explorer's map, from how its run ended; the message says why there
/// is none.
pub(crate) fn report(
    status: &TaskStatus,
    result: Option<TaskResult>,
) -> Result<ProjectMap, String> {
    if *status != TaskStatus::Succeeded {
        return Err(format!("it {}.", crate::context::status_label(status)));
    }
    let summary = result.map(|result| result.summary).unwrap_or_default();
    serde_json::from_str(summary.trim()).map_err(|_| NOT_A_MAP.to_string())
}

/// What the explorer is asked: to map the project, visiting every one of
/// its top-level areas.
pub(crate) fn explore_task(scanned: &ProjectMap) -> String {
    let areas: Vec<String> = scanned
        .structure
        .iter()
        .map(|area| format!("- {} ({} files)", area.path, area.files))
        .collect();
    format!(
        "Map this project for PolyWright before it is set up. Visit every one of its {} \
         top-level areas (`.` is the files at its root), and read what each holds:\n{}",
        areas.len(),
        areas.join("\n")
    )
}

/// Give the explore stage of `graph` iterations for `scanned`'s size: a
/// few reads for each top-level area, within [`MAX_ITERATIONS`].
pub(crate) fn scale(graph: &mut Value, scanned: &ProjectMap) {
    let areas = u64::try_from(scanned.structure.len()).unwrap_or(u64::MAX);
    let iterations = BASE_ITERATIONS
        .saturating_add(areas.saturating_mul(ITERATIONS_PER_AREA))
        .min(MAX_ITERATIONS);
    let stages = graph["stages"].as_array_mut().into_iter().flatten();
    for stage in stages.filter(|stage| stage["name"] == EXPLORE_STAGE) {
        stage["max_iterations"] = Value::from(iterations);
    }
}
