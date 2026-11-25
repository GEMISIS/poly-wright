//! Agents as transforms of the project's kinds, end to end: a dispatch that
//! hands items and fills one, its run's files landing as an item that
//! History can undo, the routing rule that keeps formats Muse can't handle
//! away from it, and the agent creator's designs over kinds.

use polywright_backend::TaskEvent;
use polywright_backend::tools::{CREATE_SPECIALIST, CheckCapabilityArgs, DISPATCH_SPECIALIST};
use polywright_core::capability::{ContentNeed, Direction};
use polywright_core::conversation::MessageContent;
use polywright_core::store::StateStore;
use polywright_core::task::{RunOutput, TaskDisposition, TaskResult, TaskStatus};
use polywright_core::{Command, ConversationId, Event};
use serde_json::json;

use super::following::running_in;
use super::kinds::*;
use super::routing::*;
use super::support::*;
use crate::capabilities::{NO_SPECIALIST_CAN, named_models, uncovered};
use crate::items::ITEMS;
use crate::specialists::describe_kinds;

fn draws() -> ContentNeed {
    ContentNeed {
        purpose: None,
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
    // Its runs make pictures on a paid model: under Autonomous they run
    // without asking, and show their cost.
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(polywright_core::settings::UserSettings {
        autonomy: polywright_core::decision::AutonomyLevel::Autonomous,
        ..polywright_core::settings::UserSettings::default()
    });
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
    // The shot it makes is fed too, to read through its context tools.
    assert_eq!(
        items,
        "- character/mira; its sheet is art/mira.png (image/png)\n\nAlso in your context, to \
         read with read_item when the work needs them: shot/opening (version 1)."
    );
    // A real PNG signature: PolyWright keeps media only when its bytes are.
    h.rig
        .backend
        .inner
        .on_run_file(Ok(b"\x89PNG\r\n\x1a\n".to_vec()));
    running_in(&h, &task, "run_1", "draw");
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: passed_report("Drew it"),
                outputs: vec![RunOutput {
                    name: "frame".to_string(),
                    path: "image-1.png".to_string(),
                    mime: "image/png".to_string(),
                    sha256: None,
                    size: None,
                    part: false,
                }],
                ..TaskResult::default()
            }),
        },
    );
    h.until("the task lands", &landed_as(TaskDisposition::Landed, &task));
    let root = h.rig.project.root.clone();
    let frame = root.join("art/shots/opening-frame.png");
    assert_eq!(std::fs::read(&frame).unwrap(), b"\x89PNG\r\n\x1a\n");
    let store = std::sync::Arc::clone(&h.rig.store);
    let opening = move || {
        polywright_core::store::ItemStore::load_item(&store.inner, &key("shot/opening"))
            .unwrap()
            .unwrap()
    };
    let made = opening().provenance.unwrap();
    assert_eq!(made.agent.as_deref(), Some("storyboard-artist"));
    assert_eq!(
        made.prompt.as_deref(),
        Some("Draw the opening shot's frame")
    );
    assert_eq!(opening().parts.len(), 1);
    h.send(Command::UndoTask(task.clone()));
    h.until(
        "the task is undone",
        &landed_as(TaskDisposition::Undone, &task),
    );
    assert!(!frame.exists(), "undone");
    assert!(opening().parts.is_empty(), "its placement undone too");
    h.stop();
}

/// An agent that writes in `.polywright/` has that put back before it
/// lands, while the item PolyWright records from its run lands as ever; and
/// it was told its focus, in words from its kinds, and where things live.
#[test]
fn the_floor_puts_back_an_agent_s_own_state_writes_and_its_items_still_land() {
    let rig = drawing().with_lander();
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    let mut h = started(rig);
    let task = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    let sent = |name: &str| {
        let found = request.context.iter().find(|(input, _)| input == name);
        found.map(|(_, text)| text.clone()).unwrap()
    };
    assert!(sent(crate::focus::FOCUS).starts_with(
        "Your focus: Its work centres on the project's Character (Someone in the story). \
         Originally made for: Draws a shot's frame."
    ));
    assert!(sent(crate::explore::PROJECT_MAP).starts_with(crate::focus::ORIENTATION));
    // Besides its frame, the run wrote an agent of its own and a script.
    let agents = request.workdir.join(".polywright/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(agents.join("helper.toml"), "id = \"helper\"").unwrap();
    std::fs::write(request.workdir.join("notes.md"), "frame notes").unwrap();
    h.rig
        .backend
        .inner
        .on_run_file(Ok(b"\x89PNG\r\n\x1a\n".to_vec()));
    running_in(&h, &task, "run_1", "draw");
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: serde_json::json!({
                    "verdict": "pass",
                    "findings": [],
                    "report": "Drew it.",
                    "beyond_focus": [{"path": "notes.md", "why": "A note on the frame."}],
                })
                .to_string(),
                outputs: vec![RunOutput {
                    name: "frame".to_string(),
                    path: "image-1.png".to_string(),
                    mime: "image/png".to_string(),
                    sha256: None,
                    size: None,
                    part: false,
                }],
                ..TaskResult::default()
            }),
        },
    );
    h.until("the task lands", &landed_as(TaskDisposition::Landed, &task));
    let root = h.rig.project.root.clone();
    // The item is placed in the model once the files landed.
    let opening =
        polywright_core::store::ItemStore::load_item(&h.rig.store.inner, &key("shot/opening"))
            .unwrap()
            .unwrap();
    assert_eq!(
        opening.parts[0].path.as_str(),
        "art/shots/opening-frame.png"
    );
    assert!(root.join("art/shots/opening-frame.png").exists());
    assert!(root.join("notes.md").exists());
    assert!(!root.join(".polywright/agents/helper.toml").exists());
    let saved = h.rig.store.inner.load_tasks().unwrap();
    let result = saved
        .into_iter()
        .find(|record| record.id == task)
        .and_then(|record| record.result)
        .unwrap();
    assert!(
        result.notes.contains(&format!(
            "{} .polywright/agents/helper.toml.",
            crate::focus::FLOOR_NOTE
        )),
        "{:?}",
        result.notes
    );
    let beyond = result.beyond_focus();
    assert_eq!(beyond.len(), 1);
    assert_eq!(
        (beyond[0].path.as_str(), beyond[0].why.as_str()),
        ("notes.md", "A note on the frame.")
    );
    assert_eq!(result.summary.lines().next(), Some("Drew it."));
    assert!(
        result.areas.contains(&"art/shots".to_string()),
        "{:?}",
        result.areas
    );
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
    // Its failure gives the Project Agent a turn on the news first.
    h.rig.reasoner.push(reply("The frame failed."));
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
    h.message("the Project Agent's words on it", &|c| {
        *c == MessageContent::Text {
            text: "The frame failed.".to_string(),
        }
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
fn a_dispatch_whose_models_can_t_make_its_kinds_waits_for_one() {
    let rig = drawing_with();
    rig.backend.inner.on_models(Ok(vec![muse()]));
    let mut h = started(rig);
    // Nothing set up draws, and no provider offers a model that does: the
    // dispatch waits, and the user is asked whether the scout may look.
    let event = h.next("the request", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    });
    let Event::CapabilityNeeded {
        for_what,
        needs,
        status,
        ..
    } = event
    else {
        unreachable!("{event:?}")
    };
    assert_eq!(for_what, "Storyboard artist");
    assert_eq!(
        status,
        polywright_core::capability::CapabilityStatus::Unknown
    );
    let mimes: Vec<(&str, Direction)> = needs
        .iter()
        .map(|need| (need.mime.as_str(), need.direction))
        .collect();
    assert_eq!(
        mimes,
        [("image/*", Direction::Read), ("image/*", Direction::Write)]
    );
    h.sync();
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

/// What [`crate::service::Service::ready`] makes of `specialist` with
/// `models` in the catalog and Acme known, not set up.
fn readied(
    models: Result<Vec<polywright_core::capability::ModelInfo>, polywright_backend::BackendError>,
    specialist: &polywright_core::specialist::ProjectSpecialist,
) -> Result<crate::designing::Ready, String> {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.backend.inner.on_models(models);
    rig.backend
        .inner
        .on_providers(Ok((vec![acme(false)], vec!["acme".to_string()])));
    rig.unit().service.ready(specialist)
}

/// The model the stage `stage` of a ready graph runs on.
fn runs_on(ready: crate::designing::Ready, stage: usize) -> serde_json::Value {
    match ready {
        crate::designing::Ready::Run(definition) => {
            definition.graph["stages"][stage]["model"]["models"].clone()
        }
        crate::designing::Ready::Hold(waiting) => json!(format!("{:?}", waiting.1)),
    }
}

#[test]
fn a_dispatch_keeps_declared_models_and_refuses_an_incompatible_media_choice() {
    let mut plain = artist();
    plain.consumes.clear();
    plain.produces.clear();
    plain.graph =
        json!({"stages": [{"name": "plan", "model": {"models": [{"model": "muse-spark-1.3"}]}}]});
    let ready = readied(Ok(Vec::new()), &plain).unwrap();
    assert_eq!(
        runs_on(ready, 0),
        json!([{"model": "muse-spark-1.3"}]),
        "text only"
    );
    let ready = readied(Ok(vec![muse(), brush()]), &artist()).unwrap();
    assert_eq!(runs_on(ready, 1), json!([{"model": "brush-1"}]));
    // A stage whose declared model is gone runs on another maker's,
    // appended as a fallback, while the saved blueprint remains unchanged.
    let mut elsewhere = artist();
    elsewhere.graph["stages"][1]["model"]["models"][0]["model"] = json!("pencil-2");
    let ready = readied(Ok(vec![muse(), brush()]), &elsewhere).unwrap();
    assert_eq!(
        runs_on(ready, 1),
        json!([{"model": "pencil-2"}, {"model": "brush-1"}])
    );
    assert_eq!(
        elsewhere.graph["stages"][1]["model"]["models"],
        json!([{"model": "pencil-2"}])
    );
    // One whose declared models span two makers, neither of which draws,
    // is refused with an actionable suggestion.
    let mut writers = artist();
    writers.graph["stages"][1]["model"]["models"] =
        json!([{"model": "muse-spark-1.3"}, {"model": "quill-1"}]);
    let mut quill = muse();
    quill.provider = "inkwell".to_string();
    quill.model = "quill-1".to_string();
    let problem = readied(Ok(vec![muse(), quill, brush()]), &writers).unwrap_err();
    assert!(
        problem.contains("declares models that cannot handle its media"),
        "{problem}"
    );
    // One only a provider the user hasn't set up has waits for it.
    let mut offered = brush();
    offered.configured = false;
    let ready = readied(Ok(vec![muse(), offered]), &elsewhere).unwrap();
    let held = runs_on(ready, 1);
    assert!(
        held.as_str().unwrap().starts_with("NeedsProvider"),
        "{held}"
    );
    let lost = polywright_backend::BackendError::Transport("reset".into());
    let problem = readied(Err(lost), &artist()).unwrap_err();
    assert!(
        problem.starts_with("Could not read which models"),
        "{problem}"
    );
    let rig = Rig::new(Vec::new());
    rig.store.fail.set("load_kinds");
    let problem = rig.unit().service.ready(&artist()).unwrap_err();
    assert!(
        problem.starts_with("PolyWright couldn't read this project's kinds"),
        "{problem}"
    );
}

#[test]
fn a_saved_agent_with_multiple_callable_output_stages_can_run() {
    let mut multi_output = artist();
    let mut duplicate = multi_output.graph["stages"][1].clone();
    duplicate["name"] = json!("second_output");
    multi_output.graph["stages"]
        .as_array_mut()
        .unwrap()
        .push(duplicate);
    multi_output.graph["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "second", "from": "plan", "to": "second_output"}));
    readied(Ok(vec![muse(), brush()]), &multi_output).unwrap();
}

#[test]
fn the_models_a_graph_names_are_read_from_its_stages() {
    let graph = json!({"stages": [
        {"model": {"models": [{"model": "a"}, {"provider": "p", "model": "b"}, {"model": "a"}]}},
        {"model": {"models": [{"provider": "p"}]}},
        {"name": "no model"}
    ]});
    // By bare name: the provider a saved design names is not where it runs.
    assert_eq!(named_models(&graph), ["a", "b"]);
    let mut b = brush();
    b.provider = "p".to_string();
    b.model = "b".to_string();
    assert_eq!(uncovered(&graph, &[draws()], &[b.clone()]), vec![]);
    // Any provider's model of that name covers it; another model doesn't.
    b.provider = "q".to_string();
    assert_eq!(uncovered(&graph, &[draws()], &[b.clone()]), vec![]);
    b.model = "c".to_string();
    assert_eq!(uncovered(&graph, &[draws()], &[b]), vec![draws()]);
    assert_eq!(describe_kinds(&[]), "none named");
    assert_eq!(describe_kinds(&artist().produces), "shot (its frame)");
    assert_eq!(describe_kinds(&artist().consumes), "character");
}

#[test]
fn check_capability_says_whether_its_own_model_handles_it_and_who_else_can() {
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
        purpose: None,
        mime: "image/png".to_string(),
        direction: Direction::Read,
        why: String::new(),
    };
    // Only Muse Spark is set up among the role lists' models: the Project
    // Agent runs on it.
    let seen = check(vec![sees]);
    assert!(
        seen.starts_with("muse-spark-1.3, which the Project Agent runs on, can read image/png. "),
        "{seen}"
    );
    let none = check(vec![draws()]);
    assert!(
        none.starts_with(
            "muse-spark-1.3, which the Project Agent runs on, can't write image/png (it draws), \
             so never do that step yourself or hand it to a specialist that runs on it alone. "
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
fn check_capability_holds_each_need_alone_and_answers_a_line_for_each() {
    // Live, the Project Agent asked for a storyboard's pictures and its
    // clips in one call and was told no model could make both: they are two
    // agents' work, and no one model has to.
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
        purpose: None,
        mime: "image/png".to_string(),
        direction: Direction::Read,
        why: String::new(),
    };
    let (seen, drawn) = (check(vec![sees.clone()]), check(vec![draws()]));
    let both = check(vec![sees, draws()]);
    assert_eq!(both, format!("{seen}\n{drawn}"));
    // Neither line speaks for the other: Muse reads the picture and the
    // brush draws one, though no model does both.
    assert!(seen.contains("can read image/png"), "{seen}");
    assert!(drawn.contains("can't write image/png"), "{drawn}");
    assert!(!drawn.contains("can read image/png"), "{drawn}");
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
    assert_eq!(
        names,
        [
            "project",
            "request",
            "kinds",
            "models",
            "resolved_models",
            "setup",
            "autonomy"
        ]
    );
    assert!(request.context[2].1.starts_with("- character (Character)"));
    assert!(
        request.context[3]
            .1
            .contains("brush-1 (acme): takes text/*, image/*; produces image/png"),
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
    answer(
        &h,
        &task,
        TaskStatus::Succeeded,
        &super::routing::declared(draft.clone()).to_string(),
    );
    // Kinds the project doesn't have go back to the creator to fix.
    let fix = h.task_started();
    let again = h.rig.backend.wait_started(2)[1].clone();
    assert!(
        again.instructions.contains(
            "- It names prop, which this project's kinds don't have.\n- It names shot.nope, \
             which this project's kinds don't have."
        ),
        "{}",
        again.instructions
    );
    let mut fixed = draft.clone();
    fixed["produces"] = json!([]);
    answer(
        &h,
        &fix,
        TaskStatus::Succeeded,
        &super::routing::declared(fixed).to_string(),
    );
    // It only reads and draws, so Balanced saves it as an assumption.
    let (text, is_error) = result(&mut h, "Done.", "c");
    assert!(!is_error, "{text}");
    let saved = h.rig.store.inner.load_specialists().unwrap();
    let specialist = &saved[0];
    assert_eq!(specialist.route, None);
    assert_eq!(specialist.consumes, artist().consumes);
    assert_eq!(specialist.produces, artist().produces);
    // The graph keeps the model choice in its blueprint.
    assert_eq!(
        specialist.graph["stages"][1]["model"]["models"],
        json!([{"model": "brush-1"}]),
        "blueprint order is unchanged"
    );
    // A media stage keeps the model it names, with nothing more to say.
    assert_eq!(specialist.model_reason, "Its draw stage makes pictures.");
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
    answer(
        &h,
        &task,
        TaskStatus::Succeeded,
        &super::routing::declared(draft.clone()).to_string(),
    );
    // Not the design's fault: the user and the call hear why at once.
    let notice = h.notice_message();
    assert!(
        notice.starts_with("PolyWright couldn't read this project's kinds"),
        "{notice}"
    );
    let (text, is_error) = result(&mut h, "Done.", "c");
    assert!(is_error);
    assert_eq!(text, notice);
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
    // Each stage keeps its own model, but Muse Spark is named bare,
    // for Leviath to route; the graph also gains the
    // inputs PolyWright sends.
    let mut stages = artist_graph()["stages"].clone();
    stages[0]["model"]["models"] = json!([
        {"model": "muse-spark-1.3"}
    ]);
    // The stage's authored layout names the regions it sees. PolyWright
    // leaves the model choice and stage inputs as the blueprint declared.
    assert_eq!(
        polywright_core::specialist::stage_models(&request.graph),
        polywright_core::specialist::stage_models(&json!({"stages": stages}))
    );
    assert_eq!(
        request.graph["stages"][1]["layout"]["regions"],
        json!([taking("character", "image/*"), taking("frames", "image/*")])
    );
    let inputs: Vec<&str> = request.graph["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|input| input["name"].as_str().unwrap())
        .collect();
    // What the task sent is declared too, each on its own: never folded into
    // the task text.
    assert_eq!(
        inputs,
        [
            "task",
            "items",
            "media",
            "panel",
            "autonomy",
            "maintained",
            "focus",
            "project_map",
            "live_view_protocol",
            "project",
            "request",
            "left_out"
        ]
    );
    h.stop();
}

#[test]
fn a_project_agent_gets_the_live_view_protocol_as_a_declared_input_not_in_its_task() {
    let args = json!({
        "specialist": "storyboard-artist",
        "title": "Show it live",
        "task": "Draw the app live",
        "live_view": true
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(polywright_core::settings::UserSettings {
        autonomy: polywright_core::decision::AutonomyLevel::Autonomous,
        ..polywright_core::settings::UserSettings::default()
    });
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    let h = started(rig);
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert!(
        request
            .context
            .iter()
            .any(|(name, text)| name == "live_view_protocol" && !text.is_empty())
    );
    let declared = request.graph["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|input| input["name"] == "live_view_protocol")
        .expect("declared on the graph");
    assert_eq!(declared["binds"][0]["region"], "live_view_protocol");
    assert!(
        request.graph["layout"]["regions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|region| region["name"] == "live_view_protocol")
    );
    assert!(
        !request.instructions.contains("protocol"),
        "{}",
        request.instructions
    );
    h.stop();
}

/// The storyboard artist's graph, with a pinned `brief` its plan stage
/// writes, a compacting conversation, and a draw stage gated on the brief.
fn briefing_graph() -> serde_json::Value {
    let mut graph = artist_graph();
    let regions = graph["layout"]["regions"].as_array_mut().unwrap();
    regions.push(json!({"name": "brief", "kind": "pinned", "budget": "5%"}));
    regions.push(json!({"name": "conversation", "kind": "compacting", "budget": "20%"}));
    graph["edges"][0]["gate"] = json!({"require_region_updated": "brief"});
    graph
}

/// The request a dispatch of the storyboard artist, designed as `graph`,
/// sends for the opening shot.
fn briefed(graph: serde_json::Value) -> polywright_backend::TaskRequest {
    let args = json!({
        "specialist": "storyboard-artist",
        "title": "Draw the opening",
        "task": "Draw the opening shot's frame",
        "items": ["shot/opening"]
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(polywright_core::settings::UserSettings {
        autonomy: polywright_core::decision::AutonomyLevel::Autonomous,
        ..polywright_core::settings::UserSettings::default()
    });
    with_story(&rig);
    let mut briefing = artist();
    briefing.graph = graph;
    rig.store.inner.save_specialist(&briefing).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    let h = started(rig);
    let request = h.rig.backend.wait_started(1)[0].clone();
    h.stop();
    request
}

/// The edges of `request`'s graph named `name`.
fn edges_named(request: &polywright_backend::TaskRequest, name: &str) -> usize {
    let edges = request.graph["edges"].as_array().unwrap();
    edges.iter().filter(|edge| edge["name"] == name).count()
}

#[test]
fn a_media_stage_gated_on_its_brief_starts_from_a_seeded_one() {
    let request = briefed(briefing_graph());
    let brief = request
        .context
        .iter()
        .find(|(name, _)| name == "brief")
        .map(|(_, text)| text.clone())
        .expect("the brief is seeded");
    assert!(
        brief.starts_with("Draw the opening shot's frame"),
        "{brief}"
    );
    assert!(brief.contains("shot \"The opening\""), "{brief}");
    // Mira has a record and is listed; the dock has none, and the brief
    // says so rather than leaving the link out.
    assert!(
        brief.contains("  - its characters: character mira"),
        "{brief}"
    );
    assert!(
        brief.contains("  - its location: location/dock, which has no record"),
        "{brief}"
    );
    let declared = request.graph["inputs"].as_array().unwrap();
    let input = declared
        .iter()
        .find(|input| input["name"] == "brief")
        .unwrap();
    assert_eq!(input["binds"][0]["region"], "brief");
    let edges = request.graph["edges"].as_array().unwrap();
    let fallback = edges
        .iter()
        .find(|edge| edge["name"] == "draw_on_seed")
        .unwrap();
    assert_eq!(fallback["from"], "plan");
    assert_eq!(fallback["to"], "draw");
    assert_eq!(fallback["when"], "max_iterations");
    let regions = request.graph["layout"]["regions"].as_array().unwrap();
    let conversation = regions
        .iter()
        .find(|region| region["name"] == "conversation")
        .unwrap();
    assert_eq!(conversation["kind"]["kind"], "sliding_window");
}

#[test]
fn a_graph_with_no_gated_media_stage_gets_no_brief() {
    let request = briefed(artist_graph());
    assert!(request.context.iter().all(|(name, _)| name != "brief"));
    assert_eq!(request.graph["edges"], artist_graph()["edges"]);
}

#[test]
fn a_stage_that_already_ends_at_its_limit_gets_no_second_edge() {
    let mut graph = briefing_graph();
    let edges = graph["edges"].as_array_mut().unwrap();
    edges.push(json!({"name": "give_up", "from": "plan", "to": "draw", "when": "max_iterations"}));
    let request = briefed(graph);
    assert_eq!(edges_named(&request, "draw_on_seed"), 0);
    assert_eq!(edges_named(&request, "give_up"), 1);
    // The planner's own edge at its limit survives readying, ungated.
    let edges = request.graph["edges"].as_array().unwrap();
    let give_up = edges.iter().find(|edge| edge["name"] == "give_up").unwrap();
    assert_eq!(give_up.get("gate"), None);
    assert!(request.context.iter().any(|(name, _)| name == "brief"));
}

/// A sound designer: it plans in text over the items it is shown (a region
/// that takes anything), then makes sound effects on `sfx-1`. It names
/// reads of every family, as the agent creator wrote it.
fn sound_designer() -> polywright_core::specialist::ProjectSpecialist {
    let read = |mime: &str| ContentNeed {
        purpose: None,
        mime: mime.to_string(),
        direction: Direction::Read,
        why: "it is shown the items".to_string(),
    };
    let mut needs: Vec<ContentNeed> = ["image/*", "audio/*", "video/*", "application/*", "model/*"]
        .into_iter()
        .map(read)
        .collect();
    needs.push(ContentNeed {
        purpose: Some("sound_effect".to_string()),
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        why: "it makes the sound effects".to_string(),
    });
    polywright_core::specialist::ProjectSpecialist {
        id: "sound-designer".to_string(),
        name: "Sound Designer".to_string(),
        description: "Makes the game's sound effects".to_string(),
        needs,
        consumes: Vec::new(),
        produces: Vec::new(),
        graph: json!({
            "entry": "plan",
            "inputs": [task_input()],
            "layout": layout(vec![pinned("task"), taking("items", "*/*"), taking("sounds", "audio/*")]),
            "stages": [
                {"name": "plan", "model": {"models": [{"model": "muse-spark-1.3"}]}, "tools": ["context_write"],
                 "layout": layout(vec![pinned("task"), taking("items", "*/*")])},
                {"name": "generate", "mode": "output", "require_output": true, "allow_complete": true, "tools": ["submit_output"],
                 "layout": layout(vec![pinned("task")]),
                 "model": {"models": [{"provider": "acme", "model": "sfx-1"}]},
                 "output_routing": {"audio/*": "sounds"},
                 "output": {"artifacts": [{"name": "sound", "mime_type": "audio/*", "required": true}]}}
            ],
            "edges": [{"name": "generate", "from": "plan", "to": "generate"}]
        }),
        // Saved before stages were declared: its needs say what it makes.
        stages: Vec::new(),
        ..artist()
    }
}

/// A model on `acme` that makes sound effects from text.
fn sfx() -> polywright_core::capability::ModelInfo {
    polywright_core::capability::ModelInfo {
        model: "sfx-1".to_string(),
        input_types: vec!["text/*".to_string()],
        output_types: vec!["audio/*".to_string()],
        ..brush()
    }
}

#[test]
fn a_sound_designer_whose_declared_model_makes_its_sounds_is_ready() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_specialist(&sound_designer()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), sfx()]));
    let unit = rig.unit();
    let summaries = unit.service.agent_summaries();
    let listed = summaries.last().unwrap();
    // The planner sees a region that takes anything: it reads nothing for
    // it, so only the stage that makes sound is checked, on its own model.
    let stages: Vec<(&str, &[ContentNeed])> = listed
        .stages
        .iter()
        .map(|stage| (stage.stage.as_str(), stage.needs.as_slice()))
        .collect();
    let makes = ContentNeed {
        purpose: Some("sound_effect".to_string()),
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        why: "its generate stage makes it".to_string(),
    };
    assert_eq!(stages, [("generate", &[makes][..])]);
    let route = polywright_core::capability::ModelRoute {
        provider: "acme".to_string(),
        model: "sfx-1".to_string(),
    };
    assert_eq!(
        listed.status,
        Some(polywright_core::capability::CapabilityStatus::Available {
            route: route.clone()
        })
    );
    assert_eq!(listed.route, Some(route));
    assert_eq!(listed.blocked(), None);
}

#[test]
fn a_read_no_model_takes_stands_in_as_text_and_a_blocked_stage_keeps_its_own_needs() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let mut designer = sound_designer();
    // The planner hears reference clips Muse Spark can't take.
    designer.graph["stages"][0]["layout"]["regions"] = json!([
        {"name": "task"},
        {"name": "clips", "accepts": ["audio/*"]}
    ]);
    rig.store.inner.save_specialist(&designer).unwrap();
    rig.backend
        .inner
        .on_models(Ok(vec![muse(), sfx()]))
        .on_models(Ok(vec![muse()]));
    let unit = rig.unit();
    let summaries = unit.service.agent_summaries();
    let listed = summaries.last().unwrap();
    let plan = &listed.stages[0];
    assert_eq!(plan.stage, "plan");
    assert_eq!(plan.stand_in_reads, ["audio/*"]);
    assert_eq!(
        plan.status,
        polywright_core::capability::CapabilityStatus::Available {
            route: polywright_core::capability::ModelRoute {
                provider: "meta".to_string(),
                model: "muse-spark-1.3".to_string(),
            }
        }
    );
    assert_eq!(listed.blocked(), None);
    // Without the model it declares, the generate stage is the one that
    // can't run, and it says only what it needs.
    let summaries = unit.service.agent_summaries();
    let listed = summaries.last().unwrap();
    let blocked = listed.blocked().unwrap();
    assert_eq!(blocked.stage, "generate");
    let mimes: Vec<(&str, Direction)> = blocked
        .needs
        .iter()
        .map(|need| (need.mime.as_str(), need.direction))
        .collect();
    assert_eq!(mimes, [("audio/*", Direction::Write)]);
    assert_eq!(
        listed.status,
        Some(polywright_core::capability::CapabilityStatus::Unknown)
    );
}
