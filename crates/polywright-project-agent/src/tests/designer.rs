//! The retired panel designer, end to end with the fake backend, where a
//! test catalog still dispatches it: a panel change under one card; and a
//! scaffold that cannot land.

use polywright_backend::tools::{DISPATCH_SPECIALIST, PROPOSE_PROJECT};
use polywright_backend::{SpecialistDefinition, TaskEvent, TaskRequest};
use polywright_core::TaskId;
use polywright_core::conversation::{CreatorMode, MessageContent, NoticeTone};
use polywright_core::panel::{self, PanelStorage};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};
use serde_json::{Value, json};

use super::creator::{
    accept_proposal, creator_rig, finished, progress, project_agent_opened, proposal,
    start_creator, step,
};
use super::support::*;
use crate::creator::SCAFFOLD_WAITING;
use crate::panels::{OUTSIDE, PANEL_DESIGNER};

/// The catalog's panel designer, as the fakes run it.
pub(crate) fn designer() -> SpecialistDefinition {
    SpecialistDefinition {
        roles: Vec::new(),
        id: PANEL_DESIGNER.to_string(),
        name: "Panel designer".to_string(),
        description: "designs panels".to_string(),
        read_only: false,
        // The shipped designer's marks, which say which of the store's
        // writes go without asking.
        graph: json!({
            "stages": [{"name": "plan", "tools": ["context_read"]}],
            "tool_permissions": shipped_designer()["tool_permissions"],
        }),
    }
}

/// The shipped panel designer's graph.
fn shipped_designer() -> Value {
    let catalog = polywright_agents::catalog();
    let shipped = catalog
        .specialists
        .into_iter()
        .find(|s| s.id == PANEL_DESIGNER);
    shipped.expect("the panel designer ships").graph
}

/// `rig`, with the panel designer in its catalog.
pub(crate) fn with_designer(mut rig: Rig) -> Rig {
    rig.catalog.specialists.push(designer());
    rig
}

/// `rig`, its project keeping the panel `id`, titled `title`, already.
pub(crate) fn with_panel(rig: Rig, id: &str, title: &str) -> Rig {
    let kept = panel::from_text(&spec(id, title)).unwrap();
    panel::write_panel(&rig.project.root, PanelStorage::Committed, &kept).unwrap();
    rig
}

/// A spec of the panel `id`, titled `title`: every task, in a table.
pub(crate) fn spec(id: &str, title: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: {title}\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: view.table\n    bind: {{ items: [task] }}\n"
    )
}

/// Write `text` as the panel `id` in the copy of `request`'s task, as its
/// writer does.
pub(crate) fn write_spec(request: &TaskRequest, id: &str, text: &str) {
    let path = panel::panel_path(&request.workdir, PanelStorage::Committed, id);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The designer's answer: each of `ids` written, covering `jobs`.
pub(crate) fn designed(ids: &[&str], jobs: &[&str]) -> String {
    let panels: Vec<_> = ids
        .iter()
        .map(|id| json!({"id": id, "title": id, "jobs": jobs}))
        .collect();
    json!({"panels": panels, "failed": [], "notes": ""}).to_string()
}

/// Finish `task` with `status`, its summary `summary`.
pub(crate) fn finish(h: &Harness, task: &TaskId, status: TaskStatus, summary: &str) {
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status,
            result: Some(TaskResult {
                summary: summary.to_string(),
                ..TaskResult::default()
            }),
        },
    );
}

/// Tell `task` that its run is `run`, in `stage`.
pub(crate) fn running_in(h: &Harness, task: &TaskId, run: &str, stage: &str) {
    h.rig.backend.emit(
        task,
        TaskEvent::Accepted {
            task: task.clone(),
            run_id: run.to_string(),
        },
    );
    h.rig.backend.emit(
        task,
        TaskEvent::Status {
            task: task.clone(),
            status: TaskStatus::Running {
                stage: Some(stage.to_string()),
            },
        },
    );
}

/// The saved record of `task`.
pub(crate) fn record(h: &Harness, task: &TaskId) -> TaskRecord {
    let records = h.rig.store.inner.load_tasks().unwrap();
    records.into_iter().find(|r| r.id == *task).unwrap()
}

/// The context `name` of `request`.
fn context(request: &TaskRequest, name: &str) -> String {
    request
        .context
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, text)| text.clone())
        .unwrap_or_else(|| panic!("no {name} in {:?}", request.context))
}

#[test]
fn a_panel_change_the_user_asks_for_is_written_under_one_card() {
    let rig = with_designer(Rig::new(vec![
        calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            json!({
                "specialist": PANEL_DESIGNER,
                "title": "Retitle the tests panel",
                "task": "Have the tests panel say how the tests stand."
            }),
        )]),
        reply("I started the change."),
    ]))
    .with_lander();
    // An existing panel the task does not name stays as it is.
    let rig = with_panel(with_panel(rig, "tests", "Tests"), "roadmap", "Roadmap");
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make the tests panel say how they stand");
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    // The designer is told it changes the panel in place, by PolyWright.
    assert_eq!(request.constraints, [crate::designer_route::IN_PLACE]);
    let scope = context(&request, "scope");
    assert!(scope.contains("Existing panels you may change: tests."));
    assert!(scope.contains("New panels you may create: at most 0."));
    assert!(scope.contains("read-only context: don't change their files: roadmap."));
    // Its desk lets it change that panel in place, add none, and not
    // touch the roadmap.
    let desk = polywright_context::stage::StagedRun::new(&h.rig.project.root, &task.0)
        .desk()
        .unwrap()
        .unwrap();
    assert_eq!(desk.panels, ["tests"]);
    assert_eq!((desk.new_panels, desk.panels_in_place), (0, true));
    write_spec(&request, "tests", &spec("tests", "How the tests stand"));
    write_spec(&request, "roadmap", &spec("roadmap", "Roadmap v2"));
    finish(&h, &task, TaskStatus::Succeeded, &designed(&["tests"], &[]));
    h.message("the task's card", &|c| {
        // No look could be had of it here (no camera), so it is not called
        // ready: that is said before what was kept out.
        matches!(c, MessageContent::TaskFinished { summary, .. }
            if summary.starts_with("Added How the tests stand.\n\n")
                && summary.contains(&format!("{OUTSIDE}\n- roadmap: it is an existing panel"))
                && summary.contains("The panel added isn't ready to use: tests isn't known to be ready")
                && !summary.contains("is ready to use"))
    });
    let saved = record(&h, &task);
    assert_eq!(saved.disposition, TaskDisposition::Landed);
    let root = h.rig.project.root.clone();
    let changed =
        std::fs::read_to_string(panel::panel_path(&root, PanelStorage::Committed, "tests"))
            .unwrap();
    assert!(
        changed.contains("title: How the tests stand\n"),
        "{changed}"
    );
    let kept =
        std::fs::read_to_string(panel::panel_path(&root, PanelStorage::Committed, "roadmap"))
            .unwrap();
    assert!(kept.contains("title: Roadmap\n"), "{kept}");
    // One card, and not part of setting a project up: no step reports.
    assert!(progress(&h.all()).is_empty());
    h.stop();
}

#[test]
fn a_scaffold_that_cannot_land_says_why_on_its_step() {
    let rig = creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        reply("Hello."),
    ]);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    h.rig.lander.fail("land");
    finish(&h, &scaffold, TaskStatus::Succeeded, "Scaffolded.");
    let (_, messages) = project_agent_opened(&mut h);
    let reason = crate::land::COULD_NOT_LAND;
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text: format!(
                "Todo's starting setup hasn't fully landed yet: {}. Its card shows what is \
                 left. {}",
                reason.trim_end_matches('.'),
                crate::setup_agents::STILL_SETTING_UP
            ),
            tone: NoticeTone::Warning,
        }
    );
    finished(&mut h);
    assert!(progress(&h.all()).contains(&step(
        CreationStep::Scaffold,
        StepState::Done,
        Some(&format!("{SCAFFOLD_WAITING}{reason}"))
    )));
    assert_eq!(record(&h, &scaffold).disposition, TaskDisposition::Pending);
    h.stop();
}
