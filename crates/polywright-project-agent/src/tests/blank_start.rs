//! A new project starts blank, end to end with the fake backend: its
//! proposal is accepted, the scaffolder sets up hello world (and what it
//! wrote inside a kind's folder is put back), its jobs and panels are
//! planned, and it opens with no item made. Then one invitation, a notice
//! that waits for nothing: a plain request is handled as any request, and
//! a description of the project gets a structure proposal, with nothing
//! made until the user approves it.

use polywright_backend::tools::{DISPATCH_SPECIALIST, PROPOSE_PROJECT, PROPOSE_STRUCTURE};
use polywright_core::conversation::{Answer, CreatorMode, MessageContent};
use polywright_core::creation::SCAFFOLD_TASK;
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
use crate::first_step::{AWAITS_ANSWER, FIRST_TASKS, INVITE, START_ONE};
use crate::focus::SCAFFOLD_KIND_NOTE;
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
        "panels": [{"id": "bestiary", "title": "Bestiary", "request": "browse every enemy with its sprite"}],
        "tasks": [
            {"title": "Draw the slime", "what": "its 64x64 sprite", "specialist": "coder"},
            {"title": "Lay out level one", "what": "a short level with the slime"}
        ]
    })
}

/// Set the game up through to its invitation, with `then` the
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
    // The scaffolder starts once the model is in; the jobs wait for what
    // it writes (issue #308).
    let scaffold = h.task_started();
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
    // Then the jobs are worked out and come in, and the panels and the
    // review follow, as for any project.
    let deriver = h.task_started();
    assert_eq!(started(&h, &deriver).specialist, "job-deriver");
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
fn the_jobs_wait_for_the_scaffold_and_the_panels_for_the_jobs() {
    // A job's commands come from the project's own files, which the
    // scaffold writes: the jobs are worked out once it is in, in the
    // Project Agent's conversation, and the panels once the jobs are in.
    let mut rig = creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, game())])]).with_lander();
    rig.catalog = jobs_catalog();
    let mut h = with_designer(rig).start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A platformer");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    assert_eq!(started(&h, &scaffold).specialist, "scaffolder");
    h.sync();
    let started_now = h.rig.backend.started();
    assert!(
        started_now
            .iter()
            .all(|request| request.specialist == "scaffolder"),
        "nothing else starts before the scaffold is in"
    );
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    project_agent_opened(&mut h);
    let deriver = h.task_started();
    assert_eq!(started(&h, &deriver).specialist, "job-deriver");
    finish(&h, &deriver, TaskStatus::Succeeded, &jobs());
    h.until("the jobs", &|seen| {
        latest(seen, CreationStep::Jobs)
            .is_some_and(|progress| progress.state == polywright_core::worker::StepState::Done)
    });
    let designer = h.task_started();
    assert_eq!(started(&h, &designer).specialist, PANEL_DESIGNER);
    h.stop();
}

/// The game with one agent the proposal names, accepted: the harness, the
/// interview and the scaffolder's task.
fn with_an_agent() -> (Harness, ConversationId, polywright_core::TaskId) {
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
    let tasks = [h.task_started(), h.task_started()];
    let of = |specialist: &str| {
        let found = tasks
            .iter()
            .find(|task| started(&h, task).specialist == specialist);
        found.cloned().expect(specialist)
    };
    let scaffold = of("scaffolder");
    assert!(
        tasks.contains(&of("agent-creator")),
        "the agent is designed beside it"
    );
    (h, creator, scaffold)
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
    let (mut h, creator, scaffold) = with_an_agent();
    finish(&h, &scaffold, TaskStatus::Succeeded, "Set up.");
    let (home, _) = project_agent_opened(&mut h);
    let deriver = h.task_started();
    assert_eq!(started(&h, &deriver).specialist, "job-deriver");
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
    let find = || {
        h.rig.reasoner.requests().iter().rev().find_map(|request| {
            let answered = request.history.iter().any(|item| {
                matches!(item, polywright_backend::TurnItem::ToolResult { id, .. } if id == call)
            });
            answered.then(|| result_of(request, call).0)
        })
    };
    // The reply the test just saw may be another conversation's with the
    // same words (the proposer's): the turn that carries this result may
    // still be on its way.
    wait_until("the call's result to reach the model", &mut || {
        find().is_some()
    });
    find().expect("found above")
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
fn a_new_project_opens_with_one_invitation_and_a_plain_request_is_a_request() {
    // The live run of 2026-11-10: setup ended with a free-text question,
    // "Describe what you are making", and in the CLI the user's next
    // request, to make a tile set, was taken as its answer.
    let (mut h, home) = set_up(
        vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
            reply("Started."),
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
    // One invitation, a notice after the set-up one, kept in the record;
    // no question waits. It is posted once setting up is said to be over.
    // Its one panel has no agent button: no button is promised.
    let invitation = INVITE.to_string();
    h.message(
        "the invitation",
        &|c| matches!(c, MessageContent::Notice { text, .. } if *text == invitation),
    );
    let said = notices(&h.all());
    assert_eq!(
        said.iter().filter(|text| **text == invitation).count(),
        1,
        "{said:?}"
    );
    assert!(
        said.iter()
            .position(|text| text.starts_with("Slimes is set up."))
            < said.iter().position(|text| *text == invitation),
        "{said:?}"
    );
    // A plain request dispatches as any request.
    h.say(&home, "Create a tile set named Forest Temple");
    let task = h.task_started();
    assert_eq!(started(&h, &task).specialist, "coder");
    let asked_here = h.all().into_iter().any(|event| {
        matches!(event, Event::MessageAdded { conversation, message }
            if conversation == home && matches!(message.content, MessageContent::Question(_)))
    });
    assert!(
        !asked_here,
        "no question waits in the Project Agent's conversation"
    );
    h.stop();
}

#[test]
fn a_described_project_gets_a_structure_proposal_that_makes_nothing_unasked() {
    let (mut h, home) = set_up(
        vec![
            // The description's turn proposes the structure, with a
            // dispatch before it in the same round, which is refused;
            // changed once, proposed again, then accepted.
            calls(vec![
                call("d", DISPATCH_SPECIALIST, dispatch_args("coder")),
                call("s1", PROPOSE_STRUCTURE, structure()),
            ]),
            calls(vec![call("s2", PROPOSE_STRUCTURE, structure())]),
            // The Project Agent's reply, and the proposer's first turn.
            reply("Here is the plan."),
            reply("Here is the plan."),
        ],
        true,
    );
    h.say(&home, "A frog platformer; start with one slime enemy.");
    let proposal = h.question();
    let labels: Vec<&str> = proposal.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Create it", "Change something"]);
    assert!(
        proposal.prompt.contains("- enemy/slime: Slime")
            && proposal.prompt.ends_with(
                "Accepting saves the items (empty, for you and the agents to fill), has \
                 each panel arranged now (it shows here when it is made) and lists the tasks \
                 for you to start one by one. Nothing else runs until you ask."
            ),
        "{}",
        proposal.prompt
    );
    assert!(own_items(&h).is_empty(), "nothing yet");
    // Changed once: proposed again, still nothing made.
    h.send(Command::AnswerQuestion {
        conversation: home.clone(),
        question: proposal.id,
        answer: Answer::Text("add hit points of 5".to_string()),
    });
    let again = h.question();
    // The dispatch in the proposing round was refused: the model hears why
    // once its next turn runs.
    assert_eq!(result_for(&h, "d"), AWAITS_ANSWER);
    assert!(
        h.rig
            .backend
            .started()
            .iter()
            .all(|request| request.specialist != "coder")
    );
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
    // builder is started on the panel, with its request, the id and the
    // title it was promised; the tasks are listed, not started. No
    // proposal is opened for it.
    let build = h.task_started();
    let request = started(&h, &build);
    assert_eq!(request.specialist, polywright_agents::PANEL_BUILDER_ID);
    let asked = request.context.iter().find(|(name, _)| name == "request");
    assert_eq!(
        asked.map(|(_, text)| text.as_str()),
        Some(
            "browse every enemy with its sprite\n\nCall the panel \"Bestiary\", with the id \
             `bestiary`."
        )
    );
    let opened = h.all().into_iter().any(|event| {
        matches!(event, Event::Proposal(polywright_core::worker::ProposalEvent::Listed(proposals)) if !proposals.is_empty())
    });
    assert!(!opened, "no proposal window");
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
        told.contains("The panels bestiary are being arranged now by the panel builder"),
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
        1,
        "the starting panels only: the first step's are arranged by the builder: {started_now:?}"
    );
    // Its arrangement becomes the panel, under the id it was promised
    // whatever the answer calls it, and shows in the conversation.
    let answer = json!({
        "id": "enemies", "title": "Bestiary", "layout": "columns",
        "areas": [{"list": "enemy"}, {"item": "enemy"}]
    });
    crate::tests::designer::finish(&h, &build, TaskStatus::Succeeded, &answer.to_string());
    let made = h.message("the panel's card", &|content| {
        matches!(content, MessageContent::PanelMade(_))
    });
    let MessageContent::PanelMade(made) = made.content else {
        unreachable!()
    };
    assert_eq!((made.panel.as_str(), made.changed), ("bestiary", false));
    h.stop();
}

#[test]
fn a_structure_s_panels_are_arranged_with_no_designer_and_its_items_saved() {
    let mut without_tasks = structure();
    without_tasks["tasks"] = json!([]);
    let (mut h, home) = set_up(
        vec![
            calls(vec![call("s", PROPOSE_STRUCTURE, without_tasks)]),
            // The Project Agent's reply, and the proposer's first turn.
            reply("Saved what I could."),
            reply("Saved what I could."),
        ],
        false,
    );
    h.message(
        "the invitation, with no panel",
        &|c| matches!(c, MessageContent::Notice { text, .. } if text == INVITE),
    );
    h.say(&home, "A frog platformer.");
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
        told.contains("The panels bestiary are being arranged now"),
        "{told}"
    );
    assert!(!told.contains("could not be started"), "{told}");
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
