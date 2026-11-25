//! The chat's `run`: one of the project's own agents on its items, end to
//! end on the scripted backend. A hooked-up agent starts its block, one
//! saved whole starts its own graph, several items are asked about once,
//! `then` is a plan in order, and what isn't the project's own is refused.

use polywright_backend::tools::{RUN, RunArgs};
use polywright_backend::{InputValue, TaskInput};
use polywright_context::testing::Seed;
use polywright_core::conversation::MessageContent;
use polywright_core::decision::AutonomyLevel;
use polywright_core::hookup::Hookup;
use polywright_core::kind::KindDef;
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use serde_json::{Value, json};

use super::hooked_agents::{finish, handed, image_maker, input, landed, meta, saved};
use super::kinds::*;
use super::media_lands::passed;
use super::support::*;

const IMAGE_BLOCK: &str = "polywright-make-image";
const RUN_ID: &str = "make-image-1793005905-57702a5df581";

/// A hookup from its file's text.
fn hooked(text: &str) -> Hookup {
    toml::from_str(text).unwrap()
}

/// The frame artist: the picture block, hooked up to a shot's pieces.
fn frame_artist() -> Hookup {
    hooked(
        r#"
schema = 2
id = "frame-artist"
name = "Frame artist"
blueprint = "polywright-make-image"
for = "shot"

[inputs]
references = "shot.characters.sheet"

[with]
instructions = "Wide cinematic frames, muted palette."

[outputs]
image = "shot.frame"
"#,
    )
}

/// The sheet artist: the picture block, hooked up to a character's sheet.
fn sheet_artist() -> Hookup {
    hooked(
        r#"
schema = 2
id = "sheet-artist"
name = "Sheet artist"
blueprint = "polywright-make-image"
for = "character"

[outputs]
image = "character.sheet"
"#,
    )
}

/// A rig whose Project Agent calls run with `args`, on the story's kinds
/// and items with a picture model connected, both artists hooked up, the
/// music composer saved with its whole graph, and a real lander. The user
/// lets the Project Agent decide.
fn running(args: Value) -> Rig {
    let mut rig = Rig::new(vec![calls(vec![call("r", RUN, args)]), reply("Started.")])
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..UserSettings::default()
        })
        .with_lander();
    // The tool as the Project Agent is given it.
    let real = polywright_agents::catalog().project_agent.tools;
    let spec = real.into_iter().find(|tool| tool.name == RUN).unwrap();
    rig.catalog.project_agent.tools.push(spec);
    with_story(&rig);
    let sound: KindDef = toml::from_str(super::media_lands::SOUND).unwrap();
    rig.store.inner.save_kind(&sound).unwrap();
    let store = &rig.store.inner;
    store.save_hookup(&frame_artist()).unwrap();
    store.save_hookup(&sheet_artist()).unwrap();
    store
        .save_specialist(&super::media_lands::composer())
        .unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), image_maker()]));
    rig.backend.inner.on_providers(Ok(meta()));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    rig
}

/// Start `rig` and ask for the work.
fn asked(rig: Rig) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the opening's frame");
    h
}

/// What the run call was answered, once the turn has replied, and whether
/// it was refused.
fn answered(h: &mut Harness) -> (String, bool) {
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    result_of(&h.requests(2)[1], "r")
}

#[test]
fn the_project_agent_is_offered_run_naming_the_project_s_own_agents() {
    let mut h = asked(running(
        json!({"agent": "frame-artist", "items": ["shot/opening"]}),
    ));
    h.task_started();
    let tools = &h.requests(1)[0].tools;
    let run = tools.iter().find(|tool| tool.name == RUN).unwrap();
    assert_eq!(
        run.parameters["properties"]["agent"]["enum"],
        json!(["composer", "frame-artist", "sheet-artist"])
    );
    h.stop();
}

#[test]
fn run_starts_a_hooked_up_agent_s_block_with_the_note_as_its_task() {
    let args = json!({
        "agent": "frame-artist",
        "items": ["shot/opening"],
        "piece": "frame",
        "note": "Darker, at night.",
    });
    let rig = running(args);
    rig.backend.inner.keep_blueprints();
    let mut h = asked(rig);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.specialist, "frame-artist");
    assert_eq!(request.blueprint.as_ref().unwrap().name, IMAGE_BLOCK);
    assert_eq!(
        request.inputs[0],
        TaskInput::new("task", InputValue::text("Darker, at night."))
    );
    let record = super::following::record(&h, &task);
    assert_eq!(record.title, "Frame artist: frame");
    let hooked = record.landing.unwrap().hookup.unwrap();
    assert_eq!(hooked.outputs["image"], "frame");
    let (said, failed) = answered(&mut h);
    assert!(!failed, "{said}");
    h.stop();
}

#[test]
fn run_on_several_items_starts_one_task_each() {
    let rig = running(json!({
        "agent": "sheet-artist",
        "items": ["character/mira", "character/nia"],
        "piece": "sheet",
    }));
    rig.store.inner.save_item(&item("character/nia")).unwrap();
    let h = asked(rig);
    let started = h.rig.backend.wait_started(2);
    let targets: Vec<&str> = started.iter().map(|r| r.specialist.as_str()).collect();
    assert_eq!(targets, ["sheet-artist", "sheet-artist"]);
    assert!(started.iter().all(|request| {
        request.instructions.starts_with(
            "Make the `sheet` of the item you are given, from its pieces and the items it links to",
        )
    }));
    h.stop();
}

#[test]
fn a_later_run_in_then_starts_once_the_one_before_has_landed() {
    // The sheet artist draws the new character's sheet, then the frame
    // artist draws the shot she is in from it.
    let rig = running(json!({
        "agent": "sheet-artist",
        "items": ["character/nia"],
        "then": [{"agent": "frame-artist", "items": ["shot/second"], "piece": "frame"}],
    }));
    rig.store.inner.save_item(&item("character/nia")).unwrap();
    let mut second = item("shot/second");
    second.refs = vec![link("characters", "character/nia")];
    rig.store.inner.save_item(&second).unwrap();
    let mut h = asked(rig);
    let first = h.task_started();
    assert_eq!(
        h.rig.backend.started_task(&first).specialist,
        "sheet-artist"
    );
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(RUN_ID, &[("image", "image/png", "nia.png")])));
    fake.on_run_file(Ok(png()));
    finish(&h, &first, RUN_ID, &passed("Nia, front view."));
    landed(&mut h, &first);
    let started = h.rig.backend.wait_started(2);
    let request = &started[1];
    assert_eq!(request.specialist, "frame-artist");
    let nia = saved(&h, "character/nia");
    let sheet = nia.parts[0].path.file_name().to_string();
    assert_eq!(
        input(request, "references"),
        Some(InputValue::files(&[sheet.as_str()]))
    );
    h.stop();
}

#[test]
fn a_built_in_agent_an_unknown_one_and_a_run_with_no_item_are_refused() {
    // A call the schema refuses never reaches the run.
    let mut h = asked(running(json!({"agent": "frame-artist", "items": []})));
    let (said, failed) = answered(&mut h);
    assert!(failed, "{said}");
    assert!(h.rig.backend.started().is_empty());
    h.stop();
    // The call is checked against its schema first, so what the schema
    // refuses is checked here, on the call as it is read.
    let unit = running(json!({})).unit();
    let conversation = polywright_core::ConversationId("c".to_owned());
    let run = |agent: &str, then: Vec<polywright_backend::tools::RunStep>| RunArgs {
        agent: agent.to_owned(),
        items: vec!["shot/opening".to_owned()],
        piece: None,
        note: None,
        then,
    };
    let mut nothing = run("frame-artist", Vec::new());
    nothing.items.clear();
    let said = unit.service.run_agents(&conversation, "x", nothing);
    assert_eq!(
        said.unwrap_err(),
        "run names no item for \"frame-artist\": give the items it fills, each as kind/id"
    );
    let coder = unit
        .service
        .run_agents(&conversation, "x", run("coder", Vec::new()));
    assert_eq!(
        coder.unwrap_err(),
        "\"coder\" is a built-in agent, which run doesn't start: hand it work with \
         dispatch_specialist"
    );
    let ghost = run("ghost", Vec::new()).first();
    let later = unit
        .service
        .run_agents(&conversation, "x", run("frame-artist", vec![ghost]));
    assert_eq!(
        later.unwrap_err(),
        "this project has no agent \"ghost\"; its own agents are composer, frame-artist, \
         sheet-artist"
    );
    let empty = Rig::new(Vec::new()).unit();
    let none = empty
        .service
        .run_agents(&conversation, "x", run("ghost", Vec::new()));
    assert_eq!(
        none.unwrap_err(),
        "this project has no agent \"ghost\"; its own agents are none yet"
    );
}

/// The sheet artist's dispatch for the call `targets` stand for.
fn sheets(targets: &[&str], target: Option<&str>) -> polywright_backend::tools::DispatchCall {
    let mut args: polywright_backend::tools::DispatchArgs = serde_json::from_value(json!({
        "specialist": "sheet-artist",
        "title": "Draw",
        "task": "Draw the sheets",
        "slot": "sheet",
    }))
    .unwrap();
    args.target = target.map(str::to_owned);
    polywright_backend::tools::DispatchCall {
        args,
        targets: targets.iter().map(|target| (*target).to_owned()).collect(),
        then: Vec::new(),
    }
}

#[test]
fn run_on_several_items_is_asked_about_once_under_guide_me_and_starts_each_on_yes() {
    let rig = running(json!({
        "agent": "sheet-artist",
        "items": ["character/mira", "character/nia"],
        "piece": "sheet",
    }));
    rig.store.inner.save_item(&item("character/nia")).unwrap();
    let rig = rig.settings(UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    });
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw both sheets");
    let question = h.question();
    assert!(
        question.prompt.contains("once for each of 2 items"),
        "{}",
        question.prompt
    );
    assert!(h.rig.backend.started().is_empty(), "nothing before the yes");
    h.send(polywright_core::Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: polywright_core::conversation::Answer::Option(0),
    });
    assert_eq!(h.rig.backend.wait_started(2).len(), 2);
    h.stop();
}

#[test]
fn several_items_that_cannot_all_start_say_why_before_anything_starts() {
    let unit = running(json!({})).unit();
    let conversation = unit.service.open_conversation();
    // A target and targets both: refused as the call is read.
    let both = sheets(&["character/nia"], Some("character/mira"));
    assert!(
        unit.service
            .dispatch_call(&conversation, "c", both)
            .is_err()
    );
    // One that can't run stops them all before anything starts.
    let one_bad = sheets(&["character/mira", "nope/x"], None);
    let said = unit.service.dispatch_call(&conversation, "c", one_bad);
    assert!(said.is_err(), "{said:?}");
    assert!(unit.rig.backend.started().is_empty());
}

#[test]
fn several_items_none_of_which_start_say_so_a_line_each() {
    let mut rig = running(json!({}));
    rig.real_lander = None;
    rig.fs_lander = None;
    rig.lander.fail("open");
    rig.store.inner.save_item(&item("character/nia")).unwrap();
    let unit = rig.unit();
    let conversation = unit.service.open_conversation();
    let asked = sheets(&["character/mira", "character/nia"], None);
    let said = unit
        .service
        .dispatch_call(&conversation, "c", asked)
        .unwrap_err();
    assert_eq!(said.matches(" did not start: ").count(), 2, "{said}");
}
