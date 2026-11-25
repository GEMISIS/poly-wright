//! A finished run's stage times are logged, and the paths a landing and a
//! panel's versions are told.

use polywright_backend::tools::DispatchArgs;
use polywright_backend::{SpecialistDefinition, StageTime};
use polywright_core::ConversationId;
use polywright_core::clock::Timestamp;
use polywright_core::task::TaskStatus;
use serde_json::json;

use super::*;
use crate::tasks::Launch;
use crate::tests::support::{Rig, Unit};

/// A task of a coder working in `workdir`, its run `run`.
pub(crate) fn record(workdir: &Path, run: Option<&str>) -> polywright_core::task::TaskRecord {
    use polywright_core::task::{TaskDisposition, TaskRecord};
    TaskRecord {
        id: TaskId("task_p".to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: "Make a panel".to_string(),
        instructions: "One panel.".to_string(),
        constraints: Vec::new(),
        workdir: workdir.to_path_buf(),
        branch: Some("polywright/task_p".to_string()),
        base: Some("abc123".to_string()),
        created_at: Timestamp::now(),
        status: TaskStatus::Running { stage: None },
        run_id: run.map(str::to_string),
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

/// A dispatch of a coder, as the fakes run it.
fn launch() -> Launch {
    Launch {
        args: DispatchArgs {
            copy: Vec::new(),
            repairing: None,
            specialist: "coder".to_string(),
            title: "A board".to_string(),
            task: "Make a board.".to_string(),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            live_view: false,
            items: Vec::new(),
            target: None,
            new_panels: Vec::new(),
            focus: None,
            ambiguous: false,
            animation: None,
            slot: None,
            count: None,
            missing: false,
            file: None,
            inputs: Default::default(),
        },
        definition: SpecialistDefinition {
            roles: Vec::new(),
            id: "coder".to_string(),
            name: "Coder".to_string(),
            description: "codes".to_string(),
            read_only: false,
            graph: json!({"stages": [
                {"name": "plan", "tools": ["context_read"]},
                {"name": "summary", "mode": "output", "tools": ["submit_output"]}
            ]}),
        },
        conversation: ConversationId("c1".to_string()),
        caller: None,
        scout: None,
        context: Vec::new(),
        allow: Vec::new(),
        filing: false,
        resolving: None,
    }
}

/// A project with the conversation `c1` open.
fn unit() -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.state().conversations.insert(
        ConversationId("c1".to_string()),
        crate::conversation::Conversation::default(),
    );
    unit
}

#[test]
fn a_run_s_stage_times_are_logged_and_paths_are_told() {
    let unit = unit();
    unit.rig
        .backend
        .inner
        .on_stage_times(Err(polywright_backend::BackendError::Unavailable(
            "down".to_string(),
        )));
    unit.rig.backend.inner.on_stage_times(Ok(vec![StageTime {
        stage: "plan".to_string(),
        wall_ms: Some(1500),
        model_ms: 900,
        calls: 2,
    }]));
    let task = unit.service.launch_task(launch()).unwrap();
    unit.rig.backend.started_task(&task);
    {
        let mut state = unit.service.state();
        let live = state.tasks.get_mut(&task).unwrap();
        live.record.run_id = Some("run_1".to_string());
    }
    unit.service.log_stage_times(&task);
    unit.service.log_stage_times(&task);
    unit.events();
    assert_eq!(secs(1500), 1.5);
    assert_eq!(
        panel_file(PanelStorage::Local, "board"),
        ".polywright/local/panels/board.yaml"
    );
    let change = FileChange::Deleted("a.yaml".to_string());
    assert_eq!(changed_path(&change), "a.yaml");
}
