//! The panel designer: at creation, after the first scaffold lands, and when
//! the Project Agent dispatches it later.

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{
    DISPATCH_SPECIALIST, PANEL_BUILDER_STAGE, PROPOSE_PROJECT, PROPOSE_VIEW,
};
use polywright_backend::{SpecialistDefinition, TaskEvent, TurnItem, WorkerOutput};
use polywright_core::conversation::{CreatorMode, MessageContent, NoticeTone};
use polywright_core::landing::FileChange as Landed;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};
use polywright_core::{ConversationId, Event, TaskId};
use serde_json::json;

use super::creator::{
    accept_proposal, creator_rig, finished, progress, project_agent_opened, proposal,
    start_creator, step, view,
};
use super::support::*;
use crate::creator::SCAFFOLD_WAITING;
use crate::fence::recipe_brief;
use crate::generate::{
    BUILDING, CHECKING, DESIGN_TASK, DESIGN_TITLE, DESIGNING, GENERATE, PANELS_WAITING,
    STARTING_REQUEST, summarize,
};
use crate::panels::{FIX_THEM, KEPT_OUT, OUTSIDE, PANEL_DESIGNER};

/// The catalog's panel designer, as the fakes run it.
fn designer() -> SpecialistDefinition {
    SpecialistDefinition {
        id: PANEL_DESIGNER.to_string(),
        name: "Panel designer".to_string(),
        description: "designs panels".to_string(),
        read_only: false,
        graph: json!({"stages": ["survey"]}),
    }
}

/// `rig`, with the panel designer in its catalog.
fn with_designer(mut rig: Rig) -> Rig {
    rig.catalog.specialists.push(designer());
    rig
}

/// A builder's answer: one panel.
fn built(id: &str, title: &str) -> WorkerOutput {
    WorkerOutput {
        run_id: format!("run_{id}"),
        stage: PANEL_BUILDER_STAGE.to_string(),
        content: json!({
            "id": id,
            "title": title,
            "description": "Made for this project",
            "a2ui": {"components": [{"id": "root", "component": "Text", "text": title}]}
        })
        .to_string(),
    }
}

/// The designer's own answer.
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
fn finish(h: &Harness, task: &TaskId, status: TaskStatus, summary: &str) {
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

/// A new project with no scaffold, the designer in the catalog, and the
/// Project Agent's first turn playing `then`; accepted, until the designer
/// starts or setting up is over.
fn unscaffolded(then: Vec<Step>, status: BackendStatus) -> Harness {
    let mut empty = proposal();
    empty["scaffold"] = json!("");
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
fn record(h: &Harness, task: &TaskId) -> TaskRecord {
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

#[test]
fn a_new_project_lands_its_scaffold_then_its_designed_panels() {
    let rig = with_designer(creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        // The Project Agent's first turn: what the designer added.
        reply("Added Architecture and Roadmap. Ask for any other panel any time."),
        // The message carried over from the interview.
        reply("Noted."),
    ]));
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    h.say(&creator, "Make it fast");
    h.message(
        "the queued message",
        &|c| matches!(c, MessageContent::Text { text } if text == "Make it fast"),
    );
    finish(&h, &scaffold, TaskStatus::Succeeded, "Scaffolded.");
    let (fresh, messages) = project_agent_opened(&mut h);
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text: "Todo is set up. The scaffold is in your project.".to_string(),
            tone: NoticeTone::Success,
        }
    );

    // The designer starts at once, in the Project Agent's conversation, with
    // the proposal the user accepted; nothing runs in the conversation until
    // it is done.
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
    assert!(request.unattended);
    let context = |name: &str| {
        request
            .context
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, text)| text.clone())
            .unwrap()
    };
    assert!(context("project").contains("name = \"Todo\""));
    let asked = context("request");
    assert!(asked.starts_with(STARTING_REQUEST), "{asked}");
    for part in [
        "Name: Todo",
        "Kind: static web app",
        "Stack: html, javascript",
        "Scaffold: Create index.html",
    ] {
        assert!(asked.contains(part), "{asked}");
    }
    assert_eq!(context("storage"), "committed");
    // Boxed in: new panels only, from the recipes.
    assert!(
        context("scope").starts_with(
            "Existing panels you may change: none.\nNew panels you may create: at most 4."
        ),
        "{}",
        context("scope")
    );
    assert_eq!(context("recipes"), recipe_brief());
    assert_eq!(record(&h, &task).conversation, Some(fresh.clone()));
    assert_eq!(h.rig.reasoner.request_count(), 1, "the agent waits");

    // Its steps show on the Panels step, with the builders it fans out to.
    let event = |event: TaskEvent| h.rig.backend.emit(&task, event);
    let running_in = |stage: &str| TaskEvent::Status {
        task: task.clone(),
        status: TaskStatus::Running {
            stage: Some(stage.to_string()),
        },
    };
    let builders = |running: u32| TaskEvent::SubAgents {
        task: task.clone(),
        running,
    };
    event(TaskEvent::Accepted {
        task: task.clone(),
        run_id: "run_design".to_string(),
    });
    event(running_in("survey"));
    event(running_in("build"));
    event(builders(3));
    event(builders(1));
    event(TaskEvent::Activity {
        task: task.clone(),
        detail: "write_file".to_string(),
    });
    event(running_in("check"));
    h.until("the check", &|seen| {
        panels_steps(seen).contains(&running(CHECKING))
    });
    h.rig.backend.inner.on_worker_outputs(Ok(vec![
        built("architecture", "Architecture"),
        built("roadmap", "Roadmap"),
        WorkerOutput {
            content: "not a panel".to_string(),
            ..built("broken", "Broken")
        },
    ]));
    // A builder strayed outside docs/ and the panel files.
    h.rig.lander.set_changes(
        &task,
        vec![
            Landed::Added("docs/architecture.md".to_string()),
            Landed::Modified("src/App.tsx".to_string()),
        ],
    );
    finish(&h, &task, TaskStatus::Succeeded, &designed());

    // The Project Agent then says what was added, ahead of the carried
    // message.
    h.message(
        "the summary",
        &|c| matches!(c, MessageContent::Text { text } if text.starts_with("Added Architecture")),
    );
    assert_eq!(finished(&mut h), fresh);
    h.message(
        "the carried message's reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Noted."),
    );
    let requests = h.requests(3);
    let titles = ["Architecture".to_string(), "Roadmap".to_string()];
    assert_eq!(
        requests[1].history,
        vec![TurnItem::User {
            text: summarize(&titles, None)
        }]
    );
    assert!(requests[2].history.contains(&TurnItem::User {
        text: "Make it fast".to_string()
    }));

    // The panels were written into the designer's workspace, which was
    // fenced and then landed like every task, and closed.
    assert!(
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::WorkerOutputs("run_design".to_string()))
    );
    let calls = h.rig.lander.calls();
    let at = |call: &str| calls.iter().position(|c| c == call).unwrap();
    let fenced = at(&format!("revert {} src/App.tsx", task.0));
    let landed_at = at(&format!("land {}", task.0));
    assert!(fenced < landed_at, "{calls:?}");
    assert!(landed_at < at(&format!("close {}", task.0)), "{calls:?}");
    let landed = record(&h, &task);
    assert_eq!(landed.disposition, TaskDisposition::Landed);
    assert_eq!(
        landed.landing.as_ref().unwrap().files,
        ["docs/architecture.md"]
    );
    let summary = landed.result.unwrap().summary;
    assert!(
        summary.starts_with(&format!(
            "Added Architecture and Roadmap.\n\n{FIX_THEM}\n- a panel: "
        )),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("Kept out: src/App.tsx. {KEPT_OUT}")),
        "{summary}"
    );
    assert!(
        summary.ends_with("The roadmap fills in as tasks land."),
        "{summary}"
    );

    let all = h.all();
    // The new panels are shown, from the project.
    assert!(all.iter().any(|e| matches!(e, Event::Workspace(_))));
    assert_eq!(
        panels_steps(&all),
        [
            running(DESIGNING),
            running(BUILDING),
            running("Building 3 panels"),
            running(CHECKING),
            (StepState::Done, Some("2 panels".to_string())),
        ]
    );
    assert!(all.iter().any(|e| matches!(e, Event::TaskUpdated(r)
        if r.id == task && r.sub_agents == 3)));
    h.stop();
}

/// A new project without a scaffold whose designer started; returns the
/// harness, the Project Agent's conversation and the designer's task.
fn designing(then: Vec<Step>) -> (Harness, ConversationId, TaskId) {
    let mut h = unscaffolded(then, ready());
    let (fresh, _) = project_agent_opened(&mut h);
    let task = h.task_started();
    h.rig.backend.emit(
        &task,
        TaskEvent::Accepted {
            task: task.clone(),
            run_id: "run_design".to_string(),
        },
    );
    (h, fresh, task)
}

fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 1.0".to_string(),
    }
}

/// The Project Agent making the panels itself: one view, then a reply.
fn generating() -> Vec<Step> {
    vec![
        calls(vec![call("v", PROPOSE_VIEW, view("roadmap"))]),
        reply("Added a roadmap."),
    ]
}

#[test]
fn a_designer_that_fails_or_makes_nothing_leaves_the_panels_to_the_project_agent() {
    for (status, outputs, disposition) in [
        (
            TaskStatus::Failed {
                message: "the plan stage errored".to_string(),
            },
            vec![built("architecture", "Architecture")],
            TaskDisposition::Pending,
        ),
        (TaskStatus::Succeeded, Vec::new(), TaskDisposition::Landed),
    ] {
        let (mut h, fresh, task) = designing(generating());
        h.rig.backend.inner.on_worker_outputs(Ok(outputs));
        finish(&h, &task, status, "");
        assert_eq!(finished(&mut h), fresh);
        let requests = h.requests(2);
        assert_eq!(
            requests[1].history,
            vec![TurnItem::User {
                text: GENERATE.to_string()
            }]
        );
        // A failed one keeps its workspace for "Land anyway"; one that made
        // nothing lands what it did.
        assert_eq!(record(&h, &task).disposition, disposition);
        let steps = panels_steps(&h.all());
        assert_eq!(
            steps[steps.len() - 2..],
            [
                (StepState::Running, None),
                (StepState::Done, Some("1 panel".to_string()))
            ]
        );
        h.stop();
    }
}

#[test]
fn a_designer_that_cannot_start_leaves_the_panels_to_the_project_agent() {
    // Leviath is not there.
    let missing = BackendStatus::NotInstalled {
        hint: "brew install leviath".to_string(),
    };
    let mut h = unscaffolded(generating(), missing);
    finished(&mut h);
    assert!(h.rig.backend.started().is_empty());
    assert_eq!(
        panels_steps(&h.all()),
        [
            (StepState::Running, None),
            (StepState::Done, Some("1 panel".to_string()))
        ]
    );
    h.stop();

    // Its worktree cannot be made.
    let mut empty = proposal();
    empty["scaffold"] = json!("");
    let rig = with_designer(creator_rig(vec![calls(vec![call(
        "p",
        PROPOSE_PROJECT,
        empty,
    )])]));
    rig.lander.fail("open");
    for step in generating() {
        rig.reasoner.push(step);
    }
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    finished(&mut h);
    let steps = panels_steps(&h.all());
    assert_eq!(steps[0], running(DESIGNING));
    assert_eq!(
        steps.last(),
        Some(&(StepState::Done, Some("1 panel".to_string())))
    );
    h.stop();
}

#[test]
fn designed_panels_that_cannot_land_say_why() {
    let (mut h, fresh, task) = designing(vec![reply("Added Architecture.")]);
    h.rig.lander.fail("land");
    h.rig
        .backend
        .inner
        .on_worker_outputs(Ok(vec![built("architecture", "Architecture")]));
    finish(&h, &task, TaskStatus::Succeeded, &designed());
    assert_eq!(finished(&mut h), fresh);
    let reason = crate::land::COULD_NOT_LAND;
    let titles = ["Architecture".to_string()];
    assert_eq!(
        h.requests(2)[1].history,
        vec![TurnItem::User {
            text: summarize(&titles, Some(reason))
        }]
    );
    assert!(summarize(&titles, Some(reason)).contains("haven't all landed"));
    assert_eq!(record(&h, &task).disposition, TaskDisposition::Pending);
    assert_eq!(
        panels_steps(&h.all()).last(),
        Some(&(StepState::Done, Some(format!("{PANELS_WAITING}{reason}"))))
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
                "Todo is set up, but its scaffold hasn't fully landed yet: {reason}. Its card \
                 shows what is left."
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

#[test]
fn a_designer_the_project_agent_dispatches_lands() {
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
    ]));
    // An existing panel the task does not name stays as it is.
    let roadmap = panel::PanelFile {
        id: "roadmap".to_string(),
        title: "Roadmap".to_string(),
        description: String::new(),
        a2ui: json!({"components": []}),
    };
    panel::write_panel(&rig.project.root, PanelStorage::Committed, &roadmap).unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make a panel that shows the tests");
    let task = h.task_started();
    // It wrote the doc its panel shows.
    h.rig.lander.set_changes(
        &task,
        vec![polywright_core::landing::FileChange::Added(
            "docs/tests.md".to_string(),
        )],
    );
    let request = h.rig.backend.wait_started(1)[0].clone();
    let scope = &request
        .context
        .iter()
        .find(|(name, _)| name == "scope")
        .unwrap()
        .1;
    assert!(scope.contains("read-only context: don't change their files: roadmap."));
    h.rig.backend.emit(
        &task,
        TaskEvent::Accepted {
            task: task.clone(),
            run_id: "run_tests".to_string(),
        },
    );
    h.rig.backend.emit(
        &task,
        TaskEvent::Status {
            task: task.clone(),
            status: TaskStatus::Running {
                stage: Some("build".to_string()),
            },
        },
    );
    h.rig.backend.inner.on_worker_outputs(Ok(vec![
        built("tests", "Tests"),
        built("roadmap", "Roadmap v2"),
    ]));
    finish(&h, &task, TaskStatus::Succeeded, "Built it.");
    // The task's card says what it built; what the agent reads of it (in its
    // context, or from task_status) says it landed.
    h.message("the task's card", &|c| {
        matches!(c, MessageContent::TaskFinished { summary, .. } if summary.starts_with(&format!(
            "Built it.\n\nAdded Tests.\n\n{OUTSIDE}\n- roadmap: it is an existing panel"
        )))
    });
    let saved = record(&h, &task);
    let report = crate::tasks::task_report(&saved, saved.result.as_ref().unwrap());
    assert!(
        report.ends_with("the user can undo them in History."),
        "{report}"
    );
    assert_eq!(saved.disposition, TaskDisposition::Landed);
    // Not part of setting a project up: no step reports.
    assert!(progress(&h.all()).is_empty());
    h.stop();
}
