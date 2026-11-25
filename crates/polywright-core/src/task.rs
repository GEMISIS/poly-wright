//! Specialist tasks: one bounded piece of work, done by one specialist agent.

use std::path::PathBuf;

use crate::clock::Timestamp;
use panel_spec::ActionState;
use serde::{Deserialize, Serialize};

use crate::agents::Spend;
use crate::item::ItemKey;
use crate::kind::KindRef;
use crate::{ConversationId, TaskId};

/// Where a task stands.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum TaskStatus {
    /// Accepted by PolyWright, not yet handed to the backend.
    Queued,
    /// The backend is starting it.
    Starting,
    /// It is working.
    Running {
        /// The stage it is in, such as `implement`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stage: Option<String>,
    },
    /// It is waiting for the user: an approval, a question, or setup.
    NeedsAttention {
        /// What it is waiting for.
        reason: String,
    },
    /// It finished and did what it set out to do.
    Succeeded,
    /// It stopped with an error.
    Failed {
        /// What went wrong.
        message: String,
    },
    /// It was cancelled.
    Cancelled,
}

impl TaskStatus {
    /// Whether the task can no longer change.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed { .. } | Self::Cancelled
        )
    }

    /// Where a task standing here leaves the button or agent that started
    /// it: going while it is queued, starting or working, waiting while it
    /// needs the user, and how it ended once it did.
    pub fn action_state(&self) -> ActionState {
        match self {
            Self::Queued | Self::Starting | Self::Running { .. } => ActionState::Running,
            Self::NeedsAttention { .. } => ActionState::Waiting,
            Self::Succeeded => ActionState::Done,
            Self::Failed { message } => ActionState::Failed {
                reason: message.clone(),
            },
            Self::Cancelled => ActionState::Stopped,
        }
    }
}

/// Where the agent `agent` stands by `tasks`: as its newest task leaves it
/// ([`TaskStatus::action_state`]), or `None` when it has none.
pub fn agent_state(tasks: &[TaskRecord], agent: &str) -> Option<ActionState> {
    newest_task(tasks, agent).map(|task| task.status.action_state())
}

/// The newest of `tasks` the agent `agent` ran, whose state is the agent's
/// ([`agent_state`]); its title says which work a badge's state is about.
pub fn newest_task<'a>(tasks: &'a [TaskRecord], agent: &str) -> Option<&'a TaskRecord> {
    tasks
        .iter()
        .filter(|task| task.specialist == agent)
        .max_by_key(|task| task.created_at)
}

/// The items `task` is about, as `kind/id`: the one its output fills and
/// those it was handed; none when it says none.
pub fn task_items(task: &TaskRecord) -> Vec<String> {
    let Some(plan) = task
        .landing
        .as_ref()
        .and_then(|landing| landing.items.as_ref())
    else {
        return Vec::new();
    };
    plan.target
        .iter()
        .chain(&plan.from)
        .map(ToString::to_string)
        .collect()
}

/// The agent `agent`'s newest task as a panel showing the items `shows`
/// says yes to tells it ([`newest_task`]), unless that one failed about
/// items the panel shows none of (live run 12's characters panel said
/// its artist failed, over a tileset's task): then its newest task that
/// isn't so, or none.
pub fn newest_task_shown<'a>(
    tasks: &'a [TaskRecord],
    agent: &str,
    shows: &dyn Fn(&str) -> bool,
) -> Option<&'a TaskRecord> {
    let elsewhere = |task: &TaskRecord| {
        let items = task_items(task);
        !items.is_empty() && !items.iter().any(|key| shows(key))
    };
    let newest = newest_task(tasks, agent)?;
    if !matches!(newest.status, TaskStatus::Failed { .. }) || !elsewhere(newest) {
        return Some(newest);
    }
    tasks
        .iter()
        .filter(|task| task.specialist == agent && !elsewhere(task))
        .max_by_key(|task| task.created_at)
}

/// What happened to the work a task produced.
///
/// A task works in a private workspace ([`crate::landing`]), and its
/// changes land in the project on their own when it finishes. `Applied`
/// and a `Discarded` task with a branch are round 4's: a task's git branch,
/// merged or thrown away by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskDisposition {
    /// Nothing has landed: the task is still working, or it ended without
    /// landing (a failed task keeps its workspace for a while, to see what
    /// it did or land it anyway).
    Pending,
    /// Merged from its git branch (round 4).
    Applied,
    /// Thrown away: the task was stopped, or (round 4) its branch discarded.
    Discarded,
    /// Its changes are in the project.
    Landed,
    /// Some of its files did not merge, and the conflict resolver is
    /// settling them; the rest have landed.
    Resolving,
    /// A file the conflict resolver could not settle waits for the user.
    NeedsYou,
    /// Its landing was undone.
    Undone,
}

/// How a task's changes reached the project, once it finished.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskLanding {
    /// The files it changed in the project, by path relative to the project
    /// root, in the order they landed.
    #[serde(default)]
    pub files: Vec<String>,
    /// The files that did not merge and are not settled yet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<OpenConflict>,
    /// Whether the conflicts come from undoing the task rather than landing
    /// it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undoing: bool,
    /// Why it could not land, in a plain sentence, when it could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The technical detail behind `problem`, for a Details toggle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// The only files it may land, when its write fence could not put back
    /// what it may not keep: the fence holds its landing to these instead.
    /// `None` lands every file it changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fence: Option<Vec<String>>,
    /// Why its write fence could not tell what it may keep, when it could
    /// not: then nothing it changed lands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfenced: Option<String>,
    /// Why the floor holds it back, when it does: it changed files no agent
    /// writes (PolyWright's state, git's, or outside the project) and they
    /// couldn't all be put back. Nothing it changed lands until a later
    /// check of the floor finds it clean.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<String>,
    /// The items its run's files become, set when it starts; `None` for a
    /// task whose agent produces no kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<ItemPlan>,
    /// For the media editor's task, the one file it changes in place, set
    /// when it starts: what its run makes lands over that file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<FileEdit>,
    /// What its card says about the files that stayed behind because they
    /// hold its workspace's own path, such as "Left out 214 generated files
    /// tied to the task's copy (build/…)."; `None` when none did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<String>,
    /// The hookup its run was started with, for a task of an agent that is
    /// a hookup of an installed blueprint; `None` for every other task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hookup: Option<crate::hookup::HookedRun>,
}

/// The one picture, sound or video a media editor's task changes in place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEdit {
    /// The file, relative to the project root, with `/` separators.
    pub path: String,
    /// Its type as its bytes showed when the task started, such as
    /// `image/png`: what the changed file is kept as.
    pub mime: String,
    /// The SHA-256 of the enlarged copy of a small picture its model was
    /// handed in its place; `None` when it was handed the file as it is.
    /// That copy handed back is the file unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handed: Option<String>,
}

/// A file a task and the project both changed, in ways that did not merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenConflict {
    /// The file, relative to the project root.
    pub path: String,
    /// Whether it is binary, so only a whole version can win.
    #[serde(default)]
    pub binary: bool,
    /// Why the conflict resolver could not settle it, once it has tried:
    /// then the user decides. `None` while the resolver works on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unresolved: Option<String>,
    /// The project's version against the task's, as a unified diff, for
    /// Compare.
    #[serde(default)]
    pub compare: String,
    /// The task's version: its text, or for a binary file its bytes in
    /// base64; `None` when the task removes the file. For an undo, the
    /// version from before the task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theirs: Option<String>,
    /// A fingerprint of the project's version when the conflict was found,
    /// `None` when the project had no such file: when the project's copy
    /// changes again, the file lands again instead of being resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ours: Option<String>,
}

/// Which version wins a conflict the user settles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictChoice {
    /// The project's version, as the user has it now.
    KeepMine,
    /// The task's version (for an undo, the version from before the task).
    UseTheirs,
}

/// A file a task changed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChangedFile {
    /// The path, relative to the project root.
    pub path: String,
    /// How it changed.
    pub change: FileChange,
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    /// Created.
    Added,
    /// Edited.
    Modified,
    /// Deleted.
    Deleted,
    /// Renamed or otherwise changed.
    Other,
}

/// What a finished task produced.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskResult {
    /// What the specialist says it did.
    pub summary: String,
    /// The files that changed, computed by PolyWright from git, not taken on
    /// the specialist's word.
    #[serde(default)]
    pub changed_files: Vec<ChangedFile>,
    /// Artifacts the specialist named, relative to the task's working copy.
    #[serde(default)]
    pub artifacts: Vec<String>,
    /// The files its run handed back, with their types, as the backend
    /// describes them: the artifacts again, and how to fetch each one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<RunOutput>,
    /// What it cost, in millionths of a US dollar, when the backend reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micros: Option<u64>,
    /// What its priced calls cost, in millionths of a US dollar, kept
    /// while `cost_micros` is `None` because some call went unpriced: the
    /// known part of the cost is never lost to the unknown one.
    #[serde(default, skip_serializing_if = "crate::agents::is_zero")]
    pub priced_micros: u64,
    /// Problems PolyWright hit while collecting the result, such as a failed
    /// commit of the task's changes. A task with notes cannot be applied.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// The parts of the project its changed files fall in, by the project
    /// map's top-level structure (`src`, `docs`, `.` for the root's own
    /// files), worked out by PolyWright, not taken on the agent's word.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<String>,
    /// What its run reported in fields, as its output schema held it: the
    /// coder's checks and what it changed beyond its focus, or a project
    /// agent's verdict on its own work. `None` when its answer has no
    /// fields PolyWright reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<crate::report::TaskReport>,
}

impl TaskResult {
    /// What its report says it changed outside its focus, and why.
    pub fn beyond_focus(&self) -> &[crate::report::Beyond] {
        self.report
            .as_ref()
            .map_or(&[], crate::report::TaskReport::beyond_focus)
    }
}

/// A file a task's run handed back beside its answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOutput {
    /// What the run called it, which is also how its bytes are fetched.
    pub name: String,
    /// Where the run wrote it, relative to its working directory. A file a
    /// model made may have no file there: its bytes are the backend's.
    pub path: String,
    /// Its mime type, such as `image/png`.
    pub mime: String,
    /// Its SHA-256 in lowercase hex, when the backend computed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Its size in bytes, when the backend knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Whether it is a part the run made and holds rather than a file it
    /// handed back: what a stage's model made into [`MADE_REGION`]. Its
    /// bytes are fetched by `sha256`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub part: bool,
}

/// The region a project agent's media stages route what their models make
/// to. A run's answer may name no file (its report is text); what the run
/// holds here is what it made.
pub const MADE_REGION: &str = "made";

/// The models a task's run was started without, because each was recorded
/// as unable to make as long a sound or clip as its part asks, or as
/// making a longer one ([`crate::capability::limits`]). Kept with the
/// task, so what it made is laid to the model it ran on, and its notes say
/// so after a reopen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassedOver {
    /// The stage of its agent's graph that makes the part.
    pub stage: String,
    /// The length its part asked, in milliseconds.
    pub asked_ms: u64,
    /// Each model left out as making too little, by its bare name, with
    /// the most it was recorded to make, in milliseconds.
    pub gone: Vec<(String, u64)>,
    /// Each model left out as making too much, by its bare name, with the
    /// least it was recorded to make, in milliseconds. An older record has
    /// none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub long: Vec<(String, u64)>,
    /// The model the stage started on: the first of its list as the run
    /// had it that is set up, by its bare name.
    pub started: String,
}

/// What a task makes of the files its run hands back, when its agent
/// produces items of the project's kinds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemPlan {
    /// The agent, by id.
    pub agent: String,
    /// The kinds it produces, as the agent said when the task started.
    pub produces: Vec<KindRef>,
    /// The items it was handed, which the items it makes come from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<ItemKey>,
    /// The item its output fills, when the dispatch named one; otherwise
    /// each output becomes an item of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ItemKey>,
    /// The one slot of the target its output fills, when the dispatch
    /// named one: nothing else of it is filled or animated, and a run that
    /// lands nothing there did not do its job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    /// How many files its `slot` was asked for, when it keeps many: a run
    /// that lands fewer there is reported short.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// What it was asked for.
    #[serde(default)]
    pub prompt: String,
    /// The frames it draws, for an agent that makes an animated part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<crate::kind::animation::job::AnimationJob>,
    /// The pieces it draws, a file each, for an agent that fills a part
    /// keeping several still pictures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pieces: Option<crate::kind::pieces::PiecesJob>,
    /// The media types its graph's stages make, by family (`audio/*`): a
    /// run of it that lands none of them did not do its job.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub makes: Vec<String>,
    /// For the repair of a part that broke its contract: what the part was
    /// first asked for. This is what says a task is a repair of its
    /// `target`'s `slot`, so landing counts it as one however the repairs
    /// ledger has changed since it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repairing: Option<String>,
    /// The models its run was started without for the length its part
    /// asks, when it was started without any. A record from before it was
    /// kept has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passed_over: Option<PassedOver>,
}

/// Everything PolyWright records about a task, `.polywright/tasks/<id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRecord {
    /// The task's id.
    pub id: TaskId,
    /// The conversation that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<ConversationId>,
    /// The specialist doing it, such as `coder`.
    pub specialist: String,
    /// A short title.
    pub title: String,
    /// The bounded request the specialist was given.
    pub instructions: String,
    /// Constraints it must respect.
    #[serde(default)]
    pub constraints: Vec<String>,
    /// The folder it works in: its workspace, a private copy of the project
    /// ([`crate::landing::Workspace::dir`]). Round 4's tasks worked in a git
    /// worktree.
    pub workdir: PathBuf,
    /// The git branch holding its changes: round 4's tasks only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The commit the branch started from: round 4's tasks only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// When it was created.
    pub created_at: Timestamp,
    /// Where it stands.
    pub status: TaskStatus,
    /// The backend's own id for the run, such as a Leviath run id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// What it produced, once finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<TaskResult>,
    /// What happened to its changes.
    pub disposition: TaskDisposition,
    /// How many runs below the task's own run are running now: the
    /// sub-agents its specialist spawned, theirs, and so on down. 0 once the
    /// task has ended.
    #[serde(default)]
    pub sub_agents: u32,
    /// The calls PolyWright allowed for the task without asking, because the
    /// user lets agents run commands without asking, oldest first, each in
    /// a line such as `shell: npm test`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_approved: Vec<String>,
    /// How its changes reached the project, once it finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing: Option<TaskLanding>,
    /// For the conflict resolver's own task, the task whose conflicts it
    /// settles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolves: Option<TaskId>,
    /// Whether its dispatch flagged the task as ambiguous, which a follow-up
    /// on it carries on ([`crate::capability::clarity`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ambiguous: bool,
    /// How its agent ran, once it started: an installed blueprint by name
    /// and revision, or the graph sent inline and why
    /// ([`crate::blueprints::by_name_words`],
    /// [`crate::blueprints::inline_words`]). `None` for a project agent,
    /// which always runs inline, and for a task that has not started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_as: Option<String>,
    /// For an agent installed in Leviath, the inputs it was given by name,
    /// which a follow-up carries on.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub inputs: std::collections::BTreeMap<String, String>,
    /// What its refused `submit_output` calls showed, kept so a task
    /// picked up after a restart still names the fix when every
    /// submission was refused. Empty for a record from before it was kept.
    #[serde(default, skip_serializing_if = "RefusedOutput::is_empty")]
    pub refused: RefusedOutput,
    /// Whether PolyWright knows no run was ever launched for it: the
    /// backend answered its start with a refusal, or it ended before a
    /// start was sent. A missing [`Self::run_id`] does not say so: a start
    /// whose answer was lost, a task stopped while it was being started,
    /// and one PolyWright closed on before the backend confirmed it, may
    /// each have a run spending with no id recorded. False in a record
    /// from before it was kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub never_launched: bool,
}

/// The argument names a task's refused `submit_output` calls sent, and the
/// property names its output stage's schema declares: the evidence that
/// the answer's fields were passed as the tool's arguments. Names only;
/// an argument's value can be large.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedOutput {
    /// The property names of the schema its output stage declares.
    #[serde(default)]
    pub fields: std::collections::BTreeSet<String>,
    /// The argument names every refused call sent, together.
    #[serde(default)]
    pub keys: std::collections::BTreeSet<String>,
}

impl RefusedOutput {
    /// Whether nothing is known: no fields declared and no call refused.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.keys.is_empty()
    }
}

impl TaskRecord {
    /// What its run cost, as the backend reported it: the whole, or what
    /// its priced calls cost and that some were not; unknown for a run
    /// launched that has no result; nothing for a task PolyWright knows
    /// never launched one ([`Self::never_launched`]). What a result says
    /// of its cost is always kept. The calls PolyWright made for it itself
    /// are on the ledger of calls ([`crate::spend::CallLedger::task`]).
    ///
    /// In the live run of 2026-11-11 the backend refused all six agent
    /// creators at spawn, each got a failure as its result with no cost,
    /// and reading those as runs that said nothing of their cost made the
    /// whole setup's total a floor. Only a known refusal is free: a
    /// missing run id alone is not proof that nothing ran.
    pub fn run_spend(&self) -> Spend {
        match &self.result {
            Some(result)
                if !self.never_launched
                    || result.cost_micros.is_some()
                    || result.priced_micros > 0 =>
            {
                Spend {
                    priced_micros: result.cost_micros.unwrap_or(result.priced_micros),
                    unpriced: result.cost_micros.is_none(),
                    read: true,
                }
            }
            // A run was launched, and nothing said what it cost: stopped,
            // failed, or still going. Unknown, never free.
            None if self.run_id.is_some() => Spend {
                priced_micros: 0,
                unpriced: true,
                read: true,
            },
            // Known never to have launched a run, and nothing said of a
            // cost; or not started at all: it cost nothing.
            _ => Spend::default(),
        }
    }

    /// How many files its landing settled in the project.
    pub fn landed_files(&self) -> usize {
        self.landing
            .as_ref()
            .map_or(0, |landing| landing.files.len())
    }

    /// The conflicts not settled yet: being resolved, or waiting for the
    /// user.
    pub fn open_conflicts(&self) -> &[OpenConflict] {
        self.landing
            .as_ref()
            .map_or(&[], |landing| landing.conflicts.as_slice())
    }
}

/// The word of the answer that allows a tool call once.
pub const ALLOW_ONCE: &str = "allow";
/// The word of the answer that allows every later call the request covers,
/// until the task leaves the step it asked in.
pub const ALLOW_STEP: &str = "allow-stage";
/// The word of the answer that allows every later call the request covers,
/// for the rest of the task.
pub const ALLOW_TASK: &str = "allow-run";
/// The word of the answer that refuses a tool call.
pub const DENY: &str = "deny";

/// What a wider scope's label, as the backend words it, says the scope
/// covers when that is narrower than every call of the tool: "npm test"
/// from "Allow npm test for this run". `None` for a generic label ("Allow
/// for this stage", "Allow for this run (nothing reusable - it will ask
/// again)") or one in other words, which then say nothing more than the
/// scope itself. The backend's own words for its scopes are never shown.
pub fn scope_covers(label: &str) -> Option<&str> {
    let rest = label.trim().strip_prefix("Allow ")?;
    let (what, _) = [" for this stage", " for this run"]
        .iter()
        .find_map(|scope| rest.split_once(scope))?;
    let what = what.trim();
    (!what.is_empty()).then_some(what)
}

/// The wider scopes a tool approval can be answered with, in the order they
/// are offered.
pub const SCOPES: [&str; 2] = [ALLOW_STEP, ALLOW_TASK];

/// One wider scope a request lists ([`scope_offers`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeOffer<'a> {
    /// The scope's word: [`ALLOW_STEP`] or [`ALLOW_TASK`].
    pub id: &'static str,
    /// Whether an approval at this scope keeps anything, so a later call
    /// can be allowed by it. One that keeps nothing allows the call once.
    pub keeps: bool,
    /// What it covers, when the backend says it is narrower than every
    /// call of the tool ([`scope_covers`]).
    pub covers: Option<&'a str>,
}

/// The wider scopes `options` lists, in [`SCOPES`] order, each with whether
/// it keeps anything and what it covers. The one reading of a request's
/// scopes the chat, the window and the Project Agent share.
///
/// The backend still lists a scope whose approval keeps nothing, labelled
/// "Allow for this run (nothing reusable - it will ask again)", and that
/// approval is only an approval once: live run 8 offered "/approve task" on
/// such commands and asked again for the same programs seconds after the
/// user chose it.
pub fn scope_offers(options: &[AnswerChoice]) -> Vec<ScopeOffer<'_>> {
    SCOPES
        .into_iter()
        .filter_map(|id| {
            let option = options.iter().find(|option| option.id == id)?;
            let covers = scope_covers(&option.label);
            Some(ScopeOffer {
                id,
                keeps: covers.is_some() || !option.label.trim_end().ends_with(KEEPS_NOTHING),
                covers,
            })
        })
        .collect()
}

/// Whether `options` offers the wider scope `id` with something to keep.
/// A scope that keeps nothing is not offered as one.
pub fn offers_scope(options: &[AnswerChoice], id: &str) -> bool {
    scope_offers(options)
        .iter()
        .any(|offer| offer.id == id && offer.keeps)
}

/// Whether `options` lists wider scopes and the approval of each keeps
/// nothing: the call can only be allowed once ([`ONLY_ONCE`] says why).
pub fn keeps_nothing(options: &[AnswerChoice]) -> bool {
    let offers = scope_offers(options);
    !offers.is_empty() && offers.iter().all(|offer| !offer.keeps)
}

/// How Leviath's label for a wider scope ends when its approval would keep
/// nothing (`scope_label` in leviath-core's `interaction`). Matched as the
/// label's end, and only when the label names nothing it covers, so the
/// words inside a covered program's name never read as this; the test
/// against leviath-core's own labels fails if Leviath rewords it.
const KEEPS_NOTHING: &str = "(nothing reusable - it will ask again)";

/// Why a call whose wider scopes keep nothing ([`keeps_nothing`]) can only
/// be allowed once. The backend lets a later call through without asking
/// only when it can read what the call runs and every path it names stays
/// in the project; it does not say which of these failed. Worded to hold
/// for any tool, not only the shell.
pub const ONLY_ONCE: &str = "This can only be allowed once: Leviath lets a later call through \
     without asking only when it can read what the call runs and every path it names stays in \
     the project, and it can't say that of this one, so it asks each time.";

/// What a wider scope's "covers" leaves out: a later command made of the
/// programs it names still asks when it reaches past what was approved.
pub const COVERS_ONLY: &str = "A later command still asks if it holds a program or path in a \
     variable or names somewhere outside the project.";
/// The word of the answer that refuses a tool call and tells the agent why.
pub const DENY_WITH_NOTE: &str = "deny-feedback";

/// The whole of a tool call a specialist asks to make, as its own data: the
/// tool's name and the text of its arguments as they are, so a command
/// keeps its line breaks and nothing is cut. For a write or an edit the
/// arguments are the path; for a tool with none of the usual ones, the
/// arguments as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ToolCall {
    /// The tool's name, such as `bash`.
    pub name: String,
    /// What it would run, whole.
    pub arguments: String,
}

/// One way a specialist's request can be answered, as the backend lists it:
/// for a tool approval, [`ALLOW_ONCE`], [`ALLOW_STEP`], [`ALLOW_TASK`],
/// [`DENY`] and [`DENY_WITH_NOTE`], each only when the request offers it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnswerChoice {
    /// The word that answers with it, such as `allow-stage`.
    pub id: String,
    /// The answer as the backend words it.
    pub label: String,
}

impl AnswerChoice {
    /// The choice with word `id`, labelled `label`.
    pub fn new(id: &str, label: &str) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
        }
    }
}

/// The user's answer to a specialist's request.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskAnswer {
    /// One of the answers the request offers, by its
    /// [`AnswerChoice::id`]. The note goes with a refusal, as why.
    Option {
        /// The answer's word.
        id: String,
        /// Why, for a refusal.
        note: Option<String>,
    },
    /// Yes: allow a tool call once, confirm, or choose the first option. For
    /// a request that asks for words, the note is the answer.
    Allow {
        /// The answer in words, for a request that asks for them.
        note: Option<String>,
    },
    /// No, optionally saying why.
    Deny {
        /// Why, passed to the agent.
        note: Option<String>,
    },
    /// One of the options a specialist's question offers, by its words: the
    /// user's choice, whichever it is.
    Choose {
        /// The option, exactly as the question words it.
        option: String,
    },
}

impl TaskAnswer {
    /// The answer with word `id` and no note.
    pub fn option(id: &str) -> Self {
        Self::Option {
            id: id.to_string(),
            note: None,
        }
    }

    /// Whether it lets the agent go ahead.
    pub fn allows(&self) -> bool {
        match self {
            Self::Option { id, .. } => !id.starts_with(DENY),
            Self::Allow { .. } => true,
            Self::Deny { .. } => false,
            Self::Choose { .. } => true,
        }
    }
}

/// What became of a message sent to a running task, such as "use port 3000
/// instead".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageDelivery {
    /// It reached the task, which reads it on its next turn.
    Delivered,
    /// The step the task is on does not take messages.
    NotTaking,
    /// The task had already finished.
    Finished,
}

impl MessageDelivery {
    /// What it means, in a few words for the user.
    pub fn words(self) -> &'static str {
        match self {
            Self::Delivered => "Delivered",
            Self::NotTaking => "Its current step doesn't take messages",
            Self::Finished => "It had already finished",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scope_covers_only_what_its_label_names() {
        assert_eq!(
            scope_covers("Allow npm test for this run"),
            Some("npm test")
        );
        assert_eq!(
            scope_covers(" Allow sed, cat for this stage"),
            Some("sed, cat")
        );
        for generic in [
            "Allow for this stage",
            "Allow for this run (nothing reusable - it will ask again)",
            "Allow  for this run",
            "allow-run",
            "Allow everything",
            "",
        ] {
            assert_eq!(scope_covers(generic), None, "{generic}");
        }
    }

    /// The answers Leviath itself lists for a tool approval of `tool`
    /// whose grants would keep `keys`: its own labels, through its own
    /// producer, so a reworded label fails here.
    fn leviath_options(tool: &str, keys: &[&str]) -> Vec<AnswerChoice> {
        use leviath_core::interaction::{GrantKeys, InteractionRequest, answer_options};
        let keys: Vec<String> = keys.iter().map(|key| key.to_string()).collect();
        let request = InteractionRequest::tool_approval(
            "ask-1",
            tool,
            serde_json::json!({"command": "x"}),
            "implement",
            &GrantKeys::same(&keys),
        );
        answer_options(&request)
            .into_iter()
            .map(|option| AnswerChoice::new(&option.id, &option.label))
            .collect()
    }

    #[test]
    fn leviath_s_own_labels_say_whether_a_scope_keeps_anything() {
        // Live run 8: both scopes of `G=...; $G --version` kept nothing.
        let nothing = leviath_options("shell", &[]);
        let offers = scope_offers(&nothing);
        assert_eq!(offers.len(), 2, "{nothing:?}");
        assert!(
            offers
                .iter()
                .all(|offer| !offer.keeps && offer.covers.is_none())
        );
        assert!(!offers_scope(&nothing, ALLOW_STEP));
        assert!(!offers_scope(&nothing, ALLOW_TASK));
        assert!(keeps_nothing(&nothing));
        let kept = leviath_options("shell", &["shell:npm test"]);
        assert_eq!(
            scope_offers(&kept),
            [
                ScopeOffer {
                    id: ALLOW_STEP,
                    keeps: true,
                    covers: Some("npm test"),
                },
                ScopeOffer {
                    id: ALLOW_TASK,
                    keeps: true,
                    covers: Some("npm test"),
                },
            ]
        );
        assert!(offers_scope(&kept, ALLOW_TASK));
        assert!(!keeps_nothing(&kept));
        // A tool that is not the shell keys on its name, and keeps it.
        let write = leviath_options("write_file", &["write_file"]);
        assert!(offers_scope(&write, ALLOW_TASK));
        assert!(!keeps_nothing(&write));
        // Should one ever keep nothing, it reads the same, and [`ONLY_ONCE`]
        // names no shell construct.
        assert!(keeps_nothing(&leviath_options("write_file", &[])));
        assert!(!ONLY_ONCE.contains("command") && !ONLY_ONCE.contains("variable"));
    }

    #[test]
    fn only_a_scope_s_own_words_say_it_keeps_nothing() {
        // A covered program whose name holds Leviath's words still keeps it.
        let odd = vec![AnswerChoice::new(
            ALLOW_TASK,
            "Allow echo (nothing reusable - it will ask again) for this run",
        )];
        assert!(offers_scope(&odd, ALLOW_TASK));
        // Allow once is not a scope, so it is never offered as one.
        let once = vec![AnswerChoice::new(ALLOW_ONCE, "Allow once")];
        assert!(!offers_scope(&once, ALLOW_ONCE));
        assert!(scope_offers(&once).is_empty());
        assert!(!keeps_nothing(&once));
        // A generic label keeps what the scope covers.
        let generic = vec![AnswerChoice::new(ALLOW_STEP, "Allow for this stage")];
        assert!(offers_scope(&generic, ALLOW_STEP));
        // The run keeps what a stage grant already covers for now.
        let run_only = vec![
            AnswerChoice::new(
                ALLOW_STEP,
                "Allow for this stage (nothing reusable - it will ask again)",
            ),
            AnswerChoice::new(ALLOW_TASK, "Allow npm test for this run"),
        ];
        assert!(!keeps_nothing(&run_only));
        assert!(offers_scope(&run_only, ALLOW_TASK));
        assert!(!offers_scope(&run_only, ALLOW_STEP));
    }

    #[test]
    fn a_message_s_delivery_reads_as_words() {
        assert_eq!(MessageDelivery::Delivered.words(), "Delivered");
        assert_eq!(
            MessageDelivery::NotTaking.words(),
            "Its current step doesn't take messages"
        );
        assert_eq!(MessageDelivery::Finished.words(), "It had already finished");
        let json = serde_json::to_value(MessageDelivery::NotTaking).unwrap();
        assert_eq!(json, serde_json::json!("not_taking"));
    }

    fn every_status() -> [(TaskStatus, bool); 7] {
        [
            (TaskStatus::Queued, false),
            (TaskStatus::Starting, false),
            (
                TaskStatus::Running {
                    stage: Some("implement".to_string()),
                },
                false,
            ),
            (
                TaskStatus::NeedsAttention {
                    reason: "approve npm install".to_string(),
                },
                false,
            ),
            (TaskStatus::Succeeded, true),
            (
                TaskStatus::Failed {
                    message: "tests failed".to_string(),
                },
                true,
            ),
            (TaskStatus::Cancelled, true),
        ]
    }

    #[test]
    fn an_agent_stands_where_its_newest_task_leaves_it() {
        let states: Vec<ActionState> = every_status()
            .iter()
            .map(|(status, _)| status.action_state())
            .collect();
        assert!(states[..3].iter().all(|s| *s == ActionState::Running));
        assert_eq!(states[3], ActionState::Waiting);
        assert_eq!(states[4], ActionState::Done);
        assert_eq!(
            states[5],
            ActionState::Failed {
                reason: "tests failed".to_string()
            }
        );
        assert_eq!(states[6], ActionState::Stopped);
        let older = record();
        let mut newer = record();
        newer.created_at += crate::clock::Duration::seconds(5);
        newer.status = TaskStatus::NeedsAttention {
            reason: "approve".to_string(),
        };
        let mut other = record();
        other.specialist = "painter".to_string();
        let tasks = [newer, older, other];
        assert_eq!(agent_state(&tasks, "coder"), Some(ActionState::Waiting));
        assert_eq!(agent_state(&tasks, "painter"), Some(ActionState::Done));
        assert_eq!(agent_state(&tasks, "nobody"), None);
        let newest = newest_task(&tasks, "coder").map(|task| task.created_at);
        assert_eq!(newest, Some(tasks[0].created_at));
    }

    /// A task made `at` seconds in, filling `target` and handed `from`.
    fn about(at: i64, status: TaskStatus, target: Option<&str>, from: &[&str]) -> TaskRecord {
        let key = |text: &str| crate::item::ItemKey::parse(text).unwrap();
        let mut task = record();
        task.created_at += crate::clock::Duration::seconds(at);
        task.status = status;
        task.landing = Some(TaskLanding {
            items: Some(ItemPlan {
                target: target.map(key),
                from: from.iter().map(|text| key(text)).collect(),
                ..ItemPlan::default()
            }),
            ..TaskLanding::default()
        });
        task
    }

    #[test]
    fn a_failure_about_items_a_panel_never_shows_gives_way_there() {
        let failed = TaskStatus::Failed {
            message: "bad grid".to_string(),
        };
        let beetle = about(1, TaskStatus::Succeeded, Some("character/beetle"), &[]);
        let pond = about(2, failed.clone(), Some("tileset/pond-bank"), &["level/one"]);
        assert_eq!(task_items(&pond), ["tileset/pond-bank", "level/one"]);
        assert!(task_items(&record()).is_empty());
        let tasks = [beetle, pond];
        let characters = |key: &str| key.starts_with("character/");
        let shown = newest_task_shown(&tasks, "coder", &characters);
        assert_eq!(shown.map(|task| task.created_at), Some(tasks[0].created_at));
        // Shown where the level is, or with nothing else to show: failed.
        let levels = |key: &str| key == "level/one";
        let shown = newest_task_shown(&tasks, "coder", &levels);
        assert_eq!(shown.map(|task| &task.status), Some(&failed));
        // Newest and fine: that one, wherever its items are.
        let fine = [
            tasks[1].clone(),
            about(3, TaskStatus::Succeeded, Some("tileset/pond-bank"), &[]),
        ];
        let shown = newest_task_shown(&fine, "coder", &characters);
        assert_eq!(shown.map(|task| task.created_at), Some(fine[1].created_at));
        let only = [tasks[1].clone()];
        assert_eq!(newest_task_shown(&only, "coder", &characters), None);
        assert_eq!(newest_task_shown(&only, "nobody", &characters), None);
        // A failure not about items is the agent's wherever.
        let mut loose = record();
        loose.status = failed.clone();
        let loose = [loose];
        let shown = newest_task_shown(&loose, "coder", &characters);
        assert_eq!(shown.map(|task| &task.status), Some(&failed));
    }

    fn record() -> TaskRecord {
        TaskRecord {
            id: TaskId("task_1".to_string()),
            conversation: Some(ConversationId("conv_1".to_string())),
            specialist: "coder".to_string(),
            title: "Add a clear button".to_string(),
            instructions: "Add a button that clears done todos".to_string(),
            constraints: vec!["no new dependencies".to_string()],
            workdir: PathBuf::from("/p/.polywright/worktrees/task_1"),
            branch: Some("polywright/task_1".to_string()),
            base: Some("0123abcd".to_string()),
            created_at: Timestamp::from_unix(1_700_000_000, 0).unwrap(),
            status: TaskStatus::Succeeded,
            run_id: Some("run_9".to_string()),
            result: Some(TaskResult {
                summary: "Added it".to_string(),
                changed_files: vec![
                    ChangedFile {
                        path: "app.js".to_string(),
                        change: FileChange::Modified,
                    },
                    ChangedFile {
                        path: "new.css".to_string(),
                        change: FileChange::Added,
                    },
                ],
                artifacts: vec!["notes.md".to_string()],
                outputs: Vec::new(),
                cost_micros: Some(1200),
                priced_micros: 0,
                notes: vec!["the commit failed: hook rejected it".to_string()],
                areas: Vec::new(),
                report: None,
            }),
            disposition: TaskDisposition::Applied,
            sub_agents: 2,
            auto_approved: vec!["shell: npm test".to_string()],
            landing: None,
            resolves: None,
            ambiguous: true,
            runs_as: None,
            inputs: Default::default(),
            refused: RefusedOutput::default(),
            never_launched: false,
        }
    }

    #[test]
    fn a_run_that_was_not_all_priced_keeps_what_its_priced_calls_cost() {
        let mut task = record();
        assert_eq!(task.run_spend().micros(), Some(1200));
        let result = task.result.as_mut().unwrap();
        result.cost_micros = None;
        result.priced_micros = 900;
        let spend = task.run_spend();
        assert_eq!((spend.micros(), spend.priced_micros), (None, 900));
        assert!(spend.read);
        // Kept only while something was priced, and read back.
        let saved = serde_json::to_value(&task).unwrap();
        assert_eq!(saved["result"]["priced_micros"], 900);
        let back: TaskRecord = serde_json::from_value(saved).unwrap();
        assert_eq!(back.run_spend(), spend);
        let plain = serde_json::to_value(record()).unwrap();
        assert!(plain["result"].get("priced_micros").is_none());
        // A run that was launched and said nothing of its cost is unknown;
        // a task that never launched one cost nothing.
        task.result = None;
        let launched = task.run_spend();
        assert_eq!((launched.priced_micros, launched.unpriced), (0, true));
        task.run_id = None;
        assert_eq!(task.run_spend(), Spend::default());
    }

    #[test]
    fn only_a_task_known_never_to_have_launched_a_run_cost_nothing() {
        // The live run of 2026-11-11: each old agent creator the backend
        // refused at spawn has a failure as its result, no cost, and no
        // run. Known, and nothing.
        let mut task = record();
        task.run_id = None;
        task.status = TaskStatus::Failed {
            message: "the backend refused the request".to_string(),
        };
        task.result.as_mut().unwrap().cost_micros = None;
        // With no run id alone (a start whose answer was lost, one stopped
        // while being started, one PolyWright closed on): unknown.
        let unsure = task.run_spend();
        assert_eq!((unsure.priced_micros, unsure.unpriced), (0, true));
        task.never_launched = true;
        assert_eq!(task.run_spend(), Spend::default());
        assert_eq!(crate::spend::spend_words(&task.run_spend()), None);
        // Kept, and read back; left out while false.
        let saved = serde_json::to_value(&task).unwrap();
        assert_eq!(saved["never_launched"], true);
        let back: TaskRecord = serde_json::from_value(saved).unwrap();
        assert!(back.never_launched);
        assert!(
            serde_json::to_value(record())
                .unwrap()
                .get("never_launched")
                .is_none()
        );
        // What a result says of its cost is always kept: a whole cost, or
        // a priced part with the rest unknown.
        task.result.as_mut().unwrap().cost_micros = Some(300);
        assert_eq!(task.run_spend().micros(), Some(300));
        let result = task.result.as_mut().unwrap();
        result.cost_micros = None;
        result.priced_micros = 900;
        let part = task.run_spend();
        assert_eq!((part.priced_micros, part.unpriced), (900, true));
        task.never_launched = false;
        assert_eq!(task.run_spend(), part);
    }

    #[test]
    fn refused_submissions_are_kept_and_a_record_from_before_them_loads() {
        // Left out while nothing is known, and an older record loads empty.
        let mut saved = serde_json::to_value(record()).unwrap();
        assert!(saved.get("refused").is_none());
        let loaded: TaskRecord = serde_json::from_value(saved.clone()).unwrap();
        assert!(loaded.refused.is_empty());
        // Either half alone is kept.
        for (fields, keys) in [(vec!["files"], vec![]), (vec![], vec!["content"])] {
            saved["refused"] = serde_json::json!({"fields": fields, "keys": keys});
            let loaded: TaskRecord = serde_json::from_value(saved.clone()).unwrap();
            assert!(!loaded.refused.is_empty());
            let written = serde_json::to_value(&loaded).unwrap();
            assert_eq!(written["refused"], saved["refused"]);
        }
        saved["refused"] = serde_json::json!({});
        let loaded: TaskRecord = serde_json::from_value(saved).unwrap();
        assert!(loaded.refused.is_empty());
    }

    #[test]
    fn a_landing_counts_its_files_and_keeps_its_open_conflicts() {
        let mut record = record();
        assert_eq!(record.landed_files(), 0);
        assert!(record.open_conflicts().is_empty());
        let conflict = OpenConflict {
            path: "app.js".to_string(),
            binary: false,
            unresolved: Some("both rewrote the same function".to_string()),
            compare: "diff --git a/app.js b/app.js\n".to_string(),
            theirs: Some("theirs\n".to_string()),
            ours: Some("0123".to_string()),
        };
        record.disposition = TaskDisposition::NeedsYou;
        record.landing = Some(TaskLanding {
            files: vec!["a.css".to_string(), "b.css".to_string()],
            conflicts: vec![conflict.clone()],
            undoing: true,
            problem: Some("It couldn't land.".to_string()),
            details: Some("disk full".to_string()),
            fence: Some(vec!["a.css".to_string()]),
            unfenced: Some("the workspace could not be read".to_string()),
            items: None,
            edit: Some(FileEdit {
                path: "art/hero.png".to_string(),
                mime: "image/png".to_string(),
                handed: None,
            }),
            left_out: Some("Left out 1 generated file tied to the task's copy (a.o).".to_string()),
            hookup: Some(crate::hookup::HookedRun {
                agent: "frame-artist".to_string(),
                blueprint: "polywright-make-image".to_string(),
                outputs: [("image".to_string(), "frame".to_string())].into(),
                note_region: Some("note".to_string()),
                continued: 1,
                items: Vec::new(),
            }),
            floor: None,
        });
        record.resolves = Some(TaskId("task_0".to_string()));
        assert_eq!(record.landed_files(), 2);
        assert_eq!(record.open_conflicts(), [conflict]);
        let json = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<TaskRecord>(&json).unwrap(), record);
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(value["disposition"], "needs_you");
        assert_eq!(value["resolves"], "task_0");

        let quiet = TaskLanding {
            files: vec!["a.css".to_string()],
            ..TaskLanding::default()
        };
        let value = serde_json::to_value(&quiet).unwrap();
        assert_eq!(value, serde_json::json!({"files": ["a.css"]}));
        let minimal: OpenConflict = serde_json::from_str(r#"{"path":"x"}"#).unwrap();
        assert!(!minimal.binary && minimal.compare.is_empty());
        assert_eq!(
            (minimal.theirs, minimal.ours, minimal.unresolved),
            (None, None, None)
        );
        let choices: Vec<String> = [ConflictChoice::KeepMine, ConflictChoice::UseTheirs]
            .iter()
            .map(|choice| serde_json::to_string(choice).unwrap())
            .collect();
        assert_eq!(choices, [r#""keep_mine""#, r#""use_theirs""#]);
    }

    #[test]
    fn only_succeeded_failed_and_cancelled_are_terminal() {
        for (status, terminal) in every_status() {
            assert_eq!(status.is_terminal(), terminal, "{status:?}");
        }
    }

    #[test]
    fn statuses_are_tagged_by_state() {
        let json: Vec<String> = every_status()
            .iter()
            .map(|(status, _)| serde_json::to_string(status).unwrap())
            .collect();
        assert_eq!(
            json,
            [
                r#"{"state":"queued"}"#,
                r#"{"state":"starting"}"#,
                r#"{"state":"running","stage":"implement"}"#,
                r#"{"state":"needs_attention","reason":"approve npm install"}"#,
                r#"{"state":"succeeded"}"#,
                r#"{"state":"failed","message":"tests failed"}"#,
                r#"{"state":"cancelled"}"#,
            ]
        );
        let running: TaskStatus = serde_json::from_str(r#"{"state":"running"}"#).unwrap();
        assert_eq!(running, TaskStatus::Running { stage: None });
        assert_eq!(
            serde_json::to_string(&running).unwrap(),
            r#"{"state":"running"}"#
        );
    }

    #[test]
    fn task_records_round_trip() {
        let record = record();
        let json = serde_json::to_string_pretty(&record).unwrap();
        let back: TaskRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back, record);
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(value["base"], "0123abcd");
        assert_eq!(
            value["result"]["notes"],
            serde_json::json!(["the commit failed: hook rejected it"])
        );
    }

    #[test]
    fn a_record_written_before_bases_and_notes_still_loads() {
        let mut old = serde_json::to_value(record()).unwrap();
        let fields = old.as_object_mut().unwrap();
        fields.remove("base");
        fields["result"].as_object_mut().unwrap().remove("notes");
        let loaded: TaskRecord = serde_json::from_value(old).unwrap();
        assert_eq!(loaded.base, None);
        assert_eq!(loaded.result.as_ref().unwrap().notes, Vec::<String>::new());
        let mut expected = record();
        expected.base = None;
        expected.result.as_mut().unwrap().notes.clear();
        assert_eq!(loaded, expected);
    }

    #[test]
    fn a_record_without_a_base_or_notes_writes_neither() {
        let mut record = record();
        record.base = None;
        record.result.as_mut().unwrap().notes.clear();
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(value.get("base"), None);
        assert_eq!(value["result"].get("notes"), None);
    }

    #[test]
    fn a_minimal_record_takes_its_defaults() {
        let json = serde_json::json!({
            "id": "task_2",
            "specialist": "investigator",
            "title": "Look around",
            "instructions": "Find the entry point",
            "workdir": "/p",
            "created_at": "2024-01-01T00:00:00Z",
            "status": {"state": "queued"},
            "disposition": "pending",
        });
        let record: TaskRecord = serde_json::from_value(json).unwrap();
        assert_eq!(record.conversation, None);
        assert_eq!(record.constraints, Vec::<String>::new());
        assert_eq!(record.branch, None);
        assert_eq!(record.base, None);
        assert_eq!(record.run_id, None);
        assert_eq!(record.result, None);
        assert_eq!(record.disposition, TaskDisposition::Pending);
        assert_eq!(record.sub_agents, 0);
    }

    #[test]
    fn a_record_written_before_sub_agents_still_loads_with_none() {
        let mut old = serde_json::to_value(record()).unwrap();
        assert_eq!(old["sub_agents"], 2);
        old.as_object_mut().unwrap().remove("sub_agents");
        let loaded: TaskRecord = serde_json::from_value(old).unwrap();
        assert_eq!(loaded.sub_agents, 0);
    }

    #[test]
    fn calls_allowed_without_asking_are_kept_and_left_out_when_there_are_none() {
        let mut saved = serde_json::to_value(record()).unwrap();
        assert_eq!(
            saved["auto_approved"],
            serde_json::json!(["shell: npm test"])
        );
        saved.as_object_mut().unwrap().remove("auto_approved");
        let loaded: TaskRecord = serde_json::from_value(saved).unwrap();
        assert!(loaded.auto_approved.is_empty());
        let written = serde_json::to_value(&loaded).unwrap();
        assert!(written.get("auto_approved").is_none());
    }

    #[test]
    fn answers_say_whether_they_let_the_agent_go_ahead() {
        let cases = [
            (TaskAnswer::option(ALLOW_ONCE), true),
            (TaskAnswer::option(ALLOW_STEP), true),
            (TaskAnswer::option(ALLOW_TASK), true),
            (TaskAnswer::option(DENY), false),
            (
                TaskAnswer::Option {
                    id: DENY_WITH_NOTE.to_string(),
                    note: Some("tests only".to_string()),
                },
                false,
            ),
            (TaskAnswer::Allow { note: None }, true),
            (TaskAnswer::Deny { note: None }, false),
            (
                TaskAnswer::Choose {
                    option: "Use Postgres".to_string(),
                },
                true,
            ),
        ];
        for (answer, allows) in cases {
            assert_eq!(answer.allows(), allows, "{answer:?}");
            let json = serde_json::to_string(&answer).unwrap();
            assert_eq!(serde_json::from_str::<TaskAnswer>(&json).unwrap(), answer);
        }
        let choice = AnswerChoice::new(ALLOW_STEP, "Allow for this stage");
        assert_eq!(choice.id, "allow-stage");
        assert_eq!(choice.label, "Allow for this stage");
    }

    #[test]
    fn an_empty_result_has_no_files_and_no_cost() {
        let result: TaskResult = serde_json::from_str(r#"{"summary":"done"}"#).unwrap();
        assert_eq!(
            result,
            TaskResult {
                summary: "done".to_string(),
                ..TaskResult::default()
            }
        );
        assert_eq!(
            serde_json::to_string(&result).unwrap(),
            r#"{"summary":"done","changed_files":[],"artifacts":[]}"#
        );
    }

    #[test]
    fn outputs_and_an_item_plan_round_trip_and_stay_out_when_empty() {
        let mut record = record();
        let result = record.result.as_mut().unwrap();
        result.outputs = vec![RunOutput {
            name: "frame".to_string(),
            path: "image-1.png".to_string(),
            mime: "image/png".to_string(),
            sha256: Some("ab".repeat(32)),
            size: Some(1024),
            part: true,
        }];
        let key = |text: &str| ItemKey::parse(text).unwrap();
        record.landing = Some(TaskLanding {
            items: Some(ItemPlan {
                repairing: None,
                agent: "storyboard-artist".to_string(),
                produces: vec![KindRef {
                    kind: crate::kind::KindId::new("shot").unwrap(),
                    slot: Some("frame".to_string()),
                }],
                from: vec![key("character/mira")],
                target: Some(key("shot/opening")),
                slot: Some("frame".to_string()),
                count: None,
                prompt: "Draw the opening shot".to_string(),
                animation: None,
                pieces: None,
                makes: vec!["image/*".to_string()],
                passed_over: Some(PassedOver {
                    stage: "draw".to_string(),
                    asked_ms: 60_000,
                    gone: vec![("short-1".to_string(), 30_800)],
                    long: vec![("long-3".to_string(), 54_900)],
                    started: "long-2".to_string(),
                }),
            }),
            ..TaskLanding::default()
        });
        let json = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<TaskRecord>(&json).unwrap(), record);
        // What was passed over before a model making too much was kept
        // still loads, with none such.
        let passed = r#"{"stage":"s","asked_ms":1,"gone":[["a",2]],"started":"b"}"#;
        assert!(
            serde_json::from_str::<PassedOver>(passed)
                .unwrap()
                .long
                .is_empty()
        );
        // A plan saved before what was passed over was kept still loads.
        let old = r#"{"agent":"a","produces":[]}"#;
        assert_eq!(
            serde_json::from_str::<ItemPlan>(old).unwrap().passed_over,
            None
        );
        let bare: TaskResult = serde_json::from_str(r#"{"summary":"done"}"#).unwrap();
        assert_eq!(bare.outputs, vec![]);
        let plan: ItemPlan = serde_json::from_str(r#"{"agent":"a","produces":[]}"#).unwrap();
        assert_eq!(
            (plan.from, plan.target, plan.prompt, plan.makes),
            (vec![], None, String::new(), vec![])
        );
        let output: RunOutput =
            serde_json::from_str(r#"{"name":"n","path":"p","mime":"text/plain"}"#).unwrap();
        assert_eq!(
            serde_json::to_string(&output).unwrap(),
            r#"{"name":"n","path":"p","mime":"text/plain"}"#
        );
    }

    #[test]
    fn changes_and_dispositions_serialize_in_snake_case() {
        let changes: Vec<String> = [
            FileChange::Added,
            FileChange::Modified,
            FileChange::Deleted,
            FileChange::Other,
        ]
        .iter()
        .map(|change| serde_json::to_string(change).unwrap())
        .collect();
        assert_eq!(
            changes,
            [r#""added""#, r#""modified""#, r#""deleted""#, r#""other""#]
        );
        let dispositions: Vec<String> = [
            TaskDisposition::Pending,
            TaskDisposition::Applied,
            TaskDisposition::Discarded,
            TaskDisposition::Landed,
            TaskDisposition::Resolving,
            TaskDisposition::NeedsYou,
            TaskDisposition::Undone,
        ]
        .iter()
        .map(|disposition| serde_json::to_string(disposition).unwrap())
        .collect();
        assert_eq!(
            dispositions,
            [
                r#""pending""#,
                r#""applied""#,
                r#""discarded""#,
                r#""landed""#,
                r#""resolving""#,
                r#""needs_you""#,
                r#""undone""#,
            ]
        );
    }
}
