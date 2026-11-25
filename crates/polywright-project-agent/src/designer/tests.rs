//! A panel designer task: its desk, picked up again after a restart, and
//! its stage times.

use polywright_backend::tools::DispatchArgs;
use polywright_backend::{SpecialistDefinition, StageTime, TaskEvent};
use polywright_context::stage::StagedRun;
use polywright_core::ConversationId;
use polywright_core::clock::Timestamp;
use polywright_core::panel::{PanelFile, write_panel};
use polywright_core::task::TaskStatus;
use polywright_testkit::wait_until;
use serde_json::json;

use super::*;
use crate::fence::NEW_PANELS_LINE;
use crate::tasks::Launch;
use crate::tests::support::{Rig, Unit};

/// A panel designer task working in `workdir`, its run `run`.
pub(crate) fn record(workdir: &Path, run: Option<&str>) -> polywright_core::task::TaskRecord {
    use polywright_core::task::{TaskDisposition, TaskRecord};
    TaskRecord {
        id: TaskId("task_p".to_string()),
        conversation: None,
        specialist: PANEL_DESIGNER.to_string(),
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

/// The designer's graph, as the fakes run it: a stage that calls tools,
/// and its output.
fn designer() -> SpecialistDefinition {
    SpecialistDefinition {
        roles: Vec::new(),
        id: PANEL_DESIGNER.to_string(),
        name: "Panel designer".to_string(),
        description: "designs panels".to_string(),
        read_only: false,
        graph: json!({"stages": [
            {"name": "plan", "tools": ["context_read"]},
            {"name": "summary", "mode": "output", "tools": ["submit_output"]}
        ]}),
    }
}

/// A dispatch of `specialist`, asking for the new panel `board`.
fn launch(specialist: &str) -> Launch {
    let mut definition = designer();
    definition.id = specialist.to_string();
    Launch {
        args: DispatchArgs {
            copy: Vec::new(),
            repairing: None,
            specialist: specialist.to_string(),
            title: "A board".to_string(),
            task: "Change the roadmap and make a board.".to_string(),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            live_view: false,
            items: Vec::new(),
            target: None,
            new_panels: vec!["board".to_string(), "roadmap".to_string()],
            focus: None,
            ambiguous: false,
            animation: None,
            slot: None,
            count: None,
            missing: false,
            file: None,
            inputs: Default::default(),
        },
        definition,
        conversation: ConversationId("c1".to_string()),
        caller: None,
        scout: None,
        context: Vec::new(),
        allow: Vec::new(),
        filing: false,
        resolving: None,
    }
}

/// A project with the panel `roadmap`, its looks read every few
/// milliseconds.
fn unit() -> Unit {
    let settings = polywright_core::settings::UserSettings {
        panel_storage: PanelStorage::Local,
        ..Default::default()
    };
    let mut rig = Rig::new(Vec::new()).settings(settings);
    rig.catalog.specialists.push(designer());
    let roadmap = PanelFile {
        id: "roadmap".to_string(),
        title: "Roadmap".to_string(),
        description: String::new(),
        doc: json!({"layout": "main"}),
    };
    write_panel(&rig.project.root, PanelStorage::Local, &roadmap).unwrap();
    let unit = rig.unit();
    unit.service.state().conversations.insert(
        ConversationId("c1".to_string()),
        crate::conversation::Conversation::default(),
    );
    unit
}

/// Whether panel designer task `task` is running.
fn designing(unit: &Unit, task: &TaskId) -> bool {
    let state = unit.service.state();
    state.panel_tasks.contains_key(task) && state.tasks.contains_key(task)
}

#[test]
fn a_designer_s_desk_names_its_panels() {
    let unit = unit();
    let task = unit.service.launch_task(launch(PANEL_DESIGNER)).unwrap();
    let request = unit.rig.backend.started_task(&task);
    // Its desk: the panel it may change, the new one it names, and no
    // room for more; kept where its panels are.
    let desk = StagedRun::new(&unit.rig.project.root, &task.0)
        .desk()
        .unwrap()
        .unwrap();
    assert_eq!(desk.agent, PANEL_DESIGNER);
    assert_eq!(desk.panels, ["roadmap", "board"]);
    assert_eq!(desk.new_panels, 0);
    assert!(desk.local_panels);
    assert_eq!(desk.workspace.as_deref(), Some(request.workdir.as_path()));
    // Its graph serves it the designer's tools, and nothing to propose.
    let tools = request.graph["stages"][0]["tools"].to_string();
    assert!(tools.contains("items__write_panel_spec"), "{tools}");
    assert!(!tools.contains("items__propose_create"), "{tools}");
    assert_eq!(request.graph["mcp_servers"][0]["name"], "items");
    assert!(designing(&unit, &task));
    // Once it ends, it is no longer tracked.
    unit.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: None,
        },
    );
    wait_until("the designer to end", &mut || !designing(&unit, &task));
    unit.events();
}

#[test]
fn another_task_has_no_desk() {
    let unit = unit();
    let task = unit.service.launch_task(launch("coder")).unwrap();
    let request = unit.rig.backend.started_task(&task);
    assert!(request.graph.get("mcp_servers").is_none());
    assert!(!designing(&unit, &task));
    unit.service.resume_designer(&task);
    assert!(!designing(&unit, &task));
    let mut graph = json!({});
    unit.service
        .designer_desk(&TaskId("gone".to_string()), &request.workdir, &mut graph);
    assert_eq!(graph, json!({}));
}

#[test]
fn a_designer_picked_up_after_a_restart_is_tracked_again() {
    let unit = unit();
    let mut new = launch(PANEL_DESIGNER);
    new.args.new_panels = Vec::new();
    let task = unit.service.launch_task(new).unwrap();
    let request = unit.rig.backend.started_task(&task);
    let desk = StagedRun::new(&unit.rig.project.root, &task.0)
        .desk()
        .unwrap()
        .unwrap();
    // The roadmap its task names, and one new panel of its choosing.
    assert_eq!(
        (desk.panels.clone(), desk.new_panels),
        (vec!["roadmap".to_string()], 1)
    );
    // Forgotten, as after a restart, and picked up again.
    unit.service.state().panel_tasks.clear();
    assert!(!designing(&unit, &task));
    unit.service.resume_designer(&task);
    assert!(designing(&unit, &task));
    // A desk that can't be written leaves the run without the tools.
    let blocked = unit.rig.project.root.join(".polywright/local/staged");
    std::fs::remove_dir_all(&blocked).unwrap();
    std::fs::write(&blocked, "in the way").unwrap();
    let mut graph = json!({});
    unit.service
        .designer_desk(&task, &request.workdir, &mut graph);
    assert_eq!(graph, json!({}));
}

#[test]
fn a_new_panel_line_names_new_panels_only() {
    let unit = unit();
    let mut named = launch(PANEL_DESIGNER);
    named.args.new_panels = Vec::new();
    named.args.constraints = vec![format!("{NEW_PANELS_LINE}roadmap.")];
    let task = unit.service.launch_task(named).unwrap();
    unit.rig.backend.started_task(&task);
    let desk = StagedRun::new(&unit.rig.project.root, &task.0)
        .desk()
        .unwrap()
        .unwrap();
    assert_eq!(desk.panels, ["roadmap"]);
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
    let task = unit.service.launch_task(launch("coder")).unwrap();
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

#[test]
fn a_task_that_is_not_live_is_not_tracked() {
    let unit = unit();
    let task = TaskId("gone".to_string());
    let mut state = unit.service.state();
    unit.service
        .track_designer(&mut state, &task, PANEL_DESIGNER);
    assert!(!state.panel_tasks.contains_key(&task));
}
