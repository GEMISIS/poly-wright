//! The panel designer, end to end with the fake backend: a new project's
//! starting panels once the Project Agent's conversation opens, a panel the
//! user asks for under one card, and a designer that fails, makes nothing
//! or cannot start, which fails only the Panels step.

use polywright_backend::tools::{DISPATCH_SPECIALIST, PROPOSE_PROJECT};
use polywright_backend::{SpecialistDefinition, TaskEvent, TaskRequest};
use polywright_core::conversation::{CreatorMode, MessageContent, NoticeTone};
use polywright_core::panel::{self, PanelStorage};
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};
use polywright_core::{ConversationId, Event, TaskId};
use serde_json::{Value, json};

use super::creator::{
    accept_proposal, creator_rig, finished, progress, project_agent_opened, proposal,
    start_creator, step,
};
use super::support::*;
use crate::creator::SCAFFOLD_WAITING;
use crate::generate::{
    CHECKING, DESIGN_TASK, DESIGN_TITLE, NO_PANELS_MADE, PANELS_FAILED, PANELS_WAITING, PLANNING,
    STARTING_REQUEST, WRITING, added_card,
};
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

/// The Panels step's reports among `events`.
fn panels_steps(events: &[Event]) -> Vec<(StepState, Option<String>)> {
    progress(events)
        .into_iter()
        .filter(|p| p.step == CreationStep::Panels)
        .map(|p| (p.state, p.detail))
        .collect()
}

fn running(detail: &str) -> (StepState, Option<String>) {
    (StepState::Running, Some(detail.to_string()))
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

/// A new project with no scaffold, the designer in the catalog, landing
/// in the project, and the Project Agent's first turn playing `then`;
/// accepted, until the designer starts or setting up is over.
fn unscaffolded(then: Vec<Step>, status: BackendStatus) -> Harness {
    let mut empty = proposal();
    empty["starting_setup"] = json!("");
    let mut steps = vec![calls(vec![call("p", PROPOSE_PROJECT, empty)])];
    steps.extend(then);
    let rig = with_designer(Rig::with(steps, Vec::new(), status).without_state()).with_lander();
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    h
}

fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 1.0".to_string(),
    }
}

/// A new project without a scaffold whose designer started; returns the
/// harness, the Project Agent's conversation, the designer's task and its
/// request.
fn designing(then: Vec<Step>) -> (Harness, ConversationId, TaskId, TaskRequest) {
    let mut h = unscaffolded(then, ready());
    let (fresh, _) = project_agent_opened(&mut h);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    running_in(&h, &task, "run_design", "plan");
    (h, fresh, task, request)
}

#[test]
fn a_new_project_s_designer_writes_its_starting_panels_which_land_with_its_task() {
    let (mut h, fresh, task, request) = designing(Vec::new());
    assert_eq!(
        (
            request.specialist.as_str(),
            request.title.as_str(),
            request.instructions.as_str()
        ),
        (PANEL_DESIGNER, DESIGN_TITLE, DESIGN_TASK)
    );
    assert!(context(&request, "request").starts_with(STARTING_REQUEST));
    assert_eq!(context(&request, "storage"), "committed");
    // Boxed in: new panels only.
    assert!(
        context(&request, "scope").starts_with(
            "Existing panels you may change: none.\nNew panels you may create: at most 6."
        ),
        "{}",
        context(&request, "scope")
    );
    // Its graph serves it the context tools.
    assert_eq!(request.graph["mcp_servers"][0]["name"], "items");
    // The store's reads go unasked, and the writes and the look its graph
    // allows, as the shipped graph does; never a write it does not.
    let allows = |tool: &str| request.allow.iter().any(|allowed| allowed == tool);
    for tool in [
        "items__find_items",
        "items__look_panel",
        "items__write_panel_spec",
    ] {
        assert!(allows(tool), "{tool} in {:?}", request.allow);
    }
    assert!(!allows("items__propose_create"), "{:?}", request.allow);
    // The Panels step follows its stages.
    for stage in ["write", "summary"] {
        h.rig.backend.emit(
            &task,
            TaskEvent::Status {
                task: task.clone(),
                status: TaskStatus::Running {
                    stage: Some(stage.to_string()),
                },
            },
        );
    }
    write_spec(&request, "overview", &spec("overview", "Overview"));
    write_spec(&request, "tasks", &spec("tasks", "Tasks"));
    finish(
        &h,
        &task,
        TaskStatus::Succeeded,
        &designed(&["overview", "tasks"], &[]),
    );
    let card = h.message("the card", &|c| matches!(c, MessageContent::Notice { .. }));
    assert_eq!(
        card.content,
        MessageContent::Notice {
            text: "Added Overview and Tasks. Ask for any other panel any time.".to_string(),
            tone: NoticeTone::Success,
        }
    );
    assert_eq!(finished(&mut h), fresh);
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 1, "no turn for the card");
    let steps = panels_steps(&h.all());
    assert_eq!(steps[0], running(PLANNING));
    assert!(steps.contains(&running(WRITING)), "{steps:?}");
    assert!(steps.contains(&running(CHECKING)), "{steps:?}");
    assert_eq!(
        steps.last(),
        Some(&(StepState::Done, Some("2 panels".to_string())))
    );
    let root = h.rig.project.root.clone();
    assert!(panel::panel_path(&root, PanelStorage::Committed, "overview").exists());
    assert_eq!(record(&h, &task).disposition, TaskDisposition::Landed);
    h.stop();
}

#[test]
fn a_designer_that_fails_or_makes_nothing_fails_the_panels_step_and_nothing_else_makes_them() {
    let failed = || TaskStatus::Failed {
        message: "the plan stage errored".to_string(),
    };
    for (status, summary) in [
        (failed(), ""),
        (TaskStatus::Succeeded, r#"{"panels": [], "failed": []}"#),
    ] {
        let kept = match status {
            TaskStatus::Succeeded => TaskDisposition::Landed,
            _ => TaskDisposition::Pending,
        };
        let (mut h, fresh, task, _) = designing(Vec::new());
        finish(&h, &task, status, summary);
        assert_eq!(finished(&mut h), fresh);
        // The Project Agent makes no panels of its own: it is never asked.
        h.sync();
        assert_eq!(h.rig.reasoner.request_count(), 1, "only the proposal");
        assert!(h.rig.store.inner.load_workspace().unwrap().views.is_empty());
        assert_eq!(record(&h, &task).disposition, kept);
        let steps = panels_steps(&h.all());
        assert_eq!(steps[0], running(PLANNING));
        assert_eq!(
            steps.last(),
            Some(&(
                StepState::Failed(PANELS_FAILED.to_string()),
                Some(NO_PANELS_MADE.to_string())
            ))
        );
        let shown = crate::context::messages(&h.rig.store.transcript(&fresh));
        assert!(
            shown.iter().any(|m| matches!(&m.content,
                MessageContent::Notice { text, tone: NoticeTone::Warning }
                    if text.starts_with("The starting panels weren't made: "))),
            "{shown:#?}"
        );
        h.stop();
    }
}

#[test]
fn a_designer_that_cannot_start_says_so_and_nothing_else_makes_the_panels() {
    // Leviath is not there.
    let missing = BackendStatus::NotInstalled {
        hint: "brew install leviath".to_string(),
    };
    let mut h = unscaffolded(Vec::new(), missing);
    finished(&mut h);
    assert!(h.rig.backend.started().is_empty());
    let steps = panels_steps(&h.all());
    assert_eq!(steps.len(), 1, "{steps:?}");
    assert_eq!(steps[0].0, StepState::Failed(PANELS_FAILED.to_string()));
    let why = steps[0].1.clone().unwrap();
    assert!(why.contains("brew install leviath"), "{why}");
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 1, "only the proposal");
    h.stop();

    // Its workspace cannot be made.
    let mut empty = proposal();
    empty["starting_setup"] = json!("");
    let rig = with_designer(creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        empty,
    )])]));
    rig.lander.fail("open");
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    finished(&mut h);
    let steps = panels_steps(&h.all());
    assert_eq!(steps[0], running(PLANNING));
    let last = steps.last().unwrap();
    assert_eq!(last.0, StepState::Failed(PANELS_FAILED.to_string()));
    assert!(
        last.1.as_deref().unwrap().contains("couldn't open"),
        "{last:?}"
    );
    h.stop();
}

#[test]
fn designed_panels_that_cannot_land_say_why() {
    let mut empty = proposal();
    empty["starting_setup"] = json!("");
    let rig = with_designer(creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        empty,
    )])]));
    rig.lander.fail("land");
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let (fresh, _) = project_agent_opened(&mut h);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    write_spec(
        &request,
        "architecture",
        &spec("architecture", "Architecture"),
    );
    h.rig.lander.set_changes(
        &task,
        vec![polywright_core::landing::FileChange::Added(
            ".polywright/panels/architecture.yaml".to_string(),
        )],
    );
    finish(
        &h,
        &task,
        TaskStatus::Succeeded,
        &designed(&["architecture"], &[]),
    );
    let reason = crate::land::COULD_NOT_LAND;
    let card = h.message("the card", &|c| matches!(c, MessageContent::Notice { .. }));
    assert_eq!(
        card.content,
        MessageContent::Notice {
            text: added_card(&["Architecture"], Some(reason)),
            tone: NoticeTone::Warning,
        }
    );
    assert_eq!(finished(&mut h), fresh);
    assert_eq!(record(&h, &task).disposition, TaskDisposition::Pending);
    assert_eq!(
        panels_steps(&h.all()).last(),
        Some(&(StepState::Done, Some(format!("{PANELS_WAITING}{reason}"))))
    );
    h.stop();
}

#[test]
fn a_message_sent_while_the_starting_panels_are_written_is_answered_at_once() {
    let (mut h, fresh, task, request) = designing(vec![reply("They're on their way.")]);
    h.say(&fresh, "How is it going?");
    h.message(
        "the answer",
        &|c| matches!(c, MessageContent::Text { text } if text == "They're on their way."),
    );
    h.turn_finished();
    assert!(
        !h.all()
            .iter()
            .any(|e| matches!(e, Event::CreationFinished { .. }))
    );
    write_spec(&request, "overview", &spec("overview", "Overview"));
    finish(
        &h,
        &task,
        TaskStatus::Succeeded,
        &designed(&["overview"], &[]),
    );
    h.message("the card", &|c| matches!(c, MessageContent::Notice { .. }));
    assert_eq!(finished(&mut h), fresh);
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 2, "no turn for the card");
    h.stop();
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
