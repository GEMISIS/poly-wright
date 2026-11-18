//! Every GraphQL document PolyWright sends, and the shapes of their answers.
//!
//! Hand-written and kept to the fields PolyWright reads. A test validates each
//! document against Leviath's committed SDL (`tests/fixtures/leviath.graphql`),
//! so a renamed field fails the build here rather than a run in the field.
//! Enums carry an `Unknown` fallback, so a newer Leviath's new value reads as
//! "something PolyWright has no name for" rather than as a broken answer.

use polywright_core::AnswerChoice;
use serde::Deserialize;
use serde_json::Value;

/// The readiness probe: the server's capabilities, the daemon behind it, and
/// the fields of each type [`REQUIRED_FIELDS`] and [`RETIRED_FIELDS`] name,
/// each under its own name.
pub const PROBE: &str = "query PolywrightProbe {
  config { server { apiVersion capabilities } }
  daemon { reachable version build restartAdvised }
  ModelPricingOutput: __type(name: \"ModelPricingOutput\") { fields { name } }
  CatalogModelOutput: __type(name: \"CatalogModelOutput\") { fields { name } }
  RunTreeStatusOutput: __type(name: \"RunTreeStatusOutput\") { fields { name } }
  ConfigOutput: __type(name: \"ConfigOutput\") { fields { name } }
  OutputShapeOutput: __type(name: \"OutputShapeOutput\") { fields { name } }
  BlueprintOutput: __type(name: \"BlueprintOutput\") { fields { name } }
  Mutation: __type(name: \"Mutation\") { fields { name } }
  RoutingConfigOutput: __type(name: \"RoutingConfigOutput\") { fields { name } }
}";

/// The fields PolyWright reads that the oldest Leviath it works with
/// introduced, by type: media unit prices, catalog prices, a run tree's
/// spend, the names of the stored tool secrets, and a stage's
/// validator tool.
pub const REQUIRED_FIELDS: [(&str, &str); 5] = [
    ("ModelPricingOutput", "unit"),
    ("CatalogModelOutput", "pricing"),
    ("RunTreeStatusOutput", "cost"),
    ("ConfigOutput", "toolCredentials"),
    ("OutputShapeOutput", "validatorTool"),
];

/// The fields a Leviath PolyWright works with no longer serves, by type,
/// each with what it means in words. `RoutingConfigOutput.defaultProvider`
/// went when Leviath made `provider_order` its one routing setting
/// (Leviath #1099, #1101): PolyWright adds a provider to an empty order as
/// the whole order, which an older `lev` reads as overriding its default
/// provider, so a working default would silently stop serving. PolyWright
/// runs whichever `lev` the user has (`POLYWRIGHT_LEV`, the running
/// daemon's, the login shell's), never one it installed, so an older one is
/// refused as outdated rather than driven with the newer rule.
pub const RETIRED_FIELDS: [(&str, &str, &str); 1] = [(
    "RoutingConfigOutput",
    "defaultProvider",
    "its provider routing still has `default_provider`, which newer Leviath \
     replaced with `provider_order` alone",
)];

/// The fields installing PolyWright's own agents as blueprints needs, by
/// type: a blueprint's digest and version, and the mutations that install
/// and replace one. Optional: a Leviath without them runs every task's
/// graph inline, as PolyWright always did.
pub const BLUEPRINT_FIELDS: [(&str, &str); 4] = [
    ("BlueprintOutput", "digest"),
    ("BlueprintOutput", "version"),
    ("Mutation", "createBlueprint"),
    ("Mutation", "updateBlueprint"),
];

/// Start a run.
pub const SPAWN: &str = "mutation PolywrightSpawn($request: SpawnRunRequest!) {
  spawnRun(request: $request) {
    __typename
    ... on SpawnedOutput { runId warnings { path code message hint } run { status } }
    ... on SpawnRejectedOutput { issues { path code message hint } }
  }
}";

/// A run as it stands, and the runs below it that are still going
/// (`$below`, [`crate::inputs::running_below`]).
pub const RUN: &str = "query PolywrightRun($id: ID!, $below: RunInput!) {
  run(id: $id) {
    id status error title acceptsMessages
    currentStage { name }
    waitReason { reason remedy needsAPerson }
    openInteraction {
      id kind prompt options toolName
      answerOptions { id label }
      toolCall { toolName rawArguments }
    }
  }
  below: runs(filter: $below, first: 200) {
    total
    results {
      id
      openInteraction {
        id kind prompt options toolName
        answerOptions { id label }
        toolCall { toolName rawArguments }
      }
    }
  }
}";

/// A finished run's answer, artifacts and cost, and the parts its media
/// stages made into PolyWright's region for them
/// ([`MADE_REGION`](polywright_core::task::MADE_REGION)).
pub const RESULT: &str = "query PolywrightResult($id: ID!) {
  run(id: $id) {
    id status error
    finalOutput { content }
    artifacts { results { name path mimeType sha256 size } }
    made: blobs(filter: { regions: { has: \"made\" } }, first: 100) {
      results { name sha256 mimeType size }
    }
    cost { costUsd }
    tree: treeStatus { cost { costUsd } }
  }
}";

/// Cancel a run.
pub const CANCEL: &str = "mutation PolywrightCancel($id: ID!) {
  cancelRun(request: { id: $id }) { run { id status } warnings }
}";

/// Answer a run's question.
pub const ANSWER: &str = "mutation PolywrightAnswer($request: AnswerInteractionRequest!) {
  answerInteraction(request: $request) { interactionId outcome }
}";

/// The frames of one task's runs and of every run below them, its
/// specialist's sub-agents, as they spawn. `$since` and `$serverInstance`
/// resume a stream: the frames the server kept past `$since` come first.
/// A spawn carries the work item a fan-out worker runs, read once, here,
/// and never in the polled tree, because it opens the run's file.
pub const EVENTS: &str = "subscription PolywrightEvents(
  $filter: RunInput
  $types: [RunEventType!]
  $since: BigInt
  $serverInstance: ID
) {
  runEvents(
    filter: $filter
    types: $types
    includeDescendants: true
    since: $since
    serverInstance: $serverInstance
  ) {
    __typename
    ... on Event { seq }
    ... on SubscriptionOpenedEvent { serverInstance }
    ... on RunSpawnedEvent {
      runId parentId blueprintName at
      run { spec { placement { workItem } } }
    }
    ... on RunStatusChangedEvent {
      runId status stage title
      waitReason { reason remedy needsAPerson }
    }
    ... on StageTransitionedEvent { runId from to }
    ... on ToolCallStartedEvent { runId tool arguments }
    ... on ToolCallFinishedEvent { runId tool ok summary }
    ... on InteractionOpenedEvent {
      runId
      interaction {
        id kind prompt options toolName
        answerOptions { id label }
        toolCall { toolName rawArguments }
      }
    }
    ... on InteractionSettledEvent { runId settled: interaction { id } }
    ... on RunCompletedEvent { runId status error at }
    ... on DaemonLinkChangedEvent { connected restarted restartAdvised }
    ... on EventsDroppedEvent { count }
  }
}";

/// The frame types [`EVENTS`] asks for. The link, lost-events and opening
/// frames arrive whatever this says.
pub const EVENT_TYPES: [&str; 8] = [
    "RUN_SPAWNED",
    "RUN_STATUS_CHANGED",
    "STAGE_TRANSITIONED",
    "TOOL_CALL_STARTED",
    "TOOL_CALL_FINISHED",
    "INTERACTION_OPENED",
    "INTERACTION_SETTLED",
    "RUN_COMPLETED",
];

/// The capability that says `POST /graphql` exists.
pub const CAP_GRAPHQL: &str = "graphql";
/// The capability that says `/ws/graphql` exists.
pub const CAP_SUBSCRIPTIONS: &str = "graphql.subscriptions";
/// The capability that says a spawn sent again under its
/// `delivery.idempotencyKey` starts nothing new.
pub const CAP_IDEMPOTENCY: &str = "spawn.idempotency";

/// Where a run stands, in Leviath's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunStatus {
    /// Spawned, not yet running.
    Starting,
    /// Moving.
    Running,
    /// Parked on a person, or on its children.
    WaitingInput,
    /// Paused with `lev pause`.
    Paused,
    /// Finished.
    Complete,
    /// Finished, still taking messages.
    CompleteInteractive,
    /// Failed.
    Error,
    /// Stopped from outside.
    Cancelled,
    /// A state this build has no name for.
    #[serde(other)]
    Unknown,
}

impl RunStatus {
    /// Whether the run can no longer change.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            RunStatus::Complete
                | RunStatus::CompleteInteractive
                | RunStatus::Error
                | RunStatus::Cancelled
        )
    }
}

/// Why a run is parked.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitReason {
    /// The kind of wait, such as `TOOL_APPROVAL` or `CHILDREN`.
    pub reason: String,
    /// What to do about it, when Leviath knows.
    pub remedy: Option<String>,
    /// Whether a person has to act.
    pub needs_a_person: bool,
}

/// What kind of answer a question takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AskKind {
    /// Words.
    FreeText,
    /// One of the options.
    MultipleChoice,
    /// Yes or no.
    Confirm,
    /// May a tool run?
    ToolApproval,
    /// An edited document.
    EditText,
    /// A kind this build has no name for.
    #[serde(other)]
    Unknown,
}

/// The call a tool approval is about.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallData {
    /// The tool.
    pub tool_name: String,
    /// Its arguments, as the model wrote them.
    #[serde(default)]
    pub raw_arguments: Value,
}

/// A question a run put to a person.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    /// The id an answer is sent against.
    pub id: String,
    /// What kind of answer it takes.
    pub kind: AskKind,
    /// The question.
    pub prompt: String,
    /// The options, for a multiple-choice question.
    #[serde(default)]
    pub options: Vec<String>,
    /// Every answer it offers, by word, in its own order: `allow`,
    /// `allow-stage`, `allow-run`, `deny` and `deny-feedback` for an
    /// approval. Empty for a question answered in words.
    #[serde(default)]
    pub answer_options: Vec<AnswerChoice>,
    /// The tool, for an approval.
    pub tool_name: Option<String>,
    /// The call, for an approval that is still open.
    pub tool_call: Option<ToolCallData>,
}

/// A settled question, by id.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Settled {
    /// The id it was asked under.
    pub id: String,
}

/// A stage, by name.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StageName {
    /// Its name.
    pub name: String,
}

/// A run as [`RUN`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunState {
    /// Its id.
    pub id: String,
    /// Where it stands.
    pub status: RunStatus,
    /// What went wrong, when it failed.
    pub error: Option<String>,
    /// Its title, once it has one.
    pub title: Option<String>,
    /// Whether a message reaches it where it stands now; `None` when
    /// Leviath cannot say, which is not a no.
    #[serde(default)]
    pub accepts_messages: Option<bool>,
    /// The stage it is in.
    pub current_stage: Option<StageName>,
    /// Why it is parked, when it is.
    pub wait_reason: Option<WaitReason>,
    /// The question it is waiting on, when it is.
    pub open_interaction: Option<Ask>,
}

/// A run below a task's, by id, with the question it waits on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunId {
    /// Its id.
    pub id: String,
    /// The question it is parked on, when it is: a sub-agent's request
    /// learned on a re-read, when no frame told of it (polling, frames
    /// lost, a watcher started again).
    #[serde(default)]
    pub open_interaction: Option<Ask>,
}

/// The runs below a run that are still going, as [`RUN`] reads them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Below {
    /// How many there are, on every page.
    pub total: u32,
    /// The first page of them.
    pub results: Vec<RunId>,
}

/// `{ run, below }` from [`RUN`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunData {
    /// The run, or `None` when there is no such run.
    pub run: Option<RunState>,
    /// The runs below it still going; `None` from an answer without them.
    #[serde(default)]
    pub below: Option<Below>,
}

/// A finished run's answer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FinalOutput {
    /// The answer itself.
    pub content: String,
}

/// A file a run handed back.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    /// What it called it.
    pub name: String,
    /// Where it wrote it, relative to its working directory.
    pub path: String,
    /// Its declared mime type; empty from an answer without one.
    #[serde(default)]
    pub mime_type: String,
    /// Its SHA-256, when Leviath computed it.
    #[serde(default)]
    pub sha256: Option<String>,
    /// Its size in bytes, when Leviath knows it.
    #[serde(default)]
    pub size: Option<u64>,
}

/// A page of artifacts.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Artifacts {
    /// The artifacts.
    pub results: Vec<Artifact>,
}

/// A part a run's context holds.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPart {
    /// The name its context gave it, when it has one.
    #[serde(default)]
    pub name: Option<String>,
    /// Its SHA-256, which is how its bytes are fetched.
    pub sha256: String,
    /// Its mime type.
    pub mime_type: String,
    /// Its size in bytes.
    #[serde(default)]
    pub size: Option<u64>,
}

/// A page of stored parts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct StoredParts {
    /// The parts.
    pub results: Vec<StoredPart>,
}

/// What a run cost.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cost {
    /// In dollars, as a decimal string; `None` when the cost of some call is
    /// unknown.
    pub cost_usd: Option<String>,
    /// What the priced calls cost, in dollars, kept while `cost_usd` is
    /// `None`; `None` from an answer without it.
    #[serde(default)]
    pub cost_priced_usd: Option<String>,
    /// How many calls have a cost nobody could learn. A call still in
    /// flight is not one of them: it has no cost yet, not an unknown one.
    #[serde(default)]
    pub unknown_calls: u32,
}

impl Cost {
    /// Whether some call's cost is unknown, so what the run cost is at
    /// least the priced part. Leviath leaves the whole cost out exactly
    /// when that is so; `unknown_calls` says it too, for an answer that
    /// carries the count and not the total.
    pub fn is_unknown(&self) -> bool {
        self.cost_usd.is_none() || self.unknown_calls > 0
    }
}

/// Where a run sits, as far as PolyWright reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    /// For a fan-out worker, the id of the work item it runs.
    #[serde(default)]
    pub work_item: Option<String>,
}

/// A run as it was resolved, which never changes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Spec {
    /// Where it sits.
    pub placement: Placement,
}

/// A run, by its spec alone.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Specced {
    /// Its spec; `None` for a run with no run file yet.
    #[serde(default)]
    pub spec: Option<Spec>,
}

impl Specced {
    /// The work item it runs, when it is a fan-out worker.
    pub fn work_item(&self) -> Option<&str> {
        let placement = &self.spec.as_ref()?.placement;
        placement
            .work_item
            .as_deref()
            .filter(|item| !item.is_empty())
    }
}

/// A run as [`RESULT`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    /// Its id.
    pub id: String,
    /// How it ended.
    pub status: RunStatus,
    /// What went wrong, when it failed.
    pub error: Option<String>,
    /// Its answer, when it gave one.
    pub final_output: Option<FinalOutput>,
    /// The files it handed back.
    pub artifacts: Artifacts,
    /// The parts its media stages made into
    /// [`MADE_REGION`](polywright_core::task::MADE_REGION); none from an
    /// answer without them.
    #[serde(default)]
    pub made: StoredParts,
    /// What it cost.
    pub cost: Cost,
    /// What it and every run below it cost: a fan-out's workers are runs
    /// of their own. `None` from an answer without it.
    #[serde(default)]
    pub tree: Option<TreeCost>,
}

/// What a run's whole tree cost.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TreeCost {
    /// The run and every run below it.
    pub cost: Cost,
}

/// `{ run }` from [`RESULT`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ResultData {
    /// The run, or `None` when there is no such run.
    pub run: Option<RunResult>,
}

/// One problem with a spawn request.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Issue {
    /// Where in the request.
    pub path: String,
    /// Its code, such as `UNKNOWN`.
    pub code: String,
    /// What is wrong.
    pub message: String,
    /// How to fix it, when Leviath knows.
    pub hint: Option<String>,
}

impl Issue {
    /// The issue in one line.
    pub fn describe(&self) -> String {
        let place = match self.path.is_empty() {
            true => String::new(),
            false => format!("{}: ", self.path),
        };
        match &self.hint {
            Some(hint) => format!("{place}{} ({hint})", self.message),
            None => format!("{place}{}", self.message),
        }
    }
}

/// A run's status, alone.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StatusOnly {
    /// Where it stands.
    pub status: RunStatus,
}

/// What `spawnRun` answered.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
pub enum SpawnOutcome {
    /// It started.
    SpawnedOutput {
        /// The run's id.
        run_id: String,
        /// Stages it may never leave.
        warnings: Vec<Issue>,
        /// The run, once its record exists.
        run: Option<StatusOnly>,
    },
    /// It was refused.
    SpawnRejectedOutput {
        /// Why.
        issues: Vec<Issue>,
    },
}

/// `{ spawnRun }`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnData {
    /// The answer.
    pub spawn_run: SpawnOutcome,
}

/// What `answerInteraction` answered.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answered {
    /// `ACCEPTED`, or `ALREADY_SETTLED` when nothing open carries that id.
    pub outcome: String,
}

/// `{ answerInteraction }`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnswerData {
    /// The answer.
    pub answer_interaction: Answered,
}

/// The server half of [`PROBE`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    /// The API version it speaks.
    pub api_version: String,
    /// What it can do.
    pub capabilities: Vec<String>,
}

/// `config` in [`PROBE`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ConfigInfo {
    /// The server.
    pub server: ServerInfo,
}

/// `daemon` in [`PROBE`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaemonInfo {
    /// Whether the server hears the daemon right now.
    pub reachable: bool,
    /// The daemon's version.
    pub version: Option<String>,
    /// The daemon's build.
    pub build: Option<String>,
    /// Set when the daemon and the server run different code.
    pub restart_advised: Option<String>,
}

/// What [`PROBE`] answered.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProbeData {
    /// The server's configuration.
    pub config: ConfigInfo,
    /// The daemon.
    pub daemon: DaemonInfo,
    /// The types the probe asked about, by name; `None` for one the schema
    /// does not have.
    #[serde(flatten)]
    pub types: std::collections::BTreeMap<String, Option<TypeShape>>,
}

impl ProbeData {
    /// Whether the server serves every one of [`BLUEPRINT_FIELDS`].
    pub fn keeps_blueprints(&self) -> bool {
        BLUEPRINT_FIELDS
            .iter()
            .all(|(ty, field)| self.has_field(ty, field))
    }

    /// Whether the served type `ty` has a field `field`.
    pub fn has_field(&self, ty: &str, field: &str) -> bool {
        self.types
            .get(ty)
            .and_then(Option::as_ref)
            .is_some_and(|shape| shape.has(field))
    }
}

/// A type as introspection describes it: its fields.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TypeShape {
    /// Its fields; none for a type that has none.
    #[serde(default)]
    pub fields: Vec<Named>,
    /// An input type's fields; none for a type that is not one, or was not
    /// asked for them.
    #[serde(default, rename = "inputFields")]
    pub input_fields: Vec<Named>,
}

impl TypeShape {
    /// Whether it has the field, or input field, `name`.
    pub fn has(&self, name: &str) -> bool {
        self.fields
            .iter()
            .chain(&self.input_fields)
            .any(|known| known.name == name)
    }
}

/// Anything introspection names.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Named {
    /// The name.
    pub name: String,
}

/// One frame of [`EVENTS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
pub enum Frame {
    /// The subscription is live.
    SubscriptionOpenedEvent {
        /// The number of the last frame before it, or the `since` it
        /// resumed from.
        #[serde(default)]
        seq: u64,
        /// The server process numbering the frames.
        #[serde(default)]
        server_instance: String,
    },
    /// A run started: the task's own, or one spawned below it.
    RunSpawnedEvent {
        /// The run.
        run_id: String,
        /// The run that spawned it; `None` at the root.
        parent_id: Option<String>,
        /// The graph it runs, by name.
        #[serde(default)]
        blueprint_name: String,
        /// When it was sent, in unix seconds.
        #[serde(default)]
        at: Option<u64>,
        /// The run, for what its spec says; `None` once it is deleted.
        #[serde(default)]
        run: Option<Specced>,
    },
    /// A run's status changed.
    RunStatusChangedEvent {
        /// The run.
        run_id: String,
        /// Where it stands now.
        status: RunStatus,
        /// The stage it is in.
        stage: String,
        /// Why it is parked, when it is.
        wait_reason: Option<WaitReason>,
        /// Its title, once it has one.
        #[serde(default)]
        title: Option<String>,
    },
    /// A run moved to another stage.
    StageTransitionedEvent {
        /// The run.
        run_id: String,
        /// The stage it left.
        from: String,
        /// The stage it entered.
        to: String,
    },
    /// A tool call started.
    ToolCallStartedEvent {
        /// The run.
        run_id: String,
        /// The tool.
        tool: String,
        /// What the model sent it, as an object cut to fit 4 KiB.
        arguments: Value,
    },
    /// A tool call finished.
    ToolCallFinishedEvent {
        /// The run.
        run_id: String,
        /// The tool.
        tool: String,
        /// Whether it took effect.
        ok: bool,
        /// Its result, on one line.
        summary: String,
    },
    /// A run asked a person something.
    InteractionOpenedEvent {
        /// The run.
        run_id: String,
        /// The question, when this build can read it.
        interaction: Option<Ask>,
    },
    /// A question a run asked was settled: answered, here or anywhere
    /// else, timed out, or cancelled.
    InteractionSettledEvent {
        /// The run.
        run_id: String,
        /// The question.
        settled: Settled,
    },
    /// A run finished.
    RunCompletedEvent {
        /// The run.
        run_id: String,
        /// How it ended.
        status: RunStatus,
        /// What went wrong, when it failed.
        error: Option<String>,
        /// When it was sent, in unix seconds.
        #[serde(default)]
        at: Option<u64>,
    },
    /// The server's link to the daemon changed.
    DaemonLinkChangedEvent {
        /// Whether the server hears the daemon now.
        connected: bool,
        /// Whether the daemon is a new process.
        restarted: bool,
        /// Set when the daemon and the server run different code.
        restart_advised: Option<String>,
    },
    /// Frames went past unread.
    EventsDroppedEvent {
        /// At most how many.
        count: u64,
    },
    /// A frame this build has no name for.
    #[serde(other)]
    Other,
}

/// Where a stream of frames got to, to resume it from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resume {
    /// The number of the last frame read.
    pub seq: u64,
    /// The server process that numbered it.
    pub server_instance: String,
}

/// The number a frame's `data` carries, when it carries one.
pub fn frame_seq(data: &Value) -> Option<u64> {
    data.get("runEvents")?.get("seq")?.as_u64()
}

/// `{ runEvents }`: one frame's `data`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventData {
    /// The frame.
    pub run_events: Frame,
}

#[cfg(test)]
#[path = "ops_tests.rs"]
mod tests;
