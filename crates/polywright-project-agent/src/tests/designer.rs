//! The panel designer: planned while a new project's scaffold is built, then
//! built after it lands, each panel landing as it is built; and planned then
//! built back to back when the Project Agent dispatches it later.

use std::path::Path;

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{DISPATCH_SPECIALIST, PANEL_BUILDER_STAGE, PROPOSE_PROJECT};
use polywright_backend::{SpecialistDefinition, TaskEvent, TaskRequest, TurnItem, WorkerOutput};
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
use crate::fence::recipe_index;
use crate::generate::{
    ASK_ANY_TIME, CHECKING, DESIGN_TASK, DESIGN_TITLE, NO_PANELS_MADE, PANELS_FAILED,
    PANELS_WAITING, PLANNING, STARTING_REQUEST, added_card, countdown, planned_label,
};
use crate::panels::{FIX_THEM, KEPT_OUT, OUTSIDE, PANEL_DESIGNER};
use crate::pipeline::{BUILD_TASK, NO_BUILDER, PLANNED_STAGE};

/// The catalog's panel designer (its planner), as the fakes run it.
pub(crate) fn designer() -> SpecialistDefinition {
    SpecialistDefinition {
        id: PANEL_DESIGNER.to_string(),
        name: "Panel designer".to_string(),
        description: "designs panels".to_string(),
        read_only: false,
        graph: json!({"stages": ["survey"]}),
    }
}

/// `rig`, with the panel designer in its catalog.
pub(crate) fn with_designer(mut rig: Rig) -> Rig {
    rig.catalog.specialists.push(designer());
    rig
}

/// A panel document showing `text`.
fn text_view(text: &str) -> Value {
    json!({"pipeui": 1, "ui": {"kind": "text", "text": text}})
}

/// A builder's answer, from the run `run_<id>`: the panel `id` called
/// `title` with the document `pipeui`.
pub(crate) fn answer(id: &str, title: &str, pipeui: Value, running: bool) -> WorkerOutput {
    WorkerOutput {
        run_id: format!("run_{id}"),
        stage: PANEL_BUILDER_STAGE.to_string(),
        content: json!({
            "id": id,
            "title": title,
            "description": "Made for this project",
            "pipeui": pipeui
        })
        .to_string(),
        running,
    }
}

/// A builder's finished answer: one panel showing its title.
pub(crate) fn built(id: &str, title: &str) -> WorkerOutput {
    answer(id, title, text_view(title), false)
}

/// The planner's answer: a brief for each of `ids`.
pub(crate) fn plan(ids: &[&str]) -> String {
    let panels: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({
                "id": id,
                "title": id,
                "brief": format!("The {id} panel."),
                "facts": "A todo app.",
                "recipe": id
            })
        })
        .collect();
    json!({"panels": panels, "notes": ""}).to_string()
}

/// The builder's own answer.
fn designed() -> String {
    json!({
        "panels": [
            {"id": "architecture", "title": "Architecture"},
            {"id": "roadmap", "title": "Roadmap"}
        ],
        "failed": [],
        "notes": "The roadmap fills in as tasks land."
    })
    .to_string()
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

/// A new project with no scaffold, the designer in the catalog, and the
/// Project Agent's first turn playing `then`; accepted, until the designer
/// starts or setting up is over.
fn unscaffolded(then: Vec<Step>, status: BackendStatus) -> Harness {
    let mut empty = proposal();
    empty["starting_setup"] = json!("");
    let mut steps = vec![calls(vec![call("p", PROPOSE_PROJECT, empty)])];
    steps.extend(then);
    let rig = with_designer(Rig::with(steps, Vec::new(), status).without_state());
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    h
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

/// How `task`'s panels stood, each time the UI was told.
pub(crate) fn building(events: &[Event], task: &TaskId) -> Vec<(usize, usize, Vec<String>, usize)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::PanelsBuilding {
                task: about,
                planned,
                built,
                landed,
                failed,
                ..
            } if about == task => Some((
                *planned,
                *built,
                landed.iter().map(|(id, _)| id.clone()).collect(),
                *failed,
            )),
            _ => None,
        })
        .collect()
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

/// Write `text` at `path` under `root`.
pub(crate) fn put(root: &Path, path: &str, text: &str) {
    let at = root.join(path);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, text).unwrap();
}

#[test]
fn a_new_project_plans_its_panels_while_scaffolding_and_each_lands_as_it_is_built() {
    // Only the interview asks the model: the card that says what the
    // designer added takes no turn.
    let rig = with_designer(creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        proposal(),
    )])]))
    .with_lander();
    // A folder that is not a git repository: setting up never needs one.
    rig.vcs
        .repo
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();

    // The planner waits for the scaffolder's plan, then starts from it.
    h.rig
        .backend
        .inner
        .on_run_region(Ok(Some("1. index.html\n2. app.js".to_string())));
    running_in(&h, &scaffold, "run_scaffold", "plan");
    h.rig.backend.emit(
        &scaffold,
        TaskEvent::Status {
            task: scaffold.clone(),
            status: TaskStatus::Running {
                stage: Some("build".to_string()),
            },
        },
    );
    let task = h.task_started();
    let request = h.rig.backend.wait_started(2)[1].clone();
    assert_eq!(
        (
            request.specialist.as_str(),
            request.title.as_str(),
            request.instructions.as_str()
        ),
        (PANEL_DESIGNER, DESIGN_TITLE, DESIGN_TASK)
    );
    assert_eq!(request.graph, designer().graph, "the planner's graph");
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::RunRegion {
        run_id: "run_scaffold".to_string(),
        region: "plan".to_string(),
    }));
    assert!(context(&request, "project").contains("name = \"Todo\""));
    let asked = context(&request, "request");
    assert!(asked.starts_with(STARTING_REQUEST), "{asked}");
    for part in [
        "Name: Todo",
        "Kind: static web app",
        "Tools: html, javascript",
        "Starting setup: Create index.html",
    ] {
        assert!(asked.contains(part), "{asked}");
    }
    assert_eq!(
        context(&request, "scaffold_plan"),
        "1. index.html\n2. app.js"
    );
    assert_eq!(context(&request, "storage"), "committed");
    // Boxed in: new panels only, from the recipes.
    assert!(
        context(&request, "scope").starts_with(
            "Existing panels you may change: none.\nNew panels you may create: at most 6."
        ),
        "{}",
        context(&request, "scope")
    );
    assert_eq!(
        context(&request, "recipes").lines().count(),
        recipe_index("").lines().count()
    );

    // Its plan is in before the scaffold lands: it waits.
    running_in(&h, &task, "run_plan", "survey");
    finish(
        &h,
        &task,
        TaskStatus::Succeeded,
        &plan(&["architecture", "roadmap", "next-steps"]),
    );
    h.until("the plan", &|seen| {
        panels_steps(seen).contains(&running(&planned_label(3)))
    });
    assert_eq!(
        record(&h, &task).status,
        TaskStatus::Running {
            stage: Some(PLANNED_STAGE.to_string())
        }
    );
    assert_eq!(h.rig.backend.started().len(), 2, "the builder waits");

    // The scaffold lands: the Project Agent's conversation opens with the
    // designer's card, and the builder starts in a fresh copy.
    let setup = h.rig.fs_lander.clone().unwrap();
    let copy = polywright_core::landing::Lander::find(setup.as_ref(), &scaffold).unwrap();
    put(&copy.dir, "index.html", "<h1>Todo</h1>\n");
    finish(&h, &scaffold, TaskStatus::Succeeded, "Scaffolded.");
    let (fresh, messages) = project_agent_opened(&mut h);
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text: "Todo is set up. Its starting setup is in your project.".to_string(),
            tone: NoticeTone::Success,
        }
    );
    assert!(
        matches!(&messages[1].content, MessageContent::TaskStarted { task: card, .. } if *card == task)
    );
    let builder = h.rig.backend.wait_started(3)[2].clone();
    assert_eq!(builder.task, task, "one task, two runs");
    // The catalog's graph, with the builders' own check added.
    assert_eq!(
        builder.graph["stages"],
        h.rig.catalog.panel_builder.graph["stages"]
    );
    // Named for its own workspace, so no other run's server shares it.
    let server = crate::panel_check::CheckSite {
        work: builder.workdir.clone(),
        project: h.rig.project.root.clone(),
        storage: polywright_core::panel::PanelStorage::Committed,
        look_wait: crate::look_desk::LOOK_WAIT,
    }
    .server();
    assert_eq!(builder.graph["mcp_servers"][0]["name"], server);
    assert_eq!(builder.instructions, BUILD_TASK);
    assert!(builder.unattended);
    let lander = h.rig.fs_lander.clone().unwrap();
    let workspace = polywright_core::landing::Lander::find(lander.as_ref(), &task).unwrap();
    assert_eq!(builder.workdir, workspace.dir);
    // Its declared inputs are all supplied: how much to consult the user, and
    // the recipe index it reads recipes from.
    assert!(!context(&builder, "autonomy").is_empty());
    assert!(!context(&builder, "recipes").is_empty());
    let briefs: Value = serde_json::from_str(&context(&builder, "briefs")).unwrap();
    let ids: Vec<&str> = briefs
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["architecture", "roadmap", "next-steps"]);
    // Each item points its builder at its whole brief, in the workspace.
    let path = format!("{}/roadmap.md", crate::builder_briefs::BUILDER_BRIEFS_DIR);
    assert!(
        briefs[1]["inputs"]["task"]
            .as_str()
            .unwrap()
            .ends_with(&crate::builder_briefs::brief_pointer(&path))
    );
    let whole = std::fs::read_to_string(workspace.dir.join(&path)).unwrap();
    // Its recipe is in it whole, and so are the project's kinds.
    assert!(
        whole.contains(&format!(
            "# The recipe roadmap\n\nA starting point, not a template: change, drop and add \
             what your brief needs.\n\n{}",
            crate::builder_briefs::recipe_guide("roadmap")
        )),
        "{whole}"
    );
    assert!(
        whole.contains("# The project's kinds and agents\n"),
        "{whole}"
    );
    assert_eq!(record(&h, &task).conversation, Some(fresh.clone()));
    assert_eq!(h.rig.reasoner.request_count(), 1, "nothing to answer");

    // A builder finishes its panel and keeps going: the panel lands at once,
    // with its file, and the builder is stopped.
    running_in(&h, &task, "run_build", "build");
    let dir = workspace.dir.clone();
    put(&dir, "docs/architecture.md", "# Parts\n");
    put(&dir, "src/App.tsx", "stray");
    let architecture = json!({
        "pipeui": 1,
        "ui": {"kind": "markdown", "id": "doc"},
        "sources": {"file": {"kind": "file", "path": "docs/architecture.md"}},
        "pipes": [{"from": "file.value", "to": "doc.value"}]
    });
    h.rig.backend.inner.on_worker_outputs(Ok(vec![answer(
        "architecture",
        "Architecture",
        architecture.clone(),
        true,
    )]));
    h.until("the first panel", &|seen| {
        building(seen, &task)
            .iter()
            .any(|(_, built, _, _)| *built == 1)
    });
    let root = h.rig.project.root.clone();
    assert!(panel::panel_path(&root, PanelStorage::Committed, "architecture").exists());
    assert!(root.join("docs/architecture.md").exists());
    assert!(!root.join("src/App.tsx").exists(), "only the panel's files");
    assert!(
        !h.rig
            .backend
            .calls()
            .iter()
            .any(|call| matches!(call, FakeBackendCall::CancelRun(_))),
        "a builder whose panel was accepted ends on its own"
    );
    h.until("the countdown", &|seen| {
        panels_steps(seen).contains(&running(&countdown(2, 3)))
    });

    // The rest arrive with the builder's end: one more panel, and one that
    // cannot be drawn.
    h.rig.backend.inner.set_worker_outputs(Ok(vec![
        answer("architecture", "Architecture", architecture, false),
        built("roadmap", "Roadmap"),
        WorkerOutput {
            content: "not a panel".to_string(),
            ..built("next-steps", "Next steps")
        },
    ]));
    h.rig.backend.emit(
        &task,
        TaskEvent::Status {
            task: task.clone(),
            status: TaskStatus::Running {
                stage: Some("check".to_string()),
            },
        },
    );
    h.until("the check", &|seen| {
        panels_steps(seen).contains(&running(CHECKING))
    });
    finish(&h, &task, TaskStatus::Succeeded, &designed());

    // A card then says what was added, like a finished task's: no model
    // turn follows.
    let card = h.message("the card", &|c| matches!(c, MessageContent::Notice { .. }));
    assert_eq!(
        card.content,
        MessageContent::Notice {
            text: format!("Added Architecture and Roadmap. {ASK_ANY_TIME}"),
            tone: NoticeTone::Success,
        }
    );
    assert_eq!(finished(&mut h), fresh);
    assert_eq!(h.rig.reasoner.request_count(), 1, "no turn for the card");
    assert!(panel::panel_path(&root, PanelStorage::Committed, "roadmap").exists());
    // Fenced in the workspace: the stray file is put back.
    assert!(!dir.join("src/App.tsx").exists());
    assert!(lander.calls().contains(&"revert src/App.tsx".to_string()));
    let landed = record(&h, &task);
    assert_eq!(landed.disposition, TaskDisposition::Landed);
    let summary = landed.result.unwrap().summary;
    assert!(
        summary.starts_with(&format!(
            "Added Architecture and Roadmap.\n\n{FIX_THEM}\n- a panel: refused: "
        )),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("Kept out: src/App.tsx. {KEPT_OUT}")),
        "{summary}"
    );
    let all = h.all();
    // It landed like every task: in History, not the ledger.
    assert!(!all.iter().any(|e| matches!(e, Event::DecisionRecorded(r)
        if r.task.as_ref() == Some(&task))));
    assert_eq!(
        building(&all, &task),
        [
            (3, 0, Vec::new(), 0),
            (3, 1, vec!["architecture".to_string()], 0),
            (
                3,
                2,
                vec!["architecture".to_string(), "roadmap".to_string()],
                1
            ),
        ]
    );
    assert!(
        all.iter()
            .any(|e| matches!(e, Event::PanelsBuilding { asked: false, .. }))
    );
    assert_eq!(
        panels_steps(&all),
        [
            running(PLANNING),
            running(&planned_label(3)),
            running(&countdown(3, 3)),
            running(&countdown(2, 3)),
            running(CHECKING),
            running(CHECKING),
            (StepState::Done, Some("2 panels".to_string())),
        ]
    );
    // How long each run's stages took is read for the logs.
    let read: Vec<FakeBackendCall> = h
        .rig
        .backend
        .calls()
        .into_iter()
        .filter(|call| matches!(call, FakeBackendCall::StageTimes(_)))
        .collect();
    assert!(read.contains(&FakeBackendCall::StageTimes("run_plan".to_string())));
    assert!(read.contains(&FakeBackendCall::StageTimes("run_build".to_string())));
    // The starting setup landed too, and git was never asked for anything.
    assert_eq!(
        std::fs::read_to_string(h.rig.project.root.join("index.html")).unwrap(),
        "<h1>Todo</h1>\n"
    );
    assert!(h.rig.vcs.calls().is_empty(), "{:?}", h.rig.vcs.calls());
    h.stop();
}

#[test]
fn a_panel_the_user_asks_for_is_planned_then_built_under_one_card() {
    let rig = with_designer(Rig::new(vec![
        calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            json!({
                "specialist": PANEL_DESIGNER,
                "title": "Make a test panel",
                "task": "One panel that shows how the tests stand."
            }),
        )]),
        reply("I started the panel."),
    ]))
    .with_lander();
    // An existing panel the task does not name stays as it is.
    let roadmap = panel::PanelFile {
        id: "roadmap".to_string(),
        title: "Roadmap".to_string(),
        description: String::new(),
        doc: json!({"components": []}),
    };
    panel::write_panel(&rig.project.root, PanelStorage::Committed, &roadmap).unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make a panel that shows the tests");
    let task = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert!(
        context(&request, "scope")
            .contains("read-only context: don't change their files: roadmap.")
    );
    running_in(&h, &task, "run_plan", "plan");
    let mut planned: Value = serde_json::from_str(&plan(&["tests"])).unwrap();
    planned["notes"] = json!("The tests panel shows nothing until the tests run once.");
    finish(&h, &task, TaskStatus::Succeeded, &planned.to_string());

    // The builder starts at once, on the same task, in a fresh copy.
    let builder = h.rig.backend.wait_started(2)[1].clone();
    assert_eq!(builder.task, task);
    let lander = h.rig.fs_lander.clone().unwrap();
    let workspace = polywright_core::landing::Lander::find(lander.as_ref(), &task).unwrap();
    assert_eq!(builder.workdir, workspace.dir);
    assert!(h.rig.vcs.calls().is_empty(), "git is not touched");
    running_in(&h, &task, "run_build", "build");
    h.rig.backend.inner.set_worker_outputs(Ok(vec![
        built("tests", "Tests"),
        built("roadmap", "Roadmap v2"),
    ]));
    finish(&h, &task, TaskStatus::Succeeded, "Built it.");
    // Its card, and what the agent reads of it, say what it built.
    // The planner's notes are said too.
    h.message("the task's card", &|c| {
        matches!(c, MessageContent::TaskFinished { summary, .. } if summary.starts_with(&format!(
            "Built it.\n\nAdded Tests.\n\n{OUTSIDE}\n- roadmap: it is an existing panel"
        )) && summary.ends_with("The tests panel shows nothing until the tests run once."))
    });
    let saved = record(&h, &task);
    let report = crate::tasks::task_report(&saved, saved.result.as_ref().unwrap());
    assert!(report.contains("Added Tests."), "{report}");
    // The panel landed while it was built, and that counts as landing.
    assert!(
        report.ends_with("the user can undo them in History."),
        "{report}"
    );
    assert!(saved.landed_files() > 0, "{report}");
    assert_eq!(saved.disposition, TaskDisposition::Landed);
    // The panel is in the project.
    let root = h.rig.project.root.clone();
    assert!(panel::panel_path(&root, PanelStorage::Committed, "tests").exists());
    let all = h.all();
    assert_eq!(
        building(&all, &task),
        [(1, 0, Vec::new(), 0), (1, 1, vec!["tests".to_string()], 0)]
    );
    assert!(
        all.iter()
            .any(|e| matches!(e, Event::PanelsBuilding { asked: true, .. }))
    );
    // One card, and not part of setting a project up: no step reports.
    let cards = all
        .iter()
        .filter(|e| {
            matches!(e, Event::MessageAdded { message, .. }
                if matches!(message.content, MessageContent::TaskStarted { .. }))
        })
        .count();
    assert_eq!(cards, 1);
    assert!(progress(&all).is_empty());
    h.stop();
}

/// A new project without a scaffold whose designer started; returns the
/// harness, the Project Agent's conversation and the designer's task.
fn designing(then: Vec<Step>) -> (Harness, ConversationId, TaskId) {
    let mut h = unscaffolded(then, ready());
    let (fresh, _) = project_agent_opened(&mut h);
    let task = h.task_started();
    running_in(&h, &task, "run_design", "survey");
    (h, fresh, task)
}

/// `task`'s planner hands back `ids`, and its builder starts.
fn planned(h: &Harness, task: &TaskId, ids: &[&str]) {
    let before = h.rig.backend.started().len();
    finish(h, task, TaskStatus::Succeeded, &plan(ids));
    h.rig.backend.wait_started(before + 1);
    running_in(h, task, "run_build", "build");
}

fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 1.0".to_string(),
    }
}

#[test]
fn a_designer_that_fails_or_makes_nothing_fails_the_panels_step_and_nothing_else_makes_them() {
    let failed = || TaskStatus::Failed {
        message: "the plan stage errored".to_string(),
    };
    // The planner fails, plans nothing, or its builder builds nothing.
    let endings: [(Option<&[&str]>, TaskStatus, &str); 3] = [
        (None, failed(), ""),
        (
            None,
            TaskStatus::Succeeded,
            r#"{"panels": [], "notes": "Nothing fits."}"#,
        ),
        (Some(&["architecture"]), failed(), ""),
    ];
    for (ids, status, summary) in endings {
        let kept = match status {
            TaskStatus::Succeeded => TaskDisposition::Landed,
            _ => TaskDisposition::Pending,
        };
        let (mut h, fresh, task) = designing(Vec::new());
        if let Some(ids) = ids {
            planned(&h, &task, ids);
            h.rig.backend.inner.set_worker_outputs(Ok(Vec::new()));
        }
        finish(&h, &task, status, summary);
        assert_eq!(finished(&mut h), fresh);
        // The Project Agent makes no panels of its own: it is never asked.
        h.sync();
        assert_eq!(h.rig.reasoner.request_count(), 1, "only the proposal");
        assert!(h.rig.store.inner.load_workspace().unwrap().views.is_empty());
        // A failed one keeps its workspace for "Land anyway"; one that made
        // nothing lands what it did.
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
    let (mut h, fresh, task) = designing(Vec::new());
    h.rig.lander.fail("land");
    planned(&h, &task, &["architecture"]);
    h.rig
        .backend
        .inner
        .set_worker_outputs(Ok(vec![built("architecture", "Architecture")]));
    finish(&h, &task, TaskStatus::Succeeded, &designed());
    let reason = crate::land::COULD_NOT_LAND;
    let card = h.message("the card", &|c| matches!(c, MessageContent::Notice { .. }));
    assert_eq!(
        card.content,
        MessageContent::Notice {
            text: added_card(&["Architecture"], Some(reason)),
            tone: NoticeTone::Warning,
        }
    );
    assert_eq!(
        added_card(&["Architecture"], Some(reason)),
        "Added Architecture, but they haven't all landed in the project yet: PolyWright \
         couldn't bring this task's changes into your project. Its card shows what is left."
    );
    assert_eq!(finished(&mut h), fresh);
    assert_eq!(h.rig.reasoner.request_count(), 1, "no turn for the card");
    assert_eq!(record(&h, &task).disposition, TaskDisposition::Pending);
    assert_eq!(
        panels_steps(&h.all()).last(),
        Some(&(StepState::Done, Some(format!("{PANELS_WAITING}{reason}"))))
    );
    h.stop();
}

#[test]
fn a_message_sent_while_the_starting_panels_build_is_answered_at_once() {
    let (mut h, fresh, task) = designing(vec![reply("They're on their way.")]);
    planned(&h, &task, &["overview", "pipeline", "calendar"]);
    // The user asks while the builder works: the Project Agent answers on a
    // turn of its own, before the panels are in.
    h.say(&fresh, "How is it going?");
    h.message(
        "the answer",
        &|c| matches!(c, MessageContent::Text { text } if text == "They're on their way."),
    );
    h.turn_finished();
    let requests = h.requests(2);
    assert_eq!(
        requests[1].history.last(),
        Some(&TurnItem::user("How is it going?".to_string()))
    );
    assert!(
        !h.all()
            .iter()
            .any(|e| matches!(e, Event::CreationFinished { .. }))
    );
    // The panels come in after: a card says so, with no model request.
    h.rig.backend.inner.set_worker_outputs(Ok(vec![
        built("overview", "Overview"),
        built("pipeline", "Pipeline"),
        built("calendar", "Calendar"),
    ]));
    finish(&h, &task, TaskStatus::Succeeded, "Built them.");
    let card = h.message("the card", &|c| matches!(c, MessageContent::Notice { .. }));
    assert_eq!(
        card.content,
        MessageContent::Notice {
            text: "Added Overview, Pipeline and Calendar. Ask for any other panel any time."
                .to_string(),
            tone: NoticeTone::Success,
        }
    );
    assert_eq!(finished(&mut h), fresh);
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 2, "no turn for the card");
    assert_eq!(
        panels_steps(&h.all()).last(),
        Some(&(StepState::Done, Some("3 panels".to_string())))
    );
    h.stop();
}

#[test]
fn a_failed_designer_never_keeps_a_message_waiting() {
    let then = vec![gated(reply("First answer.")), reply("Second answer.")];
    let (mut h, fresh, task) = designing(then);
    // The user asks; the answer is still being written when the designer
    // fails.
    h.say(&fresh, "First question");
    h.requests(2);
    finish(
        &h,
        &task,
        TaskStatus::Failed {
            message: "the plan stage errored".to_string(),
        },
        "",
    );
    h.until("setting up to finish", &|seen| {
        seen.iter()
            .any(|e| matches!(e, Event::CreationFinished { .. }))
    });
    h.next(
        "the designer's end",
        &|e| matches!(e, Event::TaskUpdated(r) if r.id == task && r.status.is_terminal()),
    );
    h.say(&fresh, "Second question");
    h.message(
        "the second question, queued",
        &|c| matches!(c, MessageContent::Text { text } if text == "Second question"),
    );
    h.rig.reasoner.release();
    h.message(
        "the second answer",
        &|c| matches!(c, MessageContent::Text { text } if text == "Second answer."),
    );
    let requests = h.requests(3);
    assert_eq!(
        requests[2].history.last(),
        Some(&TurnItem::user("Second question".to_string()))
    );
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 3, "no turn for the panels");
    assert_eq!(
        panels_steps(&h.all()).last(),
        Some(&(
            StepState::Failed(PANELS_FAILED.to_string()),
            Some(NO_PANELS_MADE.to_string())
        ))
    );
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
                "Todo is set up, but its starting setup hasn't fully landed yet: {}. Its card \
                 shows what is left.",
                reason.trim_end_matches('.')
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

#[test]
fn a_scaffold_with_conflicts_is_being_settled() {
    let rig = creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        reply("Hello."),
    ]);
    rig.lander.script_land(polywright_core::landing::Landing {
        conflicts: vec![polywright_core::landing::Conflict {
            path: "README.md".to_string(),
            base: None,
            ours: Some("mine\n".to_string()),
            theirs: Some("theirs\n".to_string()),
            marked: None,
            binary: false,
        }],
        ..polywright_core::landing::Landing::default()
    });
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    finish(&h, &scaffold, TaskStatus::Succeeded, "Scaffolded.");
    let (_, messages) = project_agent_opened(&mut h);
    match &messages[0].content {
        MessageContent::Notice { text, .. } => {
            assert!(text.contains("1 of its files also changed"), "{text}");
        }
        other => unreachable!("{other:?}"),
    }
    finished(&mut h);
    assert_eq!(
        record(&h, &scaffold).disposition,
        TaskDisposition::Resolving
    );
    h.stop();
}

/// A new project's scaffolder, moved past its plan before Leviath named its
/// run, and the panel planner it started: the harness, the scaffolder and
/// the planner.
fn planning_early(steps: Vec<Step>) -> (Harness, TaskId, TaskId) {
    let mut all = vec![calls(vec![call("p", PROPOSE_PROJECT, proposal())])];
    all.extend(steps);
    let rig = with_designer(creator_rig(all));
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    h.rig.backend.emit(
        &scaffold,
        TaskEvent::Status {
            task: scaffold.clone(),
            status: TaskStatus::Running {
                stage: Some("build".to_string()),
            },
        },
    );
    let planner = h.task_started();
    // With no run to read, the proposal is the planner's source.
    let request = h.rig.backend.wait_started(2)[1].clone();
    assert!(
        !request
            .context
            .iter()
            .any(|(key, _)| key == "scaffold_plan")
    );
    let read = h.rig.backend.calls();
    assert!(
        !read
            .iter()
            .any(|call| matches!(call, FakeBackendCall::RunRegion { .. }))
    );
    (h, scaffold, planner)
}

#[test]
fn a_planned_designer_waiting_for_its_scaffold_can_be_stopped() {
    let (mut h, scaffold, planner) = planning_early(Vec::new());
    running_in(&h, &planner, "run_plan", "plan");
    finish(&h, &planner, TaskStatus::Succeeded, &plan(&["roadmap"]));
    h.until("the plan", &|seen| {
        panels_steps(seen).contains(&running(&planned_label(1)))
    });
    // No run is going: it stops at once.
    h.send(polywright_core::Command::CancelTask(planner.clone()));
    h.next("the stop", &|e| {
        matches!(e, Event::TaskUpdated(r) if r.id == planner && r.status == TaskStatus::Cancelled)
    });
    assert!(
        !h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::Cancel(planner.clone()))
    );
    // Once the scaffold lands, the step says no panels were made: the
    // Project Agent never makes them itself.
    finish(&h, &scaffold, TaskStatus::Succeeded, "Scaffolded.");
    finished(&mut h);
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 1, "only the proposal");
    assert_eq!(
        panels_steps(&h.all()).last(),
        Some(&(
            StepState::Failed(PANELS_FAILED.to_string()),
            Some(NO_PANELS_MADE.to_string())
        ))
    );
    assert_eq!(h.rig.backend.started().len(), 2, "no builder");
    h.stop();
}

#[test]
fn a_planner_that_ends_before_the_scaffold_lands_fails_the_panels_step() {
    let (mut h, scaffold, planner) = planning_early(Vec::new());
    // A later scaffold stage starts nothing more.
    h.rig.backend.emit(
        &scaffold,
        TaskEvent::Status {
            task: scaffold.clone(),
            status: TaskStatus::Running {
                stage: Some("verify".to_string()),
            },
        },
    );
    finish(
        &h,
        &planner,
        TaskStatus::Failed {
            message: "survey errored".to_string(),
        },
        "",
    );
    h.next(
        "the planner's end",
        &|e| matches!(e, Event::TaskUpdated(r) if r.id == planner && r.status.is_terminal()),
    );
    finish(&h, &scaffold, TaskStatus::Succeeded, "Scaffolded.");
    finished(&mut h);
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 1, "only the proposal");
    assert_eq!(
        panels_steps(&h.all()).last(),
        Some(&(
            StepState::Failed(PANELS_FAILED.to_string()),
            Some(NO_PANELS_MADE.to_string())
        ))
    );
    assert_eq!(h.rig.backend.started().len(), 2);
    h.stop();
}

#[test]
fn a_planner_that_cannot_start_early_is_started_again_when_setting_up_ends() {
    let steps = vec![calls(vec![call("p", PROPOSE_PROJECT, proposal())])];
    let rig = with_designer(creator_rig(steps));
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    h.rig.lander.fail("open");
    running_in(&h, &scaffold, "run_scaffold", "build");
    h.until("the planner's try", &|seen| {
        panels_steps(seen).contains(&running(PLANNING))
    });
    h.next("the failed start", &|e| {
        matches!(
            e,
            Event::ActivityFinished {
                outcome: polywright_core::ActivityOutcome::Failed { .. },
                ..
            }
        )
    });
    h.rig.lander.clear("open");
    // The scaffold lands, and the designer's start is tried again, now that
    // its workspace can be made; the Project Agent never makes the panels.
    finish(&h, &scaffold, TaskStatus::Succeeded, "Scaffolded.");
    project_agent_opened(&mut h);
    h.task_started();
    assert_eq!(
        h.rig.backend.wait_started(2).len(),
        2,
        "the designer started"
    );
    assert_eq!(h.rig.reasoner.request_count(), 1, "only the proposal");
    h.stop();
}

#[test]
fn a_builder_that_cannot_start_ends_its_task() {
    let rig = with_designer(Rig::new(vec![
        calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            json!({"specialist": PANEL_DESIGNER, "title": "Make a test panel", "task": "Tests."}),
        )]),
        reply("I started it."),
    ]))
    .with_lander();
    let lander = rig.fs_lander.clone().unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make a panel that shows the tests");
    let task = h.task_started();
    // The planner has its copy; the builder's cannot be made.
    lander.fail.set("open");
    running_in(&h, &task, "run_plan", "plan");
    finish(&h, &task, TaskStatus::Succeeded, &plan(&["tests"]));
    h.next(
        "the task's end",
        &|e| matches!(e, Event::TaskUpdated(r) if r.id == task && r.status.is_terminal()),
    );
    let status = record(&h, &task).status;
    let TaskStatus::Failed { message } = status else {
        panic!("{status:?}");
    };
    assert!(message.starts_with(NO_BUILDER), "{message}");
    assert_eq!(h.rig.backend.started().len(), 1);
    h.stop();
}

/// Where an older version's task `task` worked: its git worktree, under
/// `.polywright/worktrees/` in the project.
pub(crate) fn worktree(rig: &Rig, task: &TaskId) -> std::path::PathBuf {
    rig.project
        .root
        .join(".polywright")
        .join("worktrees")
        .join(&task.0)
}

/// A rig whose store holds a panel designer task left running as `run`,
/// with the designer in its catalog.
pub(crate) fn left_running(run: &str) -> (Rig, TaskId) {
    let rig = with_designer(Rig::new(Vec::new()));
    let task = TaskId("task_left".to_string());
    let left = TaskRecord {
        id: task.clone(),
        conversation: None,
        specialist: PANEL_DESIGNER.to_string(),
        title: "Make a test panel".to_string(),
        instructions: "Tests.".to_string(),
        constraints: Vec::new(),
        workdir: worktree(&rig, &task),
        branch: Some(format!("polywright/{}", task.0)),
        base: Some(BASE.to_string()),
        created_at: chrono::Utc::now(),
        status: TaskStatus::Running {
            stage: Some(PLANNED_STAGE.to_string()),
        },
        run_id: Some(run.to_string()),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
    };
    rig.store.inner.save_task(&left).unwrap();
    (rig, task)
}

#[test]
fn a_planner_followed_after_a_restart_hands_over_to_its_builder() {
    let (rig, task) = left_running("run_plan");
    let mut h = rig.start();
    h.send(polywright_core::Command::LoadTasks);
    let backend = h.rig.backend.clone();
    polywright_testkit::wait_until("the run to be followed", &mut || {
        !backend.followed().is_empty()
    });
    finish(&h, &task, TaskStatus::Succeeded, &plan(&["tests"]));
    let builder = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(builder.task, task);
    running_in(&h, &task, "run_build", "build");
    h.rig
        .backend
        .inner
        .set_worker_outputs(Ok(vec![built("tests", "Tests")]));
    finish(&h, &task, TaskStatus::Succeeded, &designed());
    h.next("the end", &|e| {
        matches!(e, Event::TaskUpdated(r) if r.id == task && r.status == TaskStatus::Succeeded)
    });
    let summary = record(&h, &task).result.unwrap().summary;
    assert!(summary.starts_with("Added Tests."), "{summary}");
    h.stop();
}

#[test]
fn a_builder_followed_after_a_restart_is_read_when_it_ends() {
    let (rig, task) = left_running("run_build");
    rig.backend
        .inner
        .on_worker_outputs(Ok(vec![built("tests", "Tests")]));
    let mut h = rig.start();
    h.send(polywright_core::Command::LoadTasks);
    let backend = h.rig.backend.clone();
    polywright_testkit::wait_until("the run to be followed", &mut || {
        !backend.followed().is_empty()
    });
    finish(&h, &task, TaskStatus::Succeeded, &designed());
    h.next("the end", &|e| {
        matches!(e, Event::TaskUpdated(r) if r.id == task && r.status == TaskStatus::Succeeded)
    });
    let summary = record(&h, &task).result.unwrap().summary;
    assert!(summary.starts_with("Added Tests."), "{summary}");
    let worktree = worktree(&h.rig, &task);
    assert!(panel::panel_path(&worktree, PanelStorage::Committed, "tests").exists());
    // Nothing planned is known: the count is what was built.
    assert_eq!(building(&h.all(), &task), [(0, 1, Vec::new(), 0)]);
    h.stop();
}

#[test]
fn a_plan_that_comes_after_its_scaffold_landed_is_built_at_once() {
    let (mut h, scaffold, planner) = planning_early(vec![reply("Added Roadmap.")]);
    running_in(&h, &planner, "run_plan", "survey");
    // The scaffold lands first: nothing to build yet.
    finish(&h, &scaffold, TaskStatus::Succeeded, "Scaffolded.");
    project_agent_opened(&mut h);
    // The planner's own summary stage is not the builder checking.
    h.rig.backend.emit(
        &planner,
        TaskEvent::Status {
            task: planner.clone(),
            status: TaskStatus::Running {
                stage: Some("summary".to_string()),
            },
        },
    );
    assert_eq!(h.rig.backend.started().len(), 2);
    finish(&h, &planner, TaskStatus::Succeeded, &plan(&["roadmap"]));
    let builder = h.rig.backend.wait_started(3)[2].clone();
    assert_eq!(builder.task, planner);
    running_in(&h, &planner, "run_build", "build");
    h.rig
        .backend
        .inner
        .set_worker_outputs(Ok(vec![built("roadmap", "Roadmap")]));
    finish(&h, &planner, TaskStatus::Succeeded, &designed());
    finished(&mut h);
    // Checking comes only once its panel is in.
    assert_eq!(
        panels_steps(&h.all()),
        [
            running(PLANNING),
            running(&planned_label(1)),
            running(&countdown(1, 1)),
            running(CHECKING),
            (StepState::Done, Some("1 panel".to_string())),
        ]
    );
    h.stop();
}

/// A weekly video channel's proposal: no code anywhere.
fn video_channel() -> Value {
    json!({
        "name": "Clip Notes",
        "description": "A weekly YouTube channel reviewing indie games.",
        "kind": "a weekly YouTube channel",
        "stack": ["DaVinci Resolve", "OBS", "YouTube Studio"],
        "rationale": "One episode a week, edited in Resolve.",
        "autonomy": "guide_me",
        "scaffold": "Create footage/, edits/ and thumbnails/ folders and an episode checklist."
    })
}

/// What each workflow recipe's file holds for the channel.
const CHANNEL_FILES: [(&str, &str); 3] = [
    (
        ".polywright/panels/pipeline/items.json",
        r#"{"summary": "2 due this week", "progress": 0.25, "stages": ["Footage", "Rough cut", "Final", "Published"], "counts": [2, 1, 0, 1], "items": [{"title": "Episode 12", "stage": "Rough cut", "owner": "Sam", "due": "Oct 24", "next": "Color grade"}]}"#,
    ),
    (
        ".polywright/panels/calendar/schedule.json",
        r#"{"next": "Episode 12 publishes Fri Oct 24", "upcoming": [{"date": "Fri Oct 24", "time": "9:00", "title": "Episode 12", "where": "YouTube", "status": "Scheduled"}], "done": []}"#,
    ),
    (
        ".polywright/panels/assets/assets.json",
        r#"{"summary": "48 files, 6 to review", "types": ["Footage", "Thumbnails"], "counts": [30, 18], "assets": [{"name": "ep12-a-roll.mov", "type": "Footage", "status": "To review", "where": "footage/ep12/", "updated": "Oct 18"}]}"#,
    ),
];

#[test]
fn a_weekly_video_channel_gets_a_pipeline_a_calendar_and_assets_and_no_test_panel() {
    let rig = with_designer(creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, video_channel())]),
        reply("Added Pipeline, Calendar and Assets."),
    ]))
    .with_lander();
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "My weekly game review channel");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    running_in(&h, &scaffold, "run_setup", "build");
    let task = h.task_started();

    // The planner is told what the project is, and pipeui's recipes.
    let request = h.rig.backend.wait_started(2)[1].clone();
    let asked = context(&request, "request");
    assert!(asked.contains("Kind: a weekly YouTube channel"), "{asked}");
    let recipes = context(&request, "recipes");
    assert!(recipes.contains("- json-table (data): "), "{recipes}");
    // What suits a channel's media comes before what suits software.
    let at = |name: &str| recipes.find(&format!("- {name} (")).unwrap();
    assert!(at("content-pipeline") < at("check-runner"), "{recipes}");
    // It plans the channel's workflow: where each episode stands, what is
    // scheduled, and the footage it keeps.
    finish(
        &h,
        &task,
        TaskStatus::Succeeded,
        &plan(&["pipeline", "calendar", "assets"]),
    );
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    let builder = h.rig.backend.wait_started(3)[2].clone();
    let briefs: Value = serde_json::from_str(&context(&builder, "briefs")).unwrap();
    for (item, id) in briefs
        .as_array()
        .unwrap()
        .iter()
        .zip(["pipeline", "calendar", "assets"])
    {
        assert_eq!(item["id"], id);
        // No pipeui recipe has these names, so no recipe is handed over.
        let path = format!("{}/{id}.md", crate::builder_briefs::BUILDER_BRIEFS_DIR);
        let whole = std::fs::read_to_string(builder.workdir.join(path)).unwrap();
        assert!(!whole.contains("# The recipe"), "{whole}");
    }

    // Each builder writes its panel's data file and answers with its panel.
    running_in(&h, &task, "run_build", "build");
    let lander = h.rig.fs_lander.clone().unwrap();
    let workspace = polywright_core::landing::Lander::find(lander.as_ref(), &task).unwrap();
    for (path, text) in CHANNEL_FILES {
        put(&workspace.dir, path, text);
    }
    let answers: Vec<WorkerOutput> = ["Pipeline", "Calendar", "Assets"]
        .iter()
        .zip(CHANNEL_FILES)
        .map(|(title, (path, _))| {
            let document = json!({
                "pipeui": 1,
                "ui": {"kind": "code", "id": "data", "language": "json"},
                "sources": {"file": {"kind": "file", "path": path}},
                "pipes": [{"from": "file.value", "to": "data.value"}]
            });
            answer(&title.to_lowercase(), title, document, false)
        })
        .collect();
    h.rig.backend.inner.set_worker_outputs(Ok(answers));
    finish(&h, &task, TaskStatus::Succeeded, &designed());
    finished(&mut h);

    // The three panels landed with their files; no test panel did.
    let root = h.rig.project.root.clone();
    for (path, _) in CHANNEL_FILES {
        assert!(root.join(path).exists(), "{path}");
    }
    for id in ["pipeline", "calendar", "assets"] {
        assert!(
            panel::panel_path(&root, PanelStorage::Committed, id).exists(),
            "{id}"
        );
    }
    assert!(!panel::panel_path(&root, PanelStorage::Committed, "test-health").exists());
    let summary = record(&h, &task).result.unwrap().summary;
    assert!(
        summary.starts_with("Added Pipeline, Calendar and Assets."),
        "{summary}"
    );
    h.stop();
}
