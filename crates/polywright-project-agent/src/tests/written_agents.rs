//! Agents whose block writes their piece as its answer (a level's map, a
//! beat's script), and agents for the whole project (a reviewer that reads,
//! an engine coder that changes files), end to end on the scripted backend.

use polywright_backend::tools::{CREATE_SPECIALIST, DISPATCH_SPECIALIST};
use polywright_backend::{InputValue, TaskInput};
use polywright_context::testing::Seed;
use polywright_core::decision::AutonomyLevel;
use polywright_core::hookup::Hookup;
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use serde_json::{Value, json};

use super::hooked_agents::{finish, input, saved, wait_continued};
use super::kinds::muse;
use super::media_lands::ended;
use super::support::*;
use super::wrong_files::{hop_items, hop_kinds};

/// The level designer: the data block, hooked up to a level's map.
fn level_designer() -> Hookup {
    let text = r#"
schema = 2
id = "level-designer"
name = "Level designer"
blueprint = "polywright-make-data"
for = "level"

[with]
instructions = "Open levels, grass to the edges."

[outputs]
answer = "level.map"
"#;
    toml::from_str(text).unwrap()
}

/// The reviewer: the text block, for the whole project.
fn reviewer() -> Hookup {
    let text = r#"
schema = 2
id = "reviewer"
name = "Reviewer"
blueprint = "polywright-make-text"

[with]
instructions = "Read the levels and report dead ends."
"#;
    toml::from_str(text).unwrap()
}

/// A rig whose Project Agent takes `steps`, on the hop game's kinds and
/// items, with a real lander, the level designer and the reviewer saved.
fn hop_rig(steps: Vec<Step>) -> Rig {
    let rig = Rig::new(steps)
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..UserSettings::default()
        })
        .with_lander();
    for kind in hop_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    for item in hop_items() {
        rig.store.inner.save_item(&item).unwrap();
    }
    rig.store.inner.save_hookup(&level_designer()).unwrap();
    rig.store.inner.save_hookup(&reviewer()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse()]));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    rig
}

/// A rig whose Project Agent dispatches `args`.
fn dispatching(args: Value) -> Rig {
    hop_rig(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
}

/// Start `rig` and ask for something: the harness.
fn asked(rig: Rig) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Go on");
    h
}

/// Level one's map, `row` its one row of three cells.
fn map(row: [&str; 3]) -> String {
    json!({"width": 3, "height": 1, "tileset": "meadow", "grid": [row], "entities": []}).to_string()
}

#[test]
fn a_map_written_as_the_data_block_s_answer_lands_on_its_piece_held_to_its_contract() {
    let rig = dispatching(json!({
        "specialist": "level-designer",
        "title": "Lay out level one",
        "task": "Lay out level one",
        "target": "level/one",
    }));
    let mut h = asked(rig);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    // It is told its piece whole: its contract, its spec, its file's
    // schema and the tiles it is painted from.
    let Some(InputValue::Text(spec)) = input(&request, "spec") else {
        unreachable!("the data block is told its spec: {:?}", request.inputs)
    };
    let spec: Value = serde_json::from_str(&spec).unwrap();
    assert_eq!(spec["contract"], "tile_map@1");
    assert_eq!(spec["tileset"]["tiles"], json!(["grass"]));
    assert_eq!(spec["file_schema"]["required"][0], "width");
    assert_eq!(
        input(&request, "instructions"),
        Some(InputValue::text("Open levels, grass to the edges."))
    );
    let record = super::following::record(&h, &task);
    let hooked = record.landing.as_ref().unwrap().hookup.clone().unwrap();
    assert_eq!(
        hooked.outputs.get("answer").map(String::as_str),
        Some("map")
    );
    assert_eq!(
        record
            .landing
            .as_ref()
            .unwrap()
            .items
            .as_ref()
            .unwrap()
            .makes,
        vec!["application/*".to_owned()]
    );
    // Its answer is the map, in a code fence it was told not to write.
    let answer = format!("```json\n{}\n```", map(["grass", "grass", "grass"]));
    finish(&h, &task, "run-map", &answer);
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded, "{:?}", record.result);
    super::hooked_agents::landed(&mut h, &task);
    let one = saved(&h, "level/one");
    let part = one.parts.iter().find(|part| part.slot == "map").unwrap();
    let root = h.rig.project.root.clone();
    let landed: Value =
        serde_json::from_slice(&std::fs::read(root.join(part.path.as_str())).unwrap()).unwrap();
    assert_eq!(landed["grid"], json!([["grass", "grass", "grass"]]));
    assert!(!root.join(".pw-answered").exists());
    // Nothing was fetched from the run: the answer was the file.
    let calls = h.rig.backend.calls();
    assert!(!calls.iter().any(|call| matches!(
        call,
        polywright_backend::fake::FakeBackendCall::RunOutputs(_)
    )));
    h.stop();
}

#[test]
fn a_map_that_breaks_its_contract_sends_the_same_run_back_with_what_was_found() {
    let rig = dispatching(json!({
        "specialist": "level-designer",
        "title": "Lay out level one",
        "task": "Lay out level one",
        "target": "level/one",
    }));
    let mut h = asked(rig);
    let task = h.task_started();
    finish(&h, &task, "run-map", &map(["grass", "lava", "grass"]));
    let told = wait_continued(&h, 1);
    let (text, region) = &told[0];
    assert!(
        text.contains("level/one's map came back lacking:"),
        "{text}"
    );
    assert!(text.contains("lava"), "{text}");
    assert_eq!(region.as_deref(), Some("note"));
    h.stop();
}

#[test]
fn an_empty_answer_lands_nothing_and_the_task_says_so() {
    let rig = dispatching(json!({
        "specialist": "level-designer",
        "title": "Lay out level one",
        "task": "Lay out level one",
        "target": "level/one",
    }));
    let mut h = asked(rig);
    let task = h.task_started();
    finish(&h, &task, "run-map", "  ");
    let record = ended(&mut h, &task);
    let notes = record.result.unwrap().notes;
    assert!(
        notes.contains(
            &"The run's answer was empty, so nothing was written for its map piece.".to_owned()
        ),
        "{notes:?}"
    );
    assert!(matches!(record.status, TaskStatus::Failed { .. }));
    h.stop();
}

#[test]
fn an_agent_for_the_whole_project_is_told_its_items_in_words_and_its_answer_is_its_report() {
    let rig = dispatching(json!({
        "specialist": "reviewer",
        "title": "Review level one",
        "task": "Find the dead ends",
        "items": ["level/one", "tileset/meadow"],
        "focus": "the first world",
    }));
    let mut h = asked(rig);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.attachments.len(), 0);
    let names: Vec<&str> = request.inputs.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["task", "instructions", "context"]);
    assert_eq!(
        request.inputs[0],
        TaskInput::new("task", InputValue::text("Find the dead ends"))
    );
    let Some(InputValue::Text(context)) = input(&request, "context") else {
        unreachable!("its items are told in words")
    };
    assert!(
        context.starts_with("The items to work on:\n- level/one"),
        "{context}"
    );
    assert!(context.contains("\n- tileset/meadow"), "{context}");
    // Its record keeps that it was hooked up, and lands on no piece.
    let record = super::following::record(&h, &task);
    let landing = record.landing.clone().unwrap();
    assert_eq!(landing.items, None);
    assert_eq!(landing.hookup.unwrap().outputs.len(), 0);
    finish(
        &h,
        &task,
        "run-review",
        "Level one has one dead end, at the far right.",
    );
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded);
    assert_eq!(
        record.result.unwrap().summary,
        "Level one has one dead end, at the far right."
    );
    h.stop();
}

#[test]
fn an_agent_for_the_whole_project_takes_no_target() {
    let rig = dispatching(json!({
        "specialist": "reviewer",
        "title": "Review level one",
        "task": "Find the dead ends",
        "target": "level/one",
        "slot": "map",
    }));
    let mut h = asked(rig);
    h.message("the reply", &|c| {
        matches!(
            c,
            polywright_core::conversation::MessageContent::Text { .. }
        )
    });
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert!(said.contains(
        "\"reviewer\" works on the project as a whole, so it takes a task in words, a focus and \
         items to read, not target, slot."
    ), "{said}");
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

/// The Project Agent's `create_specialist` call with `args`, its answer
/// and whether it failed.
fn created(args: Value) -> (Harness, String, bool) {
    let rig = hop_rig(vec![
        calls(vec![call("c", CREATE_SPECIALIST, args)]),
        reply("Done."),
    ]);
    let mut h = asked(rig);
    let requests = h.requests(2);
    let (said, failed) = result_of(&requests[1], "c");
    (h, said, failed)
}

#[test]
fn a_reader_asked_for_is_hooked_up_to_the_text_block_with_no_model_asked() {
    let (h, said, failed) = created(json!({
        "purpose": "Review the levels for dead ends and report them",
        "read_only": true,
        "consumes": [{"kind": "level"}],
        "focus": "the first world",
    }));
    assert!(!failed, "{said}");
    assert!(
        said.contains("the specialist \"Review the levels for\" is saved"),
        "{said}"
    );
    assert!(
        said.contains("it works on the project as a whole"),
        "{said}"
    );
    // No maker's task: it was set up by code.
    assert!(h.rig.backend.started().is_empty());
    let hookups = h.rig.store.inner.load_hookups().unwrap();
    let made = hookups
        .iter()
        .find(|h| h.id == "review-the-levels-for")
        .unwrap();
    assert_eq!(made.blueprint, "polywright-make-text");
    assert_eq!(made.for_kind, None);
    h.stop();
}

#[test]
fn an_editor_asked_for_is_hooked_up_to_the_code_block() {
    let (h, said, failed) = created(json!({
        "purpose": "Keep the engine's physics code in step with the levels",
        "read_only": false,
    }));
    assert!(!failed, "{said}");
    let hookups = h.rig.store.inner.load_hookups().unwrap();
    let made = hookups
        .iter()
        .find(|h| h.for_kind.is_none() && h.id != "reviewer");
    assert_eq!(
        made.map(|made| made.blueprint.as_str()),
        Some("polywright-make-code")
    );
    h.stop();
}

#[test]
fn an_agent_no_block_serves_is_refused_saying_why() {
    let (h, said, failed) = created(json!({
        "purpose": "Make the level's music and map",
        "read_only": false,
        "produces": [{"kind": "level"}],
    }));
    assert!(failed);
    assert_eq!(
        said,
        "No agent can be set up for this: it makes more than one piece (level.map, \
         level.music), and no blueprint of its own can hand each to a block: set up one agent \
         for each piece. Call create_specialist again with a clearer purpose, or carry on with \
         the specialists you have."
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn an_agent_saved_with_a_graph_set_up_again_under_its_id_keeps_its_old_file() {
    let rig = hop_rig(Vec::new());
    let old = super::kinds::artist();
    rig.store.inner.save_specialist(&old).unwrap();
    let unit = rig.unit();
    let home = polywright_core::ConversationId("conv_home".to_owned());
    let held = crate::conversation::Conversation::default();
    unit.service
        .state()
        .conversations
        .insert(home.clone(), held);
    let mut redone = reviewer();
    redone.id.clone_from(&old.id);
    let caller = crate::tasks::Caller {
        conversation: home,
        call: "c".to_owned(),
        after: crate::tasks::After::Report,
    };
    let (catalog, registry) = unit.service.kinds().unwrap();
    let made = crate::agent_design::Made {
        shown: crate::agent_design::listed::shown(&redone, &catalog, &registry),
        hookup: redone.clone(),
        manifest: None,
    };
    unit.service.hooked_up(&caller, made);
    unit.events();
    let kept = unit.rig.store.inner.load_old_agents().unwrap();
    let kept: Vec<&str> = kept.iter().map(|kept| kept.id.as_str()).collect();
    assert_eq!(kept, [old.id.as_str()]);
    let hooked = unit.rig.store.inner.load_hookups().unwrap();
    assert!(hooked.contains(&redone), "{hooked:?}");
    // One whose old file can't be kept is not saved over it.
    unit.rig.store.inner.save_specialist(&old).unwrap();
    unit.rig.store.inner.remove_old_agent(&old.id).unwrap();
    unit.rig.store.fail.set("keep_old_agent");
    let made = crate::agent_design::Made {
        shown: crate::agent_design::listed::shown(&redone, &catalog, &registry),
        hookup: redone,
        manifest: None,
    };
    let caller = crate::tasks::Caller {
        conversation: polywright_core::ConversationId("conv_home".to_owned()),
        call: "c2".to_owned(),
        after: crate::tasks::After::Report,
    };
    unit.service.hooked_up(&caller, made);
    let events = unit.events();
    assert!(
        events.iter().any(
            |event| matches!(event, polywright_core::Event::MessageAdded {
            message, ..
        } if format!("{:?}", message.content).contains("Could not save the new specialist"))
        ),
        "{events:?}"
    );
    assert_eq!(unit.rig.store.inner.load_old_agents().unwrap(), Vec::new());
}

#[test]
fn an_answer_to_no_open_proposal_is_refused() {
    let rig = hop_rig(Vec::new());
    let mut h = rig.start();
    h.open();
    let gone = polywright_core::SpecialistProposalId::generate();
    let subject = polywright_core::Subject::Specialist(gone.clone());
    h.send(polywright_core::Command::AcceptSpecialist(gone.clone()));
    assert_eq!(h.refused(&subject), crate::specialists::NO_PROPOSAL);
    h.send(polywright_core::Command::DeclineSpecialist(gone));
    assert_eq!(h.refused(&subject), crate::specialists::NO_PROPOSAL);
    h.stop();
}

#[test]
fn an_old_agent_no_block_serves_is_refused_its_update() {
    let rig = hop_rig(Vec::new());
    let mesh: polywright_core::kind::KindDef = toml::from_str(
        "id = \"prop\"\nname = \"Prop\"\n[[parts]]\nname = \"mesh\"\naccepts = [\"model/*\"]\n\
         contract = \"model3d@1\"\n",
    )
    .unwrap();
    rig.store.inner.save_kind(&mesh).unwrap();
    let mut modeller = super::kinds::artist();
    modeller.id = "modeller".to_owned();
    modeller.name = "Modeller".to_owned();
    modeller.produces = vec![polywright_core::kind::KindRef {
        kind: polywright_core::kind::KindId::new("prop").unwrap(),
        slot: Some("mesh".to_owned()),
    }];
    rig.store.inner.save_specialist(&modeller).unwrap();
    let mut h = rig.start();
    h.send(polywright_core::Command::UpdateAgents(vec![
        "modeller".to_owned(),
    ]));
    let refused = h.refused(&polywright_core::Subject::Settings);
    assert!(
        refused.starts_with(
            "The Modeller agent can't be updated by itself: prop.mesh is kept as model3d, which \
             no block makes."
        ),
        "{refused}"
    );
    h.stop();
}

#[test]
fn a_piece_its_kind_lost_while_the_run_went_lands_nothing_and_says_so() {
    let rig = dispatching(json!({
        "specialist": "level-designer",
        "title": "Lay out level one",
        "task": "Lay out level one",
        "target": "level/one",
    }));
    let mut h = asked(rig);
    let task = h.task_started();
    // The level keeps no map any more.
    let level: polywright_core::kind::KindDef =
        toml::from_str("id = \"level\"\nname = \"Level\"\n").unwrap();
    h.rig.store.inner.save_kind(&level).unwrap();
    finish(&h, &task, "run-map", &map(["grass", "grass", "grass"]));
    let record = ended(&mut h, &task);
    let notes = record.result.unwrap().notes;
    assert!(
        notes.contains(&"level/one has no piece `map` any more.".to_owned()),
        "{notes:?}"
    );
    h.stop();
}

/// The reviewer, wired to a piece it can't read: an agent for the whole
/// project picks no item.
fn wired_reviewer() -> Hookup {
    let mut reviewer = reviewer();
    let map: polywright_core::hookup::PieceRef = "level.map".parse().unwrap();
    reviewer.inputs.insert("context".to_owned(), map.into());
    reviewer
}

#[test]
fn an_agent_for_the_whole_project_whose_hookup_doesn_t_hold_is_refused() {
    let rig = dispatching(json!({
        "specialist": "reviewer",
        "title": "Review",
        "task": "Find the dead ends",
    }));
    rig.store.inner.save_hookup(&wired_reviewer()).unwrap();
    let mut h = asked(rig);
    h.message("the reply", &|c| {
        matches!(
            c,
            polywright_core::conversation::MessageContent::Text { .. }
        )
    });
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert!(
        said.starts_with("The agent \"reviewer\" can't start:\n- the input `context` reads"),
        "{said}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn an_agent_for_the_whole_project_that_stops_holding_before_it_starts_doesn_t_start() {
    let rig = hop_rig(vec![
        calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            json!({"specialist": "reviewer", "title": "Review", "task": "Find the dead ends"}),
        )]),
        reply("Asked."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    });
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Review it");
    let question = h.question();
    // Its hookup changes while the user decides.
    h.rig.store.inner.save_hookup(&wired_reviewer()).unwrap();
    h.send(polywright_core::Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: polywright_core::conversation::Answer::Option(0),
    });
    h.message("the reply", &|c| {
        matches!(c, polywright_core::conversation::MessageContent::Text { text } if text == "Asked.")
    });
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert!(
        said.contains("The agent \"reviewer\" can't start"),
        "{said}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}
