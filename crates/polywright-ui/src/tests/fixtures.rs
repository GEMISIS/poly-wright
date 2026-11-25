//! Domain values for tests: messages, questions, tasks, decisions, setup
//! reports and views, with fixed times so assertions are exact.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use polywright_core::capability::ProviderAuth;
use polywright_core::conversation::{Message, MessageContent, Question, QuestionOption, Role};
use polywright_core::decision::{
    AutonomyLevel, DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::landing::{FileChange, LandRecord};
use polywright_core::launcher::UserSetup;
use polywright_core::panel::PanelStorage;
use polywright_core::settings::ONBOARDING_VERSION;
use polywright_core::setup::{
    BackendStatus, KeyOrigin, ProviderCredential, ProviderPreference, ProviderReport, SetupReport,
    SpecialistStanding,
};
use polywright_core::task::{OpenConflict, TaskDisposition, TaskLanding, TaskRecord, TaskResult};
use polywright_core::workspace::ViewSpec;
use polywright_core::{ConversationId, DecisionId, MessageId, QuestionId, TaskId, TaskStatus};

/// `secs` after the Unix epoch.
pub(crate) fn time(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
}

/// The conversation most tests use.
pub(crate) fn conv() -> ConversationId {
    ConversationId("conv_1".to_string())
}

/// One call of PolyWright's own that cost `micros`, or that nothing priced.
pub(crate) fn call(micros: Option<u64>) -> polywright_core::spend::CallSpend {
    polywright_core::spend::CallSpend {
        priced_micros: micros.unwrap_or(0),
        calls: 1,
        unpriced: micros.is_none(),
    }
}

/// The calls of PolyWright's own made in [`conv`].
pub(crate) fn in_conv() -> polywright_core::spend::CallFor {
    polywright_core::spend::CallFor::Conversation(conv())
}

/// A message from `role` at `secs`.
pub(crate) fn message_at(role: Role, content: MessageContent, secs: u64) -> Message {
    Message {
        id: MessageId::generate(),
        role,
        author: None,
        panel: None,
        attachments: Vec::new(),
        file: None,
        at: time(secs).into(),
        content,
    }
}

/// A message from `role`.
pub(crate) fn message(role: Role, content: MessageContent) -> Message {
    message_at(role, content, 0)
}

/// A text message from `role`.
pub(crate) fn text(role: Role, text: &str) -> Message {
    message(
        role,
        MessageContent::Text {
            text: text.to_string(),
        },
    )
}

/// A question with two options, the first recommended, a free-text answer
/// allowed, and a one-way door.
pub(crate) fn question(id: &str) -> Question {
    Question {
        id: QuestionId(id.to_string()),
        prompt: "Which theme should it follow?".to_string(),
        options: vec![
            QuestionOption {
                label: "Follow the system".to_string(),
                description: "Uses the OS setting".to_string(),
            },
            QuestionOption {
                label: "Own toggle".to_string(),
                description: String::new(),
            },
        ],
        recommended: Some(0),
        allow_free_text: true,
        long_answer: false,
        door: Door::OneWay,
        category: DecisionCategory::Design,
        impact: Impact::High,
    }
}

/// A task record by the `coder`, created at `secs`.
pub(crate) fn task_at(id: &str, title: &str, status: TaskStatus, secs: u64) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: Some(conv()),
        specialist: "coder".to_string(),
        title: title.to_string(),
        instructions: "Do it".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from("/work/task"),
        branch: None,
        base: None,
        created_at: time(secs).into(),
        status,
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

/// A finished task whose changes landed in `files`.
pub(crate) fn landed_task(id: &str, title: &str, files: &[&str]) -> TaskRecord {
    TaskRecord {
        disposition: TaskDisposition::Landed,
        landing: Some(TaskLanding {
            files: files.iter().map(ToString::to_string).collect(),
            ..TaskLanding::default()
        }),
        ..finished_task(id, title)
    }
}

/// A finished task with `conflicts` still to settle, landed in `files`
/// otherwise, standing as `disposition` says.
pub(crate) fn conflicted_task(
    id: &str,
    title: &str,
    disposition: TaskDisposition,
    conflicts: Vec<OpenConflict>,
) -> TaskRecord {
    TaskRecord {
        disposition,
        landing: Some(TaskLanding {
            files: vec!["src/app.css".to_string()],
            conflicts,
            ..TaskLanding::default()
        }),
        ..finished_task(id, title)
    }
}

/// A file both a task and the user changed: waiting for the user, with the
/// resolver's reason `why`, or with the resolver while `why` is `None`.
pub(crate) fn open_conflict(path: &str, why: Option<&str>) -> OpenConflict {
    OpenConflict {
        path: path.to_string(),
        binary: false,
        unresolved: why.map(str::to_string),
        compare: format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,2 +1,2 @@\n \
             <div class=\"app\">\n-  <Header compact />\n+  <Header sticky />\n"
        ),
        theirs: Some("theirs\n".to_string()),
        ours: Some("0123".to_string()),
    }
}

/// What the history says task `id` landed, at `secs`.
pub(crate) fn land_record(id: &str, secs: u64, files: &[&str]) -> LandRecord {
    LandRecord {
        task: TaskId(id.to_string()),
        at: time(secs).into(),
        files: files
            .iter()
            .enumerate()
            .map(|(index, path)| match index % 3 {
                0 => FileChange::Modified(path.to_string()),
                1 => FileChange::Added(path.to_string()),
                _ => FileChange::Deleted(path.to_string()),
            })
            .collect(),
        undone: false,
    }
}

/// A task record by the `coder`.
pub(crate) fn task(id: &str, title: &str, status: TaskStatus) -> TaskRecord {
    task_at(id, title, status, 0)
}

/// A finished task with a result.
pub(crate) fn finished_task(id: &str, title: &str) -> TaskRecord {
    TaskRecord {
        result: Some(TaskResult {
            summary: "Added the variables.".to_string(),
            changed_files: Vec::new(),
            artifacts: Vec::new(),
            cost_micros: None,
            priced_micros: 0,
            notes: Vec::new(),
            outputs: Vec::new(),
            areas: Vec::new(),
            report: None,
        }),
        ..task(id, title, TaskStatus::Succeeded)
    }
}

/// An accepted two-way decision the agent made at `secs`.
pub(crate) fn decision(id: &str, summary: &str, secs: u64) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId(id.to_string()),
        at: time(secs).into(),
        conversation: Some(conv()),
        task: None,
        summary: summary.to_string(),
        choice: "Keep it".to_string(),
        rationale: "Easy to change.".to_string(),
        door: Door::TwoWay,
        category: DecisionCategory::Design,
        impact: Impact::Low,
        decided_by: DecidedBy::Agent,
        status: DecisionStatus::Accepted,
        revert: Some("Ask for another".to_string()),
    }
}

/// Nothing set up for a provider.
pub(crate) fn not_connected() -> ProviderCredential {
    ProviderCredential::Missing {
        detail: "Add a key in Settings.".to_string(),
    }
}

/// A key found in Leviath's own store.
pub(crate) fn stored_key() -> ProviderCredential {
    ProviderCredential::Key {
        origin: KeyOrigin::LeviathKeychain,
    }
}

/// A ChatGPT sign-in, with its account and plan.
pub(crate) fn signed_in() -> ProviderCredential {
    ProviderCredential::Grant {
        account: Some("me@example.com".to_string()),
        plan: Some("Plus".to_string()),
    }
}

/// OpenRouter's row, in `state`, the default provider.
pub(crate) fn openrouter_row(state: ProviderCredential) -> ProviderReport {
    ProviderReport {
        id: "openrouter".to_string(),
        name: "OpenRouter".to_string(),
        auth: ProviderAuth::ApiKey,
        state,
        is_default: true,
        is_ready_for_specialists: false,
    }
}

/// ChatGPT's row, in `state`.
pub(crate) fn codex_row(state: ProviderCredential) -> ProviderReport {
    ProviderReport {
        id: "codex".to_string(),
        name: "ChatGPT (OpenAI)".to_string(),
        auth: ProviderAuth::SignIn,
        state,
        is_default: false,
        is_ready_for_specialists: false,
    }
}

/// Both shown providers: OpenRouter in `openrouter`, ChatGPT in `codex`.
pub(crate) fn provider_rows(
    openrouter: ProviderCredential,
    codex: ProviderCredential,
) -> Vec<ProviderReport> {
    vec![openrouter_row(openrouter), codex_row(codex)]
}

/// OpenRouter connected, while Leviath prefers Anthropic and leaves it out.
pub(crate) fn openrouter_left_out() -> SpecialistStanding {
    SpecialistStanding {
        provider: "openrouter".to_string(),
        name: "OpenRouter".to_string(),
        standing: ProviderPreference::LeftOut {
            preference: vec!["anthropic".to_string()],
        },
    }
}

/// An xAI key the user gave Leviath themselves, which the provider order
/// leaves out (the owner's config, 2026-11-10): not one of PolyWright's
/// providers, named as Leviath names it.
pub(crate) fn xai_left_out() -> SpecialistStanding {
    SpecialistStanding {
        provider: "xai".to_string(),
        name: "xAI".to_string(),
        standing: ProviderPreference::LeftOut {
            preference: ["openrouter", "anthropic", "openai", "google", "codex"]
                .map(String::from)
                .to_vec(),
        },
    }
}

/// A setup report with nothing missing: an OpenRouter key from Leviath.
pub(crate) fn ready_report() -> SetupReport {
    SetupReport {
        backend: BackendStatus::Ready {
            version: "lev 0.6.4".to_string(),
        },
        model_override: None,
        project_state: true,
        git_repo: true,
        show_version_control: true,
        git_note: None,
        autonomy: AutonomyLevel::Balanced,
        autonomy_from_project: false,
        default_autonomy: AutonomyLevel::Balanced,
        run_without_asking: false,
        panel_storage: PanelStorage::Committed,
        commit_landed: false,
        connected: true,
        providers: provider_rows(stored_key(), not_connected()),
        default_provider: "openrouter".to_string(),
        specialists: Vec::new(),
    }
}

/// What the user has set up when nothing is missing and first-run setup
/// is done.
pub(crate) fn ready_user() -> UserSetup {
    let report = ready_report();
    UserSetup {
        task_runner: report.backend,
        autonomy: AutonomyLevel::Balanced,
        run_without_asking: false,
        onboarding: Some(ONBOARDING_VERSION),
        connected: true,
        providers: report.providers,
        default_provider: "openrouter".to_string(),
        specialists: Vec::new(),
    }
}

/// What a new user has: nothing connected, the task runner not checked,
/// and first-run setup to do.
pub(crate) fn new_user() -> UserSetup {
    UserSetup {
        connected: false,
        providers: provider_rows(not_connected(), not_connected()),
        task_runner: BackendStatus::Unknown,
        onboarding: None,
        ..ready_user()
    }
}

/// A setup report with everything missing.
pub(crate) fn missing_report() -> SetupReport {
    SetupReport {
        backend: BackendStatus::NotInstalled {
            hint: "Install lev.".to_string(),
        },
        project_state: false,
        git_repo: false,
        connected: false,
        providers: provider_rows(not_connected(), not_connected()),
        ..ready_report()
    }
}

/// A small panel document: one line of text.
pub(crate) const TODO_VIEW: &str = r#"{"pipeui": 1, "id": "todos", "title": "Todos",
 "ui": {"kind": "text", "text": "Open todos"}}"#;

/// A generated view of `document`.
pub(crate) fn view(id: &str, title: &str, document: &str, accepted: bool) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: title.to_string(),
        description: "Made for tests".to_string(),
        doc: document.parse().expect("a JSON document"),
        accepted,
        storage: PanelStorage::Committed,
        error: None,
    }
}

/// A need to read 3D models in OBJ files.
pub(crate) fn obj_need() -> polywright_core::capability::ContentNeed {
    polywright_core::capability::ContentNeed {
        purpose: None,
        mime: "model/obj".to_string(),
        direction: polywright_core::capability::Direction::Read,
        why: "it reads the meshes".to_string(),
    }
}

/// The graph of the mesh checker the agent creator designs in tests: it
/// reads files freely, and edits them and runs commands only with approval.
pub(crate) const MESH_GRAPH: &str = r#"{
  "entry": "check",
  "tool_permissions": {"read_file": "allow", "edit_file": "ask", "shell": "ask"},
  "stages": [
    {"name": "check", "tools": ["read_file", "list_dir", "context_read"]},
    {"name": "fix", "tools": ["edit_file", "shell", "submit_output"]}
  ]
}"#;

/// The mesh checker the agent creator designs in tests, which needs a model
/// that reads OBJ files.
pub(crate) fn mesh_specialist() -> polywright_core::specialist::ProjectSpecialist {
    polywright_core::specialist::ProjectSpecialist {
        schema: polywright_core::specialist::SPECIALIST_SCHEMA,
        id: "mesh-checker".to_string(),
        name: "Mesh checker".to_string(),
        description: "Checks 3D models for holes and flipped faces.".to_string(),
        read_only: false,
        focus: None,
        needs: vec![obj_need()],
        regions: Vec::new(),
        model_reason: String::new(),
        route: Some(polywright_core::capability::ModelRoute {
            provider: "openai".to_string(),
            model: "gpt-4o".to_string(),
        }),
        graph: MESH_GRAPH.parse().expect("a JSON graph"),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: time(1_700_000_000).into(),
        consumes: Vec::new(),
        produces: Vec::new(),
    }
}

/// A two-stage agent that briefs a video, then makes it: the brief gated
/// on its region, with a way on when briefing runs out of turns.
pub(crate) const VIDEO_GRAPH: &str = r#"{
  "entry": "brief",
  "tool_permissions": {"read_file": "allow", "write_file": "deny", "shell": "deny"},
  "edges": [
    {"name": "to_generate", "from": "brief", "to": "generate",
     "gate": {"require_regions": ["brief"], "message": "Write the brief first."}},
    {"name": "on_seed", "from": "brief", "to": "generate", "when": "max_iterations"}
  ],
  "stages": [
    {"name": "brief", "description": "Read the post and write the video brief.",
     "max_iterations": 30, "max_revisits": 2,
     "model": {"effort": "medium", "models": [{"model": "muse-spark-1.3"}]},
     "system_prompt": "You work for PolyWright. Write the brief.",
     "tools": ["read_file", "read_files", "context_write"]},
    {"name": "generate", "description": "Make the video from the brief.",
     "max_iterations": 3, "mode": "output",
     "model": {"effort": "low", "models": [{"model": "sora-2"}, {"model": "sora-2-pro"}]},
     "system_prompt": "Make one vertical video from the brief.",
     "tools": ["submit_output"]}
  ]
}"#;

/// The agent [`VIDEO_GRAPH`] runs, made for the project.
pub(crate) fn video_maker() -> polywright_core::specialist::ProjectSpecialist {
    polywright_core::specialist::ProjectSpecialist {
        id: "video-maker".to_string(),
        name: "Video maker".to_string(),
        description: "Makes one short vertical video for a post.".to_string(),
        read_only: true,
        focus: Some("the campaign's short videos".to_string()),
        needs: Vec::new(),
        route: None,
        model_reason: "Briefing reads the brand references on Muse Spark; the video \
            needs a video model, so sora-2 first."
            .to_string(),
        graph: VIDEO_GRAPH.parse().expect("a JSON graph"),
        ..mesh_specialist()
    }
}

/// The page of `specialist`, made for the project, with nothing checked.
pub(crate) fn agent_page(
    specialist: polywright_core::specialist::ProjectSpecialist,
) -> polywright_core::agent_page::AgentPage {
    let summary = polywright_core::specialist::AgentSummary {
        models_note: None,
        description: specialist.description.clone(),
        read_only: specialist.read_only,
        ..agent(&specialist.id, &specialist.name)
    };
    polywright_core::agent_page::AgentPage {
        specialist,
        built_in: false,
        summary,
        stages: Vec::new(),
        versions: Vec::new(),
        installed: None,
        can_save: false,
        saved_as: None,
    }
}

/// A project specialist as the Agents page lists it, with nothing to
/// check.
pub(crate) fn agent(id: &str, name: &str) -> polywright_core::specialist::AgentSummary {
    polywright_core::specialist::AgentSummary {
        models_note: None,
        id: id.to_string(),
        name: name.to_string(),
        description: format!("{name} does one thing well."),
        built_in: false,
        read_only: true,
        needs: Vec::new(),
        route: None,
        status: None,
        stages: Vec::new(),
        installed: None,
        update: None,
    }
}

/// Everything a project window's region reads, owned, to lend as a
/// [`crate::screens::project::Ctx`].
#[derive(Default)]
pub(crate) struct Parts {
    pub(crate) model: crate::model::Model,
    pub(crate) ui_state: crate::views::UiState,
    pub(crate) outbox: Vec<polywright_core::Command>,
    pub(crate) panels: crate::screens::project::panels::PanelViews,
    pub(crate) prefs: crate::prefs::Prefs,
    pub(crate) requests: Vec<crate::screens::ShellRequest>,
}

impl Parts {
    /// The parts lent as a region's context in `project`.
    pub(crate) fn ctx<'a>(
        &'a mut self,
        project: &'a polywright_core::Project,
    ) -> crate::screens::project::Ctx<'a> {
        crate::screens::project::Ctx {
            project,
            model: &mut self.model,
            ui_state: &mut self.ui_state,
            outbox: &mut self.outbox,
            panels: &mut self.panels,
            prefs: &mut self.prefs,
            requests: &mut self.requests,
            now: 0.0,
            wall: SystemTime::UNIX_EPOCH,
        }
    }
}
