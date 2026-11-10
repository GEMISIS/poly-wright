//! A new project starts blank, end to end with the fake backend: its
//! proposal is accepted, the scaffolder sets up hello world (and what it
//! wrote inside a kind's folder is put back), its jobs and panels are
//! planned, and it opens with no item made. Then the one guided first
//! step: the user describes what they are making, the Project Agent's
//! fenced turn proposes a structure, and nothing exists until they approve.

use polywright_backend::tools::{DISPATCH_SPECIALIST, PROPOSE_PROJECT, PROPOSE_STRUCTURE};
use polywright_core::conversation::{Answer, CreatorMode, MessageContent};
use polywright_core::creation::{FirstStep, SCAFFOLD_TASK};
use polywright_core::item::ItemKey;
use polywright_core::kind::COMMAND;
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::TaskStatus;
use polywright_core::worker::CreationStep;
use polywright_core::{Command, ConversationId, Event};
use polywright_testkit::wait_until;
use serde_json::{Value, json};

use super::creator::{accept_proposal, creator_rig, project_agent_opened, start_creator};
use super::designer::{finish, with_designer};
use super::jobs_first::{design, designed, jobs, latest, started};
use super::support::*;
use crate::creator::KIND_FOLDERS;
use crate::first_step::{
    FIRST_STEP_FENCE, FIRST_STEP_MARK, FIRST_TASKS, NOT_PROPOSED, OFFER, PANELS_TITLE, START_ONE,
};
use crate::focus::SCAFFOLD_KIND_NOTE;
use crate::generate::NO_DESIGNER;
use crate::panels::PANEL_DESIGNER;

/// A small game with one kind of its own, no agents, and a hello-world
/// starting setup.
fn game() -> Value {
    json!({
        "name": "Slimes",
        "description": "A tiny platformer.",
        "kind": "2D platformer game",
        "tools": ["javascript"],
        "rationale": "The user wants a game.",
        "autonomy": "balanced",
        "starting_setup": "index.html and app.js that show hello world.",
        "kinds": [{"id": "enemy", "name": "Enemy",
                   "fields": [{"name": "title", "type": "string"},
                              {"name": "hp", "type": "integer", "default": "3",
                               "minimum": 1.0, "maximum": 10.0}],
                   "parts": [{"name": "sprite", "accepts": "image/png", "contract": "image@1", "spec": {"width": 64, "height": 64}}],
                   "folder": "enemies"}]
    })
}

/// The structure the Project Agent proposes: two enemies (one whose hit
/// points are no number), one panel, two tasks.
fn structure() -> Value {
    json!({
        "summary": "A platformer with one slime to start.",
        "items": [{"kind": "enemy", "item": "slime", "name": "Slime", "fields": {"hp": 3}},
                  {"kind": "enemy", "item": "ghost", "fields": {"title": "Ghost", "hp": "lots"}}],
        "panels": [{"id": "enemies", "title": "Enemies", "what": "edit each enemy's hp and sprite"}],
        "tasks": [
            {"title": "Draw the slime", "what": "its 64x64 sprite", "specialist": "coder"},
            {"title": "Lay out level one", "what": "a short level with the slime"}
        ]
    })
}

/// Set the game up through to its first-step offer, with `then` the
/// Project Agent's scripted turns after it, and the panel designer in the
/// catalog or not: the harness and its conversation.
fn set_up(then: Vec<Step>, designer: bool) -> (Harness, ConversationId) {
    let mut steps = vec![calls(vec![call("p", PROPOSE_PROJECT, game())])];
    steps.extend(then);
    let mut rig = creator_rig(steps).with_lander();
    rig.catalog = jobs_catalog();
    if designer {
        rig = with_designer(rig);
    }
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A platformer");
    accept_proposal(&mut h, &creator);
    // The job deriver and the scaffolder start together, once the model is
    // in: the jobs read the kinds, the workflow and the agents, never the
    // scaffold.
    let (first, second) = (h.task_started(), h.task_started());
    let (scaffold, deriver) = match started(&h, &first).specialist.as_str() {
        "scaffolder" => (first, second),
        _ => (second, first),
    };
    assert_eq!(started(&h, &deriver).specialist, "job-deriver");
    // The scaffolder is told the kinds' folders are not its to write in.
    // It writes hello world, and a sprite into the enemies folder.
    let request = started(&h, &scaffold);
    assert_eq!(request.specialist, "scaffolder");
    assert_eq!(
        request.constraints,
        [format!("{KIND_FOLDERS} enemies.")],
        "{:?}",
        request.constraints
    );
    std::fs::write(request.workdir.join("index.html"), "<h1>Hello</h1>\n").unwrap();
    std::fs::create_dir_all(request.workdir.join("enemies")).unwrap();
    std::fs::write(request.workdir.join("enemies/slime.png"), b"\x89PNG").unwrap();
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    let (home, _) = project_agent_opened(&mut h);
    // Hello world landed; the sprite did not, and the task says so.
    let root = h.rig.project.root.clone();
    wait_until("hello world to land", &mut || {
        root.join("index.html").exists()
    });
    assert!(
        !root.join("enemies/slime.png").exists(),
        "the sprite was put back"
    );
    let tasks = h.rig.store.inner.load_tasks().unwrap();
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    let scaffold = tasks
        .iter()
        .find(|task| Some(&task.id) == record.task(SCAFFOLD_TASK))
        .expect("the scaffold task");
    let notes = &scaffold.result.as_ref().unwrap().notes;
    assert_eq!(
        notes,
        &[format!("{SCAFFOLD_KIND_NOTE} enemies/slime.png.")],
        "{notes:?}"
    );
    // Then the jobs come in, and the panels and the review follow, as for
    // any project.
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    if designer {
        let designer = h.task_started();
        design(
            &mut h,
            &designer,
            &[("enemies", Some("enemy"))],
            &designed(&[("enemies", &["tune-enemy"])]),
        );
    }
    settle(&mut h);
    (h, home)
}

#[test]
fn jobs_worked_out_while_the_scaffolder_runs_wait_for_it_before_the_panels() {
    // The jobs need no scaffold, so they are worked out beside it; the
    // panels are planned in the Project Agent's conversation, which opens
    // when the scaffold is in, so they wait for it.
    let mut rig = creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, game())])]).with_lander();
    rig.catalog = jobs_catalog();
    let mut h = with_designer(rig).start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A platformer");
    accept_proposal(&mut h, &creator);
    let (first, second) = (h.task_started(), h.task_started());
    let (scaffold, deriver) = match started(&h, &first).specialist.as_str() {
        "scaffolder" => (first, second),
        _ => (second, first),
    };
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    h.until("the jobs", &|seen| {
        latest(seen, CreationStep::Jobs)
            .is_some_and(|progress| progress.state == polywright_core::worker::StepState::Done)
    });
    h.sync();
    let started_now = h.rig.backend.started();
    assert!(
        started_now
            .iter()
            .all(|request| request.specialist != PANEL_DESIGNER),
        "the panels wait for the scaffold"
    );
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    project_agent_opened(&mut h);
    let designer = h.task_started();
    assert_eq!(started(&h, &designer).specialist, PANEL_DESIGNER);
    h.stop();
}

/// The game with one agent the proposal names, accepted: the harness, the
/// interview, the scaffolder's task and the job deriver's.
fn with_an_agent() -> (
    Harness,
    ConversationId,
    polywright_core::TaskId,
    polywright_core::TaskId,
) {
    let mut proposal = game();
    proposal["agents"] = json!([{"id": "tuner", "name": "Tuner",
        "purpose": "Tunes each enemy's hp.", "consumes": [{"kind": "enemy"}],
        "produces": [{"kind": "enemy"}], "why": "It balances the game."}]);
    let mut rig =
        creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, proposal)])]).with_lander();
    rig.catalog = jobs_catalog();
    let mut h = with_designer(rig).start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A platformer");
    accept_proposal(&mut h, &creator);
    let tasks = [h.task_started(), h.task_started(), h.task_started()];
    let of = |specialist: &str| {
        let found = tasks
            .iter()
            .find(|task| started(&h, task).specialist == specialist);
        found.cloned().expect(specialist)
    };
    let (scaffold, deriver) = (of("scaffolder"), of("job-deriver"));
    assert!(
        tasks.contains(&of("agent-creator")),
        "the agent is designed beside them"
    );
    (h, creator, scaffold, deriver)
}

/// Wait for the job deriver's card, `task`'s, and say where it went.
fn card_of(h: &mut Harness, task: &polywright_core::TaskId) -> ConversationId {
    let event = h.next("the job deriver's card", &|e| {
        matches!(e, Event::MessageAdded { message, .. }
            if matches!(&message.content, MessageContent::TaskFinished { task: done, .. } if done == task))
    });
    match event {
        Event::MessageAdded { conversation, .. } => conversation,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn jobs_in_after_the_scaffold_are_told_in_the_project_agent_s_conversation() {
    // The interview is over by the time the jobs are in: their card goes to
    // the Project Agent's conversation, not the closed interview. The agent
    // the proposal named, still being designed, counts as seen, so it is
    // never "added" later.
    let (mut h, creator, scaffold, deriver) = with_an_agent();
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    let (home, _) = project_agent_opened(&mut h);
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    let told = card_of(&mut h, &deriver);
    assert_eq!(told, home);
    assert_ne!(told, creator);
    // The card is posted before the jobs are taken in and saved.
    wait_until("the jobs saved", &mut || {
        h.rig.store.inner.load_jobs().unwrap().is_some()
    });
    let saved = h.rig.store.inner.load_jobs().unwrap().unwrap();
    assert!(
        saved.seen.agents.contains(&"tuner".to_string()),
        "{saved:?}"
    );
    assert!(
        saved.offered.agents.contains(&"tuner".to_string()),
        "{saved:?}"
    );
    h.stop();
}

#[test]
fn jobs_in_before_the_scaffold_are_told_in_the_interview_still_under_way() {
    let (mut h, creator, _scaffold, deriver) = with_an_agent();
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    assert_eq!(card_of(&mut h, &deriver), creator);
    let saved = h.rig.store.inner.load_jobs().unwrap().unwrap();
    assert!(
        saved.offered.agents.contains(&"tuner".to_string()),
        "{saved:?}"
    );
    h.stop();
}

/// Wait for setting up to finish, finishing any gap round with no new
/// panel.
fn settle(h: &mut Harness) {
    loop {
        let event = h.next("setting up to finish, or a gap round", &|e| {
            matches!(e, Event::CreationFinished { .. })
                || matches!(e, Event::MessageAdded { message, .. }
                    if matches!(message.content, MessageContent::TaskStarted { .. }))
        });
        match event {
            Event::CreationFinished { .. } => return,
            Event::MessageAdded { message, .. } => {
                if let MessageContent::TaskStarted { task, .. } = message.content {
                    finish(h, &task, TaskStatus::Succeeded, &designed(&[]));
                }
            }
            other => unreachable!("{other:?}"),
        }
    }
}

/// The result the tool call `call` got, from the model's requests.
fn result_for(h: &Harness, call: &str) -> String {
    h.rig
        .reasoner
        .requests()
        .iter()
        .rev()
        .find_map(|request| {
            let answered = request.history.iter().any(|item| {
                matches!(item, polywright_backend::TurnItem::ToolResult { id, .. } if id == call)
            });
            answered.then(|| result_of(request, call).0)
        })
        .unwrap_or_else(|| panic!("no result for {call}"))
}

/// The items of the project's own kinds.
fn own_items(h: &Harness) -> Vec<String> {
    h.rig
        .store
        .inner
        .load_all_items()
        .unwrap()
        .into_iter()
        .filter(|item| item.kind.as_str() != COMMAND)
        .map(|item| item.key().to_string())
        .collect()
}

#[test]
fn a_new_project_opens_blank_with_its_panels_and_one_first_step_that_makes_nothing_unasked() {
    let (mut h, home) = set_up(
        vec![
            // The first step's turn: a dispatch is refused, then the structure
            // is proposed; changed once, proposed again, then accepted.
            calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
            calls(vec![call("s1", PROPOSE_STRUCTURE, structure())]),
            calls(vec![call("s2", PROPOSE_STRUCTURE, structure())]),
            reply("Here is the plan."),
        ],
        true,
    );
    // Blank: no item of its own kind, and no slice was ever planned.
    assert!(own_items(&h).is_empty(), "{:?}", own_items(&h));
    let all = h.all();
    for step in [
        CreationStep::SlicePlan,
        CreationStep::ApproveSlice,
        CreationStep::SliceBuild,
    ] {
        assert_eq!(latest(&all, step), None, "{step:?} is never shown");
    }
    let kinds: Vec<String> = h
        .rig
        .store
        .inner
        .load_kinds()
        .unwrap()
        .iter()
        .map(|kind| kind.id.to_string())
        .collect();
    assert!(kinds.contains(&"enemy".to_string()), "{kinds:?}");
    // The one offer, kept in the record.
    let offer = h.question();
    assert_eq!(offer.prompt, OFFER);
    assert!(offer.options.is_empty() && offer.allow_free_text && offer.long_answer);
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(
        record.first_step,
        Some(FirstStep::Offered {
            question: offer.id.clone()
        })
    );
    h.send(Command::AnswerQuestion {
        conversation: home.clone(),
        question: offer.id,
        answer: Answer::Text("A frog platformer; start with one slime enemy.".to_string()),
    });
    // The turn is fenced: the dispatch is refused, and the model hears the
    // description under its mark.
    let proposal = h.question();
    assert_eq!(result_for(&h, "d"), FIRST_STEP_FENCE);
    let requests = h.rig.reasoner.requests();
    assert!(requests.iter().any(|request| {
        request
            .history
            .contains(&polywright_backend::TurnItem::user(format!(
                "{FIRST_STEP_MARK} A frog platformer; start with one slime enemy."
            )))
    }));
    assert!(
        h.rig
            .backend
            .started()
            .iter()
            .all(|r| r.specialist != "coder")
    );
    let labels: Vec<&str> = proposal.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Create it", "Change something"]);
    assert!(
        proposal.prompt.contains("- enemy/slime: Slime"),
        "{}",
        proposal.prompt
    );
    assert!(own_items(&h).is_empty(), "nothing yet");
    // Changed once: proposed again, still fenced, still nothing made.
    h.send(Command::AnswerQuestion {
        conversation: home.clone(),
        question: proposal.id,
        answer: Answer::Text("add hit points of 5".to_string()),
    });
    let again = h.question();
    assert!(
        again
            .prompt
            .starts_with("Create this structure for Slimes?")
    );
    assert!(own_items(&h).is_empty(), "nothing yet");
    h.send(Command::AnswerQuestion {
        conversation: home.clone(),
        question: again.id,
        answer: Answer::Option(0),
    });
    // Accepted: the item is saved, empty but for its fields; the panel
    // designer builds the panel; the tasks are listed, not started.
    let panels = h.task_started();
    let request = started(&h, &panels);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    assert_eq!(request.title, PANELS_TITLE);
    assert!(
        request.instructions.contains("- Enemies (enemies):"),
        "{}",
        request.instructions
    );
    assert!(
        request.instructions.contains("enemy/slime"),
        "{}",
        request.instructions
    );
    let slime = h
        .rig
        .store
        .inner
        .load_item(&ItemKey::parse("enemy/slime").unwrap())
        .unwrap()
        .expect("the slime");
    assert_eq!(slime.fields["hp"], 3);
    assert_eq!(
        slime.fields["title"], "Slime",
        "its name, in the kind's title"
    );
    assert!(slime.parts.is_empty(), "no content");
    assert_eq!(
        own_items(&h),
        ["enemy/slime"],
        "the ghost's hp is no number"
    );
    let card = h.message(
        "the first tasks",
        &|c| matches!(c, MessageContent::Notice { text, .. } if text.starts_with(FIRST_TASKS)),
    );
    let MessageContent::Notice { text, .. } = card.content else {
        unreachable!()
    };
    assert!(
        text.contains("1. Draw the slime (coder): its 64x64 sprite"),
        "{text}"
    );
    assert!(
        text.contains("2. Lay out level one: a short level"),
        "{text}"
    );
    assert!(text.ends_with(START_ONE), "{text}");
    h.message(
        "the agent's reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Here is the plan."),
    );
    let told = result_for(&h, "s2");
    assert!(
        told.starts_with("Items saved: enemy/slime.\nItems not saved: enemy/ghost: "),
        "{told}"
    );
    assert!(
        told.contains("The panel designer is building the panels enemies (task "),
        "{told}"
    );
    assert!(
        told.ends_with("Nothing else was created or started."),
        "{told}"
    );
    let started_now: Vec<String> = h
        .rig
        .backend
        .started()
        .into_iter()
        .map(|request| request.specialist)
        .collect();
    assert!(
        !started_now.contains(&"coder".to_string()),
        "{started_now:?}"
    );
    assert_eq!(
        started_now.iter().filter(|s| *s == PANEL_DESIGNER).count(),
        2,
        "the starting panels, then the first step's: {started_now:?}"
    );
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(record.first_step, Some(FirstStep::Done));
    h.stop();
}

#[test]
fn a_first_step_turn_that_proposes_nothing_says_so_and_the_agent_works_as_usual_after() {
    let (mut h, home) = set_up(
        vec![
            reply("I'd start with a slime."),
            calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
            reply("Started it."),
        ],
        true,
    );
    let offer = h.question();
    h.send(Command::AnswerQuestion {
        conversation: home.clone(),
        question: offer.id,
        answer: Answer::Text("A frog platformer.".to_string()),
    });
    let said = h.message(
        "the notice",
        &|c| matches!(c, MessageContent::Notice { text, .. } if text == NOT_PROPOSED),
    );
    assert!(matches!(said.content, MessageContent::Notice { .. }));
    // The fence is gone: an ordinary request dispatches.
    h.say(&home, "Fix the jump");
    let task = h.task_started();
    assert_eq!(started(&h, &task).specialist, "coder");
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(record.first_step, Some(FirstStep::Described));
    h.stop();
}

#[test]
fn a_structure_whose_panels_have_no_designer_says_so_and_still_saves_its_items() {
    let mut without_tasks = structure();
    without_tasks["tasks"] = json!([]);
    let (mut h, home) = set_up(
        vec![
            calls(vec![call("s", PROPOSE_STRUCTURE, without_tasks)]),
            reply("Saved what I could."),
        ],
        false,
    );
    let offer = h.question();
    h.send(Command::AnswerQuestion {
        conversation: home.clone(),
        question: offer.id,
        answer: Answer::Text("A frog platformer.".to_string()),
    });
    let proposal = h.question();
    h.send(Command::AnswerQuestion {
        conversation: home.clone(),
        question: proposal.id,
        answer: Answer::Option(0),
    });
    h.message(
        "the agent's reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Saved what I could."),
    );
    assert_eq!(own_items(&h), ["enemy/slime"]);
    let told = result_for(&h, "s");
    assert!(
        told.contains(&format!("The panels couldn't be started: {NO_DESIGNER}")),
        "{told}"
    );
    assert!(
        !told.contains("listed for the user"),
        "no tasks were proposed"
    );
    assert!(
        h.rig
            .backend
            .started()
            .iter()
            .all(|r| r.specialist != PANEL_DESIGNER)
    );
    h.stop();
}
