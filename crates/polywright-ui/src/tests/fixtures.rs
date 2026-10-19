//! Domain values for tests: messages, questions, tasks, decisions, setup
//! reports and views, with fixed times so assertions are exact.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use polywright_core::conversation::{Message, MessageContent, Question, QuestionOption, Role};
use polywright_core::decision::{
    AutonomyLevel, DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::launcher::UserSetup;
use polywright_core::panel::PanelStorage;
use polywright_core::settings::{CredentialSource, ONBOARDING_VERSION};
use polywright_core::setup::{
    BackendStatus, CredentialStatus, KeyOrigin, ProviderPreference, SetupReport,
};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult};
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

/// A message from `role` at `secs`.
pub(crate) fn message_at(role: Role, content: MessageContent, secs: u64) -> Message {
    Message {
        id: MessageId::generate(),
        role,
        author: None,
        panel: None,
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
        branch: Some(format!("polywright/{id}")),
        base: Some("base0".to_string()),
        created_at: time(secs).into(),
        status,
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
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
            notes: Vec::new(),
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

/// A setup report with nothing missing.
pub(crate) fn ready_report() -> SetupReport {
    SetupReport {
        credentials: CredentialStatus {
            source: CredentialSource::Leviath,
            found: Some(KeyOrigin::LeviathKeychain),
            detail: String::new(),
        },
        backend: BackendStatus::Ready {
            version: "lev 0.6.4".to_string(),
        },
        model: "muse-spark-1.3".to_string(),
        project_state: true,
        git_repo: true,
        git_note: None,
        autonomy: AutonomyLevel::Balanced,
        autonomy_from_project: false,
        default_autonomy: AutonomyLevel::Balanced,
        run_without_asking: false,
        meta_preference: ProviderPreference::Preferred {
            made_default: false,
        },
        panel_storage: PanelStorage::Committed,
    }
}

/// What the user has set up when nothing is missing and first-run setup
/// is done.
pub(crate) fn ready_user() -> UserSetup {
    let report = ready_report();
    UserSetup {
        credentials: report.credentials,
        task_runner: report.backend,
        autonomy: AutonomyLevel::Balanced,
        run_without_asking: false,
        onboarding: Some(ONBOARDING_VERSION),
        meta_preference: report.meta_preference,
    }
}

/// Where Meta stands when Leviath prefers Anthropic and leaves Meta out.
pub(crate) fn meta_left_out() -> ProviderPreference {
    ProviderPreference::LeftOut {
        preference: vec!["anthropic".to_string()],
    }
}

/// What a new user has: no key, the task runner not checked, and first-run
/// setup to do.
pub(crate) fn new_user() -> UserSetup {
    UserSetup {
        credentials: missing_report().credentials,
        task_runner: BackendStatus::Unknown,
        onboarding: None,
        ..ready_user()
    }
}

/// A setup report with everything missing.
pub(crate) fn missing_report() -> SetupReport {
    SetupReport {
        credentials: CredentialStatus {
            source: CredentialSource::PolyWright,
            found: None,
            detail: "Store a key in Settings.".to_string(),
        },
        backend: BackendStatus::NotInstalled {
            hint: "Install lev.".to_string(),
        },
        model: "muse-spark-1.3".to_string(),
        project_state: false,
        git_repo: false,
        git_note: None,
        autonomy: AutonomyLevel::Balanced,
        autonomy_from_project: false,
        default_autonomy: AutonomyLevel::Balanced,
        run_without_asking: false,
        meta_preference: ProviderPreference::Unknown,
        panel_storage: PanelStorage::Committed,
    }
}

/// The checklist view document: a heading, a list of checkboxes over
/// `/todos`, a text field and a button.
pub(crate) const TODO_VIEW: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["title", "items", "name", "go"]},
  {"id": "title", "component": "Text", "text": "Open todos", "variant": "h2"},
  {"id": "items", "component": "List", "children": {"path": "/todos", "componentId": "todo"}},
  {"id": "todo", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}},
  {"id": "name", "component": "TextField", "label": "Owner", "value": {"path": "/owner"}},
  {"id": "go", "component": "Button", "label": "Plan it", "primary": true,
   "action": {"event": {"name": "plan", "context": {"owner": {"path": "/owner"}}}}}
 ],
 "data": {"todos": [{"title": "Write tests", "done": false}], "owner": "sam"}}"#;

/// A generated view of `document`.
pub(crate) fn view(id: &str, title: &str, document: &str, accepted: bool) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: title.to_string(),
        description: "Made for tests".to_string(),
        a2ui: document.parse().expect("a JSON document"),
        accepted,
        storage: PanelStorage::Committed,
        error: None,
    }
}

/// A need to read 3D models in OBJ files.
pub(crate) fn obj_need() -> polywright_core::capability::ContentNeed {
    polywright_core::capability::ContentNeed {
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
        needs: vec![obj_need()],
        route: Some(polywright_core::capability::ModelRoute {
            provider: "openai".to_string(),
            model: "gpt-4o".to_string(),
        }),
        graph: MESH_GRAPH.parse().expect("a JSON graph"),
        created_at: time(1_700_000_000).into(),
    }
}

/// A project specialist as the Agents page lists it, with nothing to
/// check.
pub(crate) fn agent(id: &str, name: &str) -> polywright_core::specialist::AgentSummary {
    polywright_core::specialist::AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        description: format!("{name} does one thing well."),
        built_in: false,
        read_only: true,
        needs: Vec::new(),
        route: None,
        status: None,
    }
}
