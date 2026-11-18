//! A panel designer task: its desk, the looks its writers ask for answered
//! while it runs, picked up again after a restart, and its stage times.

use polywright_backend::tools::DispatchArgs;
use polywright_backend::{SpecialistDefinition, StageTime, TaskEvent};
use polywright_context::stage::StagedRun;
use polywright_core::clock::Timestamp;
use polywright_core::panel::{PanelFile, write_panel};
use polywright_core::task::TaskStatus;
use polywright_testkit::wait_until;
use serde_json::json;

use super::*;
use crate::fence::NEW_PANELS_LINE;
use crate::look_desk::{LOOK_DIR, LookRequest, LookVerdict, read_verdict};
use crate::readers::Desk;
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
    unit.service.looks_poll_ms.store(5, Ordering::SeqCst);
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

/// Whether `task`'s looks are being read.
fn reading_looks(unit: &Unit, task: &TaskId) -> bool {
    let state = unit.service.state();
    let readers = state.readers.get(task);
    readers.is_some_and(|readers| readers.contains_key(&Desk::Looks))
}

/// Wait until the look at panel `id` in the copy at `work` is answered,
/// as its writer sees it: its verdict is there. Its request is taken away
/// before the verdict is written, so a look asked again from here on is
/// never the one taken away.
fn answered(work: &Path, id: &str) {
    wait_until("the look to be answered", &mut || {
        read_verdict(work, id).is_some()
    });
}

/// Ask for a look at the panel `id` in the copy at `work`, as `hash`.
fn ask(work: &Path, id: &str, hash: &str) {
    let request = LookRequest {
        hash: hash.to_string(),
        title: id.to_string(),
        description: String::new(),
        brief: String::new(),
        round: 1,
        repairing: Vec::new(),
    };
    let dir = work.join(LOOK_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let text = serde_json::to_string(&request).unwrap();
    std::fs::write(dir.join(format!("{id}.request.json")), text).unwrap();
}

#[test]
fn a_designer_s_desk_names_its_panels_and_its_looks_are_answered_while_it_runs() {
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
    assert!(tools.contains("items__look_panel"), "{tools}");
    assert!(!tools.contains("items__propose_create"), "{tools}");
    assert_eq!(request.graph["mcp_servers"][0]["name"], "items");
    // A look its writer asks for is answered, once: with no camera, at
    // once.
    assert!(designing(&unit, &task));
    assert!(reading_looks(&unit, &task));
    ask(&request.workdir, "board", "h1");
    answered(&request.workdir, "board");
    assert_eq!(
        read_verdict(&request.workdir, "board"),
        Some(LookVerdict {
            round: 1,
            ..LookVerdict::unjudged("h1", crate::panel_look::NO_CAMERA)
        })
    );
    // Asked again for the same file as soon as the verdict is seen, it is
    // not looked at again: the request stays, unanswered.
    std::fs::remove_file(request.workdir.join(LOOK_DIR).join("board.verdict.json")).unwrap();
    ask(&request.workdir, "board", "h1");
    unit.service.answer_looks(&task);
    assert_eq!(read_verdict(&request.workdir, "board"), None);
    assert!(
        request
            .workdir
            .join(LOOK_DIR)
            .join("board.request.json")
            .exists()
    );
    // Once it ends, its looks are no longer read.
    unit.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: None,
        },
    );
    wait_until("the looks to stop being read", &mut || {
        !reading_looks(&unit, &task)
    });
    assert!(!designing(&unit, &task));
    unit.service.answer_looks(&task);
    unit.events();
}

#[test]
fn another_task_has_no_desk_and_no_looks() {
    let unit = unit();
    let task = unit.service.launch_task(launch("coder")).unwrap();
    let request = unit.rig.backend.started_task(&task);
    assert!(request.graph.get("mcp_servers").is_none());
    assert!(!designing(&unit, &task));
    unit.service.resume_designer(&task);
    assert!(!designing(&unit, &task));
    assert!(!reading_looks(&unit, &task));
    // A task that is not live gets no reader.
    let gone = TaskId("gone".to_string());
    unit.service.poll_looks(&gone);
    assert!(!reading_looks(&unit, &gone));
    unit.service.answer_looks(&gone);
    let mut graph = json!({});
    unit.service
        .designer_desk(&TaskId("gone".to_string()), &request.workdir, &mut graph);
    assert_eq!(graph, json!({}));
}

#[test]
fn a_designer_picked_up_after_a_restart_goes_on_answering_looks() {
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
    // Forgotten, as after a restart, and picked up again, twice: still
    // live, it keeps its one reader.
    let reader = |unit: &Unit| unit.service.state().readers[&task][&Desk::Looks].id();
    let first = reader(&unit);
    unit.service.state().panel_tasks.clear();
    assert!(!designing(&unit, &task));
    unit.service.resume_designer(&task);
    unit.service.resume_designer(&task);
    assert!(designing(&unit, &task));
    assert_eq!(reader(&unit), first);
    ask(&request.workdir, "notes", "h2");
    answered(&request.workdir, "notes");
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
    let owner = ConversationId("c1".to_string());
    let mut state = unit.service.state();
    unit.service
        .track_designer(&mut state, &task, PANEL_DESIGNER, &owner, true);
    assert!(!state.panel_tasks.contains_key(&task));
}
