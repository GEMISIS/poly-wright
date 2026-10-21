//! Agents as transforms of the project's kinds, end to end: a dispatch that
//! hands items and fills one, its run's files landing as an item that
//! History can undo, the routing rule that keeps formats Muse can't handle
//! away from it, and the agent creator's designs over kinds.

use polywright_backend::TaskEvent;
use polywright_backend::tools::{CREATE_SPECIALIST, CheckCapabilityArgs, DISPATCH_SPECIALIST};
use polywright_core::capability::{ContentNeed, Direction};
use polywright_core::conversation::MessageContent;
use polywright_core::kind::KindRef;
use polywright_core::store::StateStore;
use polywright_core::task::{RunOutput, TaskDisposition, TaskResult, TaskStatus};
use polywright_core::{Command, ConversationId, Event};
use serde_json::json;

use super::designer::running_in;
use super::kinds::*;
use super::routing::*;
use super::support::*;
use crate::capabilities::{NO_SPECIALIST_CAN, named_models, uncovered};
use crate::items::ITEMS;
use crate::specialists::{OWN_MODELS, describe_kinds};

fn draws() -> ContentNeed {
    ContentNeed {
        mime: "image/png".to_string(),
        direction: Direction::Write,
        why: "it draws".to_string(),
    }
}

/// A rig whose Project Agent dispatches the storyboard artist on the
/// opening shot, with Mira's sheet, then says "Started."; Muse and the
/// model that draws are set up.
fn drawing() -> Rig {
    let rig = drawing_with();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    rig
}

/// [`drawing`] with no models queued.
fn drawing_with() -> Rig {
    let args = json!({
        "specialist": "storyboard-artist",
        "title": "Draw the opening",
        "task": "Draw the opening shot's frame",
        "items": ["character/mira"],
        "target": "shot/opening"
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ]);
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    rig
}

fn started(rig: Rig) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the opening shot");
    h
}

/// The result of the call `id` once the Project Agent has said `text`.
fn result(h: &mut Harness, text: &str, id: &str) -> (String, bool) {
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: text.to_string(),
        }
    });
    result_of(&h.requests(2)[1], id)
}

fn landed_as(
    disposition: TaskDisposition,
    task: &polywright_core::TaskId,
) -> impl Fn(&[Event]) -> bool {
    let task = task.clone();
    move |seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
                if record.id == task && record.disposition == disposition)
        })
    }
}

#[test]
fn a_dispatch_hands_its_items_and_its_run_s_frame_lands_as_the_shot_s() {
    let rig = drawing().with_lander();
    // The project keeps its state on disk, so its workspace has records.
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    let mut h = started(rig);
    let task = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(request.attachments.len(), 1);
    assert_eq!(request.attachments[0].region.as_deref(), Some("character"));
    let items = request
        .context
        .iter()
        .find(|(name, _)| name == ITEMS)
        .map(|(_, text)| text.clone())
        .unwrap();
    assert_eq!(
        items,
        "- character/mira; its sheet is art/mira.png (image/png)"
    );
    h.rig.backend.inner.on_run_file(Ok(b"\x89PNG".to_vec()));
    running_in(&h, &task, "run_1", "draw");
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: "Drew it".to_string(),
                outputs: vec![RunOutput {
                    name: "frame".to_string(),
                    path: "image-1.png".to_string(),
                    mime: "image/png".to_string(),
                    sha256: None,
                    size: None,
                }],
                ..TaskResult::default()
            }),
        },
    );
    h.until("the task lands", &landed_as(TaskDisposition::Landed, &task));
    let root = h.rig.project.root.clone();
    let frame = root.join("art/shots/opening-frame.png");
    let record = root.join(".polywright/items/shot/opening.toml");
    assert_eq!(std::fs::read(&frame).unwrap(), b"\x89PNG");
    let text = std::fs::read_to_string(&record).unwrap();
    assert!(text.contains("agent = \"storyboard-artist\""), "{text}");
    assert!(
        text.contains("prompt = \"Draw the opening shot's frame\""),
        "{text}"
    );
    h.send(Command::UndoTask(task.clone()));
    h.until(
        "the task is undone",
        &landed_as(TaskDisposition::Undone, &task),
    );
    assert!(!frame.exists() && !record.exists(), "undone");
    h.stop();
}

#[test]
fn a_follow_up_by_the_same_agent_works_on_the_same_items() {
    let rig = drawing();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the opening shot");
    let task = h.task_started();
    h.rig.backend.wait_started(1);
    super::task_tools::finish(
        &h,
        &task,
        TaskStatus::Failed {
            message: "no frame".into(),
        },
        "No frame.",
    );
    h.until("the task fails", &|seen| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
            if record.id == task && record.status.is_terminal())
        })
    });
    let again = |id: &str, specialist: Option<&str>| {
        let mut args = json!({"from": task.0, "title": id, "task": "Try again"});
        if let Some(specialist) = specialist {
            args["specialist"] = json!(specialist);
        }
        call(id, polywright_backend::tools::FOLLOW_UP_TASK, args)
    };
    h.rig.reasoner.push(calls(vec![
        again("redraw", None),
        again("ask", Some("investigator")),
    ]));
    h.rig.reasoner.push(reply("Again."));
    h.say(&conversation, "Try again");
    let started = h.rig.backend.wait_started(3);
    let plan_of = |title: &str| {
        let request = started.iter().find(|r| r.title == title).unwrap();
        let saved = h.rig.store.inner.load_tasks().unwrap();
        let record = saved.into_iter().find(|r| r.id == request.task).unwrap();
        (
            request.clone(),
            record.landing.and_then(|landing| landing.items),
        )
    };
    let (redraw, plan) = plan_of("redraw");
    let plan = plan.expect("the same agent's plan");
    assert_eq!(plan.target.unwrap().to_string(), "shot/opening");
    assert_eq!(plan.from[0].to_string(), "character/mira");
    assert_eq!(redraw.attachments.len(), 1, "Mira's sheet again");
    // Another agent starts from nothing.
    let (asked, plan) = plan_of("ask");
    assert_eq!(plan, None);
    assert!(asked.attachments.is_empty());
    h.stop();
}

#[test]
fn a_dispatch_whose_models_can_t_make_its_kinds_is_refused() {
    let rig = drawing_with();
    rig.backend.inner.on_models(Ok(vec![muse()]));
    let mut h = started(rig);
    let (text, is_error) = result(&mut h, "Started.", "d");
    assert!(is_error);
    assert_eq!(
        text,
        "The Storyboard artist specialist can't run as it is: the models it names \
         (muse-spark-1.3, brush-1) can't write image/* (it makes a shot's frame). Nothing \
         PolyWright knows of can. Have it redesigned with create_specialist, naming the kinds \
         it consumes and produces, so a stage runs on a model that can."
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_dispatch_naming_an_item_that_isn_t_there_is_refused() {
    let args = json!({
        "specialist": "coder", "title": "t", "task": "do it", "items": ["shot/nope"]
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ]);
    let mut h = started(rig);
    assert_eq!(
        result(&mut h, "Started.", "d"),
        (
            "There is no item shot/nope in this project.".to_string(),
            true
        )
    );
    h.stop();
}

/// What [`crate::service::Service::coverage_problem`] says of
/// `specialist` with `models` in the catalog and Acme known, not set up.
fn coverage(
    models: Result<Vec<polywright_core::capability::ModelInfo>, polywright_backend::BackendError>,
    specialist: &polywright_core::specialist::ProjectSpecialist,
) -> Option<String> {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.backend.inner.on_models(models);
    rig.backend
        .inner
        .on_providers(Ok((vec![acme(false)], Vec::new())));
    rig.unit().service.coverage_problem(specialist)
}

#[test]
fn coverage_is_checked_only_for_kinds_and_says_what_can() {
    let mut plain = artist();
    plain.consumes.clear();
    plain.produces.clear();
    assert_eq!(coverage(Ok(Vec::new()), &plain), None, "no kinds");
    let mut text_only = plain.clone();
    text_only.consumes = vec![KindRef {
        kind: kind("conversation"),
        slot: None,
    }];
    assert_eq!(
        coverage(Ok(Vec::new()), &text_only),
        None,
        "nothing to check"
    );
    assert_eq!(coverage(Ok(vec![muse(), brush()]), &artist()), None);
    let mut elsewhere = artist();
    elsewhere.graph["stages"][1]["model"]["models"][0]["model"] = json!("pencil-2");
    let mut offered = brush();
    offered.configured = false;
    let problem = coverage(Ok(vec![muse(), offered]), &elsewhere).unwrap();
    assert!(
        problem.contains("Acme AI has a model that can, but the user hasn't set it up."),
        "{problem}"
    );
    let problem = coverage(Ok(vec![muse(), brush()]), &elsewhere).unwrap();
    assert!(
        problem.contains("acme/brush-1, which the user has set up, can."),
        "{problem}"
    );
    let lost = polywright_backend::BackendError::Transport("reset".into());
    let problem = coverage(Err(lost), &artist()).unwrap();
    assert!(
        problem.starts_with("Could not read which models"),
        "{problem}"
    );
    let rig = Rig::new(Vec::new());
    rig.store.fail.set("load_kinds");
    let problem = rig.unit().service.coverage_problem(&artist()).unwrap();
    assert!(
        problem.starts_with("PolyWright couldn't read this project's kinds"),
        "{problem}"
    );
}

#[test]
fn the_models_a_graph_names_are_read_from_its_stages() {
    let graph = json!({"stages": [
        {"model": {"models": [{"model": "a"}, {"provider": "p", "model": "b"}, {"model": "a"}]}},
        {"model": {"models": [{"provider": "p"}]}},
        {"name": "no model"}
    ]});
    assert_eq!(named_models(&graph), ["a", "p/b"]);
    let mut b = brush();
    b.provider = "p".to_string();
    b.model = "b".to_string();
    assert_eq!(uncovered(&graph, &[draws()], &[b.clone()]), vec![]);
    b.provider = "q".to_string();
    assert_eq!(uncovered(&graph, &[draws()], &[b]), vec![draws()]);
    assert_eq!(describe_kinds(&[]), "none named");
    assert_eq!(describe_kinds(&artist().produces), "shot (its frame)");
    assert_eq!(describe_kinds(&artist().consumes), "character");
}

#[test]
fn check_capability_says_whether_muse_handles_it_and_who_else_can() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    let unit = rig.unit();
    let conversation = ConversationId("conv_1".to_string());
    let check = |needs: Vec<ContentNeed>| {
        unit.service
            .check_capability(&conversation, CheckCapabilityArgs { needs })
            .unwrap()
    };
    let sees = ContentNeed {
        mime: "image/png".to_string(),
        direction: Direction::Read,
        why: String::new(),
    };
    let seen = check(vec![sees]);
    assert!(
        seen.starts_with("Meta's Muse Spark, which you run on, can read image/png. "),
        "{seen}"
    );
    let none = check(vec![draws()]);
    assert!(
        none.starts_with(
            "Meta's Muse Spark, which you run on, can't write image/png (it draws), so never do \
             that step yourself or hand it to a specialist that runs on Muse alone. "
        ),
        "{none}"
    );
    assert!(none.contains(NO_SPECIALIST_CAN), "{none}");
    unit.rig.store.inner.save_specialist(&artist()).unwrap();
    let able = check(vec![draws()]);
    assert!(
        able.contains(
            "Dispatch a project specialist that can: Storyboard artist (\"storyboard-artist\")."
        ),
        "{able}"
    );
}

#[test]
fn the_agent_creator_hears_the_kinds_and_the_models_and_designs_over_kinds() {
    let args = json!({
        "purpose": "Draw shots' frames in the project's style",
        "read_only": false,
        "consumes": [{"kind": "character"}],
        "produces": [{"kind": "shot", "slot": "frame"}]
    });
    let rig = Rig::new(vec![
        calls(vec![call("c", CREATE_SPECIALIST, args)]),
        reply("Done."),
    ]);
    with_story(&rig);
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    let mut h = started(rig);
    let task = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    let names: Vec<&str> = request.context.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["project", "request", "kinds", "models", "autonomy"]);
    assert!(request.context[2].1.starts_with("- character (Character)"));
    assert!(
        request.context[3]
            .1
            .contains("acme/brush-1: takes text/*, image/*; produces image/png"),
        "{}",
        request.context[3].1
    );
    assert!(
        request
            .instructions
            .contains("Kinds it consumes: character.\nKinds it produces: shot (its frame)."),
        "{}",
        request.instructions
    );
    let draft = json!({
        "id": "storyboard-artist",
        "name": "Storyboard artist",
        "description": "Draws a shot's frame.",
        "read_only": false,
        "model_reason": "Its draw stage makes pictures.",
        "produces": [{"kind": "prop"}, {"kind": "shot", "slot": "nope"}],
        "graph": artist_graph()
    });
    answer(&h, &task, TaskStatus::Succeeded, &draft.to_string());
    let event = h.next("a proposal", &|e| {
        matches!(e, Event::SpecialistProposed { .. })
    });
    let Event::SpecialistProposed {
        specialist, issues, ..
    } = event
    else {
        unreachable!("{event:?}")
    };
    assert_eq!(specialist.route, None);
    assert_eq!(specialist.consumes, artist().consumes);
    assert_eq!(specialist.produces.len(), 3);
    assert_eq!(
        specialist.graph["stages"][1]["model"]["models"],
        json!([{"model": "brush-1"}]),
        "not routed to one model"
    );
    assert_eq!(
        issues,
        vec![
            "It names prop, which this project's kinds don't have.".to_string(),
            "It names shot.nope, which this project's kinds don't have.".to_string(),
        ]
    );
    assert!(!OWN_MODELS.is_empty());
    h.stop();
}

#[test]
fn a_design_over_kinds_that_can_t_be_read_says_why() {
    let args = json!({
        "purpose": "Draw shots' frames",
        "read_only": false,
        "produces": [{"kind": "shot", "slot": "frame"}]
    });
    let rig = Rig::new(vec![
        calls(vec![call("c", CREATE_SPECIALIST, args)]),
        reply("Done."),
    ]);
    rig.store.fail.set("load_kinds");
    let mut h = started(rig);
    let task = h.task_started();
    let draft = json!({
        "id": "storyboard-artist",
        "name": "Storyboard artist",
        "description": "Draws a shot's frame.",
        "read_only": false,
        "model_reason": "Its draw stage makes pictures.",
        "graph": artist_graph()
    });
    answer(&h, &task, TaskStatus::Succeeded, &draft.to_string());
    let event = h.next("a proposal", &|e| {
        matches!(e, Event::SpecialistProposed { .. })
    });
    let Event::SpecialistProposed { issues, .. } = event else {
        unreachable!("{event:?}")
    };
    assert_eq!(issues.len(), 1);
    assert!(
        issues[0].starts_with("PolyWright couldn't read this project's kinds"),
        "{issues:?}"
    );
    h.stop();
}

#[test]
fn the_creator_s_inputs_and_the_agents_page_say_what_they_can_without_kinds() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.fail.set("load_kinds");
    rig.backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".into(),
        )));
    let unit = rig.unit();
    let mut launch = crate::tasks::Launch {
        args: handing("agent-creator", &[], None),
        definition: unit.rig.catalog.agent_creator.clone(),
        conversation: ConversationId("conv_1".to_string()),
        caller: None,
        scout: None,
        context: Vec::new(),
        allow: Vec::new(),
        filing: false,
        resolving: None,
    };
    unit.service.creator_inputs(&mut launch);
    assert!(
        launch.context[0]
            .1
            .starts_with("PolyWright couldn't read this project's kinds")
    );
    assert!(
        launch.context[1]
            .1
            .starts_with("Could not read which models")
    );
    let mut coder = launch.clone();
    coder.definition = unit.rig.catalog.specialists[0].clone();
    coder.context.clear();
    unit.service.creator_inputs(&mut coder);
    assert!(coder.context.is_empty());
    // The Agents page lists what a specialist names itself, when its kinds
    // can't be read.
    unit.rig.store.inner.save_specialist(&artist()).unwrap();
    let summaries = unit.service.agent_summaries();
    assert_eq!(summaries.last().unwrap().needs, vec![]);
    unit.rig.store.fail.clear("load_kinds");
    let summaries = unit.service.agent_summaries();
    let listed = summaries.last().unwrap();
    assert_eq!(listed.needs[0].mime, "image/*");
    assert_eq!(listed.status, None, "it names its own models");
    assert!(unit.rig.store.exists());
}

#[test]
fn a_launch_whose_items_cannot_be_handed_does_not_start() {
    let unit = Rig::new(Vec::new()).unit();
    let launch = crate::tasks::Launch {
        args: handing("coder", &["nope"], None),
        definition: unit.rig.catalog.specialists[0].clone(),
        conversation: ConversationId("conv_1".to_string()),
        caller: None,
        scout: None,
        context: Vec::new(),
        allow: Vec::new(),
        filing: false,
        resolving: None,
    };
    let refused = unit.service.launch(launch).unwrap_err();
    assert!(refused.contains("kind/id"), "{refused}");
    assert!(unit.rig.backend.started().is_empty());
}

#[test]
fn a_kinds_specialist_with_needs_is_not_routed_to_one_model() {
    let rig = drawing();
    let mut needy = artist();
    needy.needs = vec![draws()];
    rig.store.inner.save_specialist(&needy).unwrap();
    let h = started(rig);
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(request.graph, artist_graph());
    h.stop();
}
