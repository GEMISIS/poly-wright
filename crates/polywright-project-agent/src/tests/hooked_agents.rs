//! An agent that is a hookup of an installed blueprint, end to end on the
//! scripted backend: its inputs are filled from the picked item's pieces,
//! its block is installed and started by name with typed inputs, what its
//! run hands back lands on the piece the hookup names, and a file that
//! breaks its piece's contract continues the same run, twice at most, then
//! ends in the report. An agent saved whole runs exactly as before.

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{DISPATCH_SPECIALIST, DispatchArgs};
use polywright_backend::{
    AttachmentContent, BackendError, InputValue, RunArtifact, RunFile, RunOutputs, RunStanding,
    TaskEvent, TaskInput, TaskRequest,
};
use polywright_context::testing::Seed;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::conversation::MessageContent;
use polywright_core::decision::AutonomyLevel;
use polywright_core::hookup::Hookup;
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::settings::UserSettings;
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::{Event, TaskId, blueprints};
use polywright_testkit::wait_until;
use serde_json::{Value, json};

use super::following::running_in;
use super::kinds::*;
use super::media_lands::{ended, passed, timed_sound_of};
use super::support::*;
use super::wrong_files::wav;
use crate::run::HOOKED_KEY;

const IMAGE_BLOCK: &str = "polywright-make-image";
const RUN: &str = "make-image-1793005905-57702a5df581";

/// A model that makes pictures, connected.
pub(crate) fn image_maker() -> ModelInfo {
    ModelInfo {
        provider: "meta".to_string(),
        model: "muse-image-1.0".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: vec!["image/*".to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// The providers of the models, connected, in the user's order.
pub(crate) fn meta() -> (Vec<ProviderInfo>, Vec<String>) {
    let provider = |id: &str| ProviderInfo {
        id: id.to_string(),
        name: id.to_uppercase(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    };
    let ids = ["meta", "acme", "google"];
    let order = ids.iter().map(|id| id.to_string()).collect();
    (ids.iter().map(|id| provider(id)).collect(), order)
}

/// The frame artist: the picture block, hooked up to a shot's pieces.
fn frame_artist() -> Hookup {
    let text = r#"
schema = 2
id = "frame-artist"
name = "Frame artist"
description = "Draws a shot's frame from its title and its cast."
blueprint = "polywright-make-image"
for = "shot"

[inputs]
context = "shot.title"
references = "shot.characters.sheet"

[with]
instructions = "Wide cinematic frames, muted palette."

[outputs]
image = "shot.frame"
"#;
    toml::from_str(text).unwrap()
}

/// The sheet artist: the picture block, hooked up to a character's sheet.
fn sheet_artist() -> Hookup {
    let text = r#"
schema = 2
id = "sheet-artist"
name = "Sheet artist"
blueprint = "polywright-make-image"
for = "character"

[outputs]
image = "character.sheet"
"#;
    toml::from_str(text).unwrap()
}

/// A dispatch of `agent` on `target`, as the Project Agent writes it.
fn dispatch(agent: &str, target: &str) -> Value {
    json!({
        "specialist": agent,
        "title": "Draw the frame",
        "task": "Draw this shot's frame",
        "target": target,
    })
}

/// A rig whose Project Agent dispatches `args`, on the story's kinds and
/// items with both pictures models connected, the frame artist saved, and
/// a real lander.
fn rig(args: Value) -> Rig {
    rig_with(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
}

/// [`rig`], its Project Agent taking `steps`.
fn rig_with(steps: Vec<Step>) -> Rig {
    let rig = Rig::new(steps)
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..UserSettings::default()
        })
        .with_lander();
    with_story(&rig);
    rig.store.inner.save_hookup(&frame_artist()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), image_maker()]));
    rig.backend.inner.on_providers(Ok(meta()));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    rig
}

/// Start `rig` and ask for the frame: the harness, once the dispatch is
/// answered.
fn asked(rig: Rig) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the opening's frame");
    h
}

/// What the dispatch was told when it was refused before anything started.
fn refused(rig: Rig) -> String {
    let mut h = asked(rig);
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert!(h.rig.backend.started().is_empty());
    h.stop();
    said
}

/// What the run `run` handed back: `files`, each `(name, mime, path)`.
pub(crate) fn handed(run: &str, files: &[(&str, &str, &str)]) -> RunOutputs {
    RunOutputs {
        run_id: run.to_string(),
        standing: RunStanding::Done,
        answer: None,
        artifacts: files
            .iter()
            .map(|(name, mime, path)| RunArtifact {
                name: name.to_string(),
                mime_type: mime.to_string(),
                path: path.to_string(),
                sha256: None,
                size: None,
            })
            .collect(),
        segment: 1,
        segment_artifacts: files.iter().map(|(name, ..)| name.to_string()).collect(),
    }
}

/// The run `run` of `task` ends well, answering `summary`.
pub(crate) fn finish(h: &Harness, task: &TaskId, run: &str, summary: &str) {
    running_in(h, task, run, "hand_back");
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: summary.to_string(),
                ..TaskResult::default()
            }),
        },
    );
}

/// The typed input `name` of `request`.
pub(crate) fn input(request: &TaskRequest, name: &str) -> Option<InputValue> {
    let mut inputs = request.inputs.iter();
    let found = inputs.find(|input| input.name == name);
    found.map(|input| input.value.clone())
}

/// The item `key` as the project has it.
pub(crate) fn saved(h: &Harness, key: &str) -> ItemRecord {
    let item = h.rig.store.inner.load_item(&super::kinds::key(key));
    item.unwrap().unwrap()
}

/// Wait until `task` has landed.
pub(crate) fn landed(h: &mut Harness, task: &TaskId) {
    let task = task.clone();
    h.until("the task lands", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
                if record.id == task && record.disposition == TaskDisposition::Landed)
        })
    });
}

#[test]
fn a_hooked_agent_starts_its_block_by_name_with_typed_inputs_and_lands_its_artifact() {
    let rig = rig(dispatch("frame-artist", "shot/opening"));
    rig.backend.inner.keep_blueprints();
    let mut h = asked(rig);
    let task = h.task_started();
    // The Project Agent was told of it among the agents it can dispatch.
    let told = block(&h.requests(1)[0], "specialists");
    assert!(
        told.contains("- frame-artist: Draws a shot's frame from its title and its cast."),
        "{told}"
    );
    let request = h.rig.backend.started_task(&task);
    // Its block was installed, and the run names it at that revision. The
    // fake refuses what Leviath's own resolver would, so the block took
    // these inputs and files as they were sent.
    let installed = h.rig.backend.inner.installed_blueprints();
    let block = installed.iter().find(|b| b.name == IMAGE_BLOCK).unwrap();
    let named = request.blueprint.clone().unwrap();
    assert_eq!(
        (named.name.as_str(), &named.digest),
        (IMAGE_BLOCK, &block.digest)
    );
    assert_eq!(request.graph.get(HOOKED_KEY), None);
    assert_eq!(request.graph.get("mcp_servers"), None);
    assert_eq!(request.context, Vec::new());
    assert_eq!(request.constraints, Vec::<String>::new());
    // Each input the hookup fills, typed: the dispatch's words as the
    // task, the fixed instructions, the shot's title, and its cast's
    // sheets as files.
    assert_eq!(
        request.inputs,
        vec![
            TaskInput::new("task", InputValue::text("Draw this shot's frame")),
            TaskInput::new(
                "instructions",
                InputValue::text("Wide cinematic frames, muted palette.")
            ),
            TaskInput::new("context", InputValue::text("The opening")),
            TaskInput::new("references", InputValue::files(&["mira.png"])),
        ]
    );
    let files: Vec<_> = request.attachments.iter().collect();
    assert_eq!(files.len(), 1);
    assert_eq!(
        (
            files[0].name.as_str(),
            &files[0].content,
            files[0].region.as_deref(),
            files[0].caption.as_deref()
        ),
        (
            "mira.png",
            &AttachmentContent::Path("art/mira.png".to_string()),
            Some("references"),
            Some("character/mira: its sheet")
        )
    );
    let record = super::following::record(&h, &task);
    assert_eq!(
        record.runs_as,
        Some(blueprints::by_name_words(IMAGE_BLOCK, &block.digest))
    );
    let hooked = record.landing.as_ref().unwrap().hookup.clone().unwrap();
    assert_eq!(
        (
            hooked.agent.as_str(),
            hooked.blueprint.as_str(),
            hooked.note_region.as_deref()
        ),
        ("frame-artist", IMAGE_BLOCK, Some("note"))
    );
    assert_eq!(
        hooked.outputs.get("image").map(String::as_str),
        Some("frame")
    );

    // The run hands its picture back as the artifact `image`, and Leviath
    // also wrote it into the task's copy.
    std::fs::write(record.workdir.join("image.png"), png()).unwrap();
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(RUN, &[("image", "image/png", "image.png")])));
    fake.on_run_file(Ok(png()));
    finish(&h, &task, RUN, &passed("The harbor at dawn."));
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded);
    landed(&mut h, &task);
    // It landed on the piece the hookup names, as that piece's file, and
    // the copy Leviath wrote is no file of the project.
    let shot = saved(&h, "shot/opening");
    let frame = shot.parts.iter().find(|part| part.slot == "frame").unwrap();
    let root = h.rig.project.root.clone();
    assert_eq!(
        std::fs::read(root.join(frame.path.as_str())).unwrap(),
        png()
    );
    assert!(!root.join("image.png").exists());
    assert_eq!(
        shot.provenance.unwrap().agent.as_deref(),
        Some("frame-artist")
    );
    let calls = h.rig.backend.calls();
    assert!(calls.contains(&FakeBackendCall::RunOutputs(RUN.to_string())));
    assert!(calls.contains(&FakeBackendCall::RunFile {
        run_id: RUN.to_string(),
        file: RunFile::Artifact("image".to_string()),
    }));
    h.stop();
}

#[test]
fn a_panel_button_of_a_hooked_agent_starts_its_block_on_the_part_it_remakes() {
    let rig = rig_with(Vec::new());
    rig.backend.inner.keep_blueprints();
    let unit = rig.unit();
    unit.service.open_conversation();
    let ask = polywright_core::worker::InvokeAsk {
        agent: "frame-artist".to_owned(),
        prompt: "Draw this shot's frame".to_owned(),
        items: vec!["shot/opening".to_owned()],
        slot: Some("frame".to_owned()),
        only: true,
        ..polywright_core::worker::InvokeAsk::default()
    };
    let started = unit.service.invoke_once("shots", "Shots", &ask);
    let Ok(crate::panel_host::Dispatched::Started(task, _)) = started else {
        panic!("{started:?}");
    };
    let request = unit.rig.backend.started_task(&task);
    let named = request.blueprint.clone().unwrap();
    assert_eq!(named.name, IMAGE_BLOCK);
    assert_eq!(
        input(&request, "context"),
        Some(InputValue::text("The opening"))
    );
    // One whose blueprint isn't there starts nothing, and says why.
    let mut sheets = sheet_artist();
    sheets.blueprint = "storyboarder".to_string();
    unit.rig.store.inner.save_hookup(&sheets).unwrap();
    let ask = polywright_core::worker::InvokeAsk {
        agent: "sheet-artist".to_owned(),
        items: vec!["character/mira".to_owned()],
        slot: Some("sheet".to_owned()),
        ..ask
    };
    let refused = unit.service.invoke_once("cast", "Cast", &ask).map(drop);
    let said = refused.map_err(String::from).unwrap_err();
    assert!(said.contains("runs the blueprint `storyboarder`"), "{said}");
}

#[test]
fn on_a_leviath_that_keeps_no_blueprints_the_block_s_graph_is_sent_with_the_same_inputs() {
    // This frame artist's task is a piece of the shot: what the dispatch
    // says in words is then the note for this run.
    let rig = rig(dispatch("frame-artist", "shot/opening"));
    let mut hookup = frame_artist();
    hookup.inputs.remove("context");
    hookup
        .inputs
        .insert("task".to_string(), "shot.title".parse().unwrap());
    rig.store.inner.save_hookup(&hookup).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, None);
    assert_eq!(request.graph["entry"], json!("prepare"));
    assert_eq!(request.graph.get(HOOKED_KEY), None);
    assert_eq!(
        (input(&request, "task"), input(&request, "note")),
        (
            Some(InputValue::text("The opening")),
            Some(InputValue::text("Draw this shot's frame"))
        )
    );
    assert_eq!(
        input(&request, "references"),
        Some(InputValue::files(&["mira.png"]))
    );
    h.stop();
}

#[test]
fn a_hookup_that_no_longer_fits_the_kinds_is_refused_saying_what_is_valid() {
    let rig = rig(dispatch("frame-artist", "shot/opening"));
    let mut hookup = frame_artist();
    hookup
        .inputs
        .insert("context".to_string(), "shot.synopsis".parse().unwrap());
    rig.store.inner.save_hookup(&hookup).unwrap();
    assert_eq!(
        refused(rig),
        "The agent \"frame-artist\" can't start:\n- `shot` has no piece `synopsis`; it has \
         title, characters, location, frame, boards"
    );
}

#[test]
fn a_dispatch_that_names_no_item_a_piece_it_does_not_fill_or_more_than_it_takes_is_refused() {
    let mut none = dispatch("frame-artist", "shot/opening");
    none.as_object_mut().unwrap().remove("target");
    assert_eq!(
        refused(rig(none)),
        "\"frame-artist\" works on one `shot` item: name it in target, as shot/<id>."
    );
    let mut other = dispatch("frame-artist", "shot/opening");
    other["slot"] = json!("boards");
    assert_eq!(
        refused(rig(other)),
        "\"frame-artist\" doesn't fill shot/opening's `boards`: it fills frame."
    );
    let mut counted = dispatch("frame-artist", "shot/opening");
    counted["slot"] = json!("frame");
    counted["count"] = json!(3);
    counted["live_view"] = json!(true);
    assert_eq!(
        refused(rig(counted)),
        "\"frame-artist\" is hooked up to the pieces of a `shot` item, so it takes a target, a \
         task in words and a focus, not live_view, count: its hookup says what it reads."
    );
    let gone = dispatch("frame-artist", "shot/nowhere");
    let said = refused(rig(gone));
    assert!(
        said.contains("There is no item shot/nowhere in this project."),
        "{said}"
    );
    let said = refused(rig(dispatch("frame-artist", "nonsense")));
    assert!(said.contains("nonsense"), "{said}");
}

#[test]
fn a_block_no_connected_model_can_draw_for_is_refused_saying_what_to_connect() {
    let rig = rig(dispatch("frame-artist", "shot/opening"));
    rig.backend.inner.on_models(Ok(vec![muse()]));
    let said = refused(rig);
    assert!(
        said.starts_with(
            "No connected model makes image/* for illustration, which the make-image block's \
             draw stage needs."
        ),
        "{said}"
    );
}

#[test]
fn a_blueprint_that_is_neither_a_block_nor_installed_is_refused() {
    let rig = rig(dispatch("frame-artist", "shot/opening"));
    let mut hookup = frame_artist();
    hookup.blueprint = "storyboarder".to_string();
    rig.store.inner.save_hookup(&hookup).unwrap();
    let said = refused(rig);
    assert!(
        said.starts_with(
            "The agent \"frame-artist\" runs the blueprint `storyboarder`, which is not \
             installed in Leviath and is none of PolyWright's own (polywright-make-image, "
        ),
        "{said}"
    );
}

/// An installed blueprint that makes a sound: it takes the task in words
/// and a note, requires a plate picture, and hands back `audio`.
fn sound_maker() -> Value {
    json!({
        "title": "Sound maker",
        "entry": "make",
        "inputs": [
            task_input(),
            {"name": "note", "type": {"kind": "text"}, "binds": [{"region": "note"}]},
            {"name": "plate", "type": {"kind": "file", "accepts": ["image/*"]},
             "binds": [{"region": "plate"}]},
            {"name": "project", "type": {"kind": "text"}, "binds": [{"region": "project"}]},
        ],
        "layout": layout(vec![
            pinned("task"),
            pinned("note"),
            pinned("project"),
            taking("plate", "image/*"),
            json!({"name": "conversation", "kind": {"kind": "sliding_window", "max_items": 40}, "budget": "30%"}),
        ]),
        "stages": [
            {"name": "make", "mode": "output", "allow_complete": true,
             "require_output": true, "tools": ["submit_output"],
             "model": {"models": [{"model": "muse-spark-1.3"}]},
             "output": {"format": "markdown",
                        "artifacts": [{"name": "audio", "mime_type": "audio/*", "required": true}]}},
        ],
        "edges": [],
    })
}

/// The composer: the installed sound maker, hooked up to a sound's audio.
fn composer() -> Hookup {
    let text = r#"
schema = 2
id = "composer"
name = "Composer"
blueprint = "sound-maker"
for = "sound"

[outputs]
audio = "sound.audio"
"#;
    toml::from_str(text).unwrap()
}

/// A rig on a Leviath that keeps blueprints, with the sound maker
/// installed and hooked up as the composer to a sound kind whose audio
/// holds to 2 seconds, and the Project Agent dispatching it on the theme.
fn composing() -> Rig {
    let rig = rig(json!({
        "specialist": "composer",
        "title": "Compose the theme",
        "task": "A calm theme for the gate",
        "target": "sound/theme",
        "constraints": ["Under a minute"],
        "acceptance": ["It loops"],
    }));
    rig.backend.inner.keep_blueprints();
    let manifest = blueprints::saved_manifest("sound-maker", "1", "Makes a sound.", &sound_maker());
    rig.backend
        .inner
        .seed_blueprint("sound-maker", &manifest.unwrap());
    let sound: KindDef = toml::from_str(&timed_sound_of(2)).unwrap();
    rig.store.inner.save_kind(&sound).unwrap();
    rig.store.inner.save_item(&item("sound/theme")).unwrap();
    rig.store.inner.save_hookup(&composer()).unwrap();
    rig
}

/// The composer's run hands back a WAV each time it ends: of each of
/// `takes` seconds, in order, the last from then on.
fn takes(h: &Harness, takes: &[f64]) {
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed("run-s", &[("audio", "audio/wav", "audio.wav")])));
    for seconds in takes {
        fake.on_run_file(Ok(wav(*seconds)));
    }
}

/// The composer's run ends.
fn composed(h: &Harness, task: &TaskId) {
    finish(h, task, "run-s", "Composed.");
}

/// The continuations sent so far: the text and the region of each.
pub(crate) fn continued(h: &Harness) -> Vec<(String, Option<String>)> {
    let calls = h.rig.backend.calls().into_iter();
    calls
        .filter_map(|call| match call {
            FakeBackendCall::Continue { text, region, .. } => Some((text, region)),
            _ => None,
        })
        .collect()
}

/// Wait until `count` continuations were sent.
pub(crate) fn wait_continued(h: &Harness, count: usize) -> Vec<(String, Option<String>)> {
    wait_until("the run to be continued", &mut || {
        continued(h).len() >= count
    });
    continued(h)
}

/// The saved record of `task` once it is running again after `count`
/// continuations.
fn running_again(h: &Harness, task: &TaskId, count: u32) -> TaskRecord {
    let find = || {
        let record = super::following::record(h, task);
        let hooked = record.landing.as_ref().and_then(|l| l.hookup.clone());
        let going = !record.status.is_terminal();
        (going && hooked.is_some_and(|hooked| hooked.continued == count)).then_some(record)
    };
    wait_until("the task to run again", &mut || find().is_some());
    find().unwrap()
}

#[test]
fn an_installed_blueprint_starts_pinned_with_only_the_inputs_it_declares() {
    let mut h = asked(composing());
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    let installed = h.rig.backend.inner.installed_blueprints();
    let maker = installed.iter().find(|b| b.name == "sound-maker").unwrap();
    let named = request.blueprint.clone().unwrap();
    assert_eq!(
        (named.name.as_str(), &named.digest),
        ("sound-maker", &maker.digest)
    );
    // The task in words, typed; the project block it declares an input
    // for; and nothing else PolyWright gives every task.
    assert_eq!(
        request.inputs,
        vec![TaskInput::new(
            "task",
            InputValue::text("A calm theme for the gate")
        )]
    );
    let names: Vec<&str> = request.context.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["project"]);
    assert_eq!(
        (&request.constraints, &request.acceptance),
        (&Vec::new(), &Vec::new())
    );
    let record = super::following::record(&h, &task);
    assert_eq!(
        record.runs_as,
        Some(blueprints::by_name_words("sound-maker", &maker.digest))
    );
    h.stop();
}

#[test]
fn a_file_that_breaks_its_contract_continues_the_same_run_with_what_was_found() {
    let mut h = asked(composing());
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    // A second too short of the two the piece asks: the run goes on, told
    // what was measured, in the region its `note` input binds.
    takes(&h, &[1.0, 2.0]);
    composed(&h, &task);
    let told = wait_continued(&h, 1);
    let (text, region) = &told[0];
    assert_eq!(region.as_deref(), Some("note"));
    assert!(
        text.starts_with(
            "PolyWright checked what this run handed back, and it can't be kept as it is.\n\n\
             sound/theme's audio came back lacking:\n- audio@1 "
        ),
        "{text}"
    );
    assert!(
        text.contains("expected") && text.contains("found"),
        "{text}"
    );
    assert!(
        text.ends_with("hand it back the same way under the same name."),
        "{text}"
    );
    // The same task, running again: no second task, no card of an end.
    let record = running_again(&h, &task, 1);
    assert_eq!(record.status, TaskStatus::Running { stage: None });
    assert_eq!(h.rig.backend.started().len(), 1);
    // Its second answer holds, and lands.
    composed(&h, &task);
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded);
    landed(&mut h, &task);
    let theme = saved(&h, "sound/theme");
    assert_eq!(theme.parts.len(), 1);
    assert_eq!(continued(&h).len(), 1);
    // Nothing is left on the repairs ledger for the piece.
    let root = h.rig.project.root.clone();
    wait_until("the piece to be released", &mut || {
        let repairs = crate::mend::Repairs::new(&root);
        repairs.get(&key("sound/theme"), "audio").is_none()
    });
    h.stop();
}

#[test]
fn a_run_continued_twice_that_still_breaks_the_contract_ends_in_the_report() {
    let mut h = asked(composing());
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    takes(&h, &[1.0, 0.5, 1.5]);
    composed(&h, &task);
    wait_continued(&h, 1);
    running_again(&h, &task, 1);
    composed(&h, &task);
    wait_continued(&h, 2);
    running_again(&h, &task, 2);
    composed(&h, &task);
    let record = ended(&mut h, &task);
    assert!(
        matches!(&record.status, TaskStatus::Failed { message } if message.starts_with("Nothing landed")),
        "{:?}",
        record.status
    );
    // No third continuation, and no repair task: whoever asked is told,
    // in detail.
    let report = h.notice_message();
    assert!(
        report.starts_with(
            "sound/theme's audio could not be made to its contract by composer: its run was \
             continued 2 times with what was found, and "
        ),
        "{report}"
    );
    assert!(
        report.contains(&format!("The run ({}) first came back lacking:", task.0)),
        "{report}"
    );
    assert!(
        report.contains("After continuation 1 it came back lacking:")
            && report.contains("After continuation 2 it came back lacking:"),
        "{report}"
    );
    assert!(
        report.contains("What was asked:\nA calm theme for the gate"),
        "{report}"
    );
    h.sync();
    assert_eq!(continued(&h).len(), 2);
    assert_eq!(h.rig.backend.started().len(), 1);
    h.stop();
}

#[test]
fn a_run_leviath_wont_continue_ends_failed_and_reports() {
    let rig = composing();
    let refusal = BackendError::Rejected("the run has not finished".to_string());
    rig.backend.inner.on_continue_run(Err(refusal));
    let mut h = asked(rig);
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    takes(&h, &[1.0]);
    composed(&h, &task);
    let record = ended(&mut h, &task);
    assert_eq!(
        record.status,
        TaskStatus::Failed {
            message: "What it made breaks its piece's contract, and PolyWright couldn't continue \
                      its run to have it made again: the backend refused the request: the run \
                      has not finished"
                .to_string()
        }
    );
    let report = h.notice_message();
    assert!(
        report.contains("its run was continued once with what was found"),
        "{report}"
    );
    h.stop();
}

#[test]
fn an_artifact_of_a_type_its_piece_does_not_take_is_refused_and_nothing_lands() {
    let mut h = asked(composing());
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed("run-s", &[("audio", "text/plain", "audio.txt")])));
    finish(&h, &task, "run-s", "Composed.");
    let record = ended(&mut h, &task);
    assert_eq!(
        record.status,
        TaskStatus::Failed {
            message: "Nothing landed: none of the 1 files the run handed back was kept for \
                      sound/theme, which takes audio/*. The task's notes say why."
                .to_string()
        }
    );
    let notes = record.result.unwrap().notes.join("\n");
    assert!(
        notes.contains(
            "\"audio\" wasn't kept: it is text/plain, and nothing this task fills \
             (sound/theme's audio) takes that."
        ),
        "{notes}"
    );
    // A type is no measured shortfall: the run is not continued.
    h.sync();
    assert_eq!(continued(&h), Vec::new());
    h.stop();
}

/// An MP3's first bytes: what live run 7's composer made and called a WAV.
const MP3: &[u8] = b"ID3\x04\x00\x00\x00\x00\x00\x00 a forest loop";

/// [`composing`] into a sound kind of `kind`'s text, its run handing back
/// an MP3 it calls `audio/wav`, ended with `summary`.
fn composed_mp3(kind: &str, summary: &str) -> (Harness, TaskId, TaskRecord) {
    let rig = composing();
    let sound: KindDef = toml::from_str(kind).unwrap();
    rig.store.inner.save_kind(&sound).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed("run-s", &[("audio", "audio/wav", "audio.wav")])));
    fake.on_run_file(Ok(MP3.to_vec()));
    finish(&h, &task, "run-s", summary);
    let record = ended(&mut h, &task);
    (h, task, record)
}

#[test]
fn music_the_run_called_wav_lands_as_the_mp3_its_bytes_are() {
    let said = "Produced audio (audio/wav, 724 KB).";
    let (mut h, task, record) = composed_mp3(super::media_lands::SOUND, said);
    assert_eq!(record.status, TaskStatus::Succeeded);
    landed(&mut h, &task);
    let root = h.rig.project.root.clone();
    assert_eq!(
        std::fs::read(root.join("sounds/theme-audio.mp3")).unwrap(),
        MP3
    );
    assert!(!root.join("sounds/theme-audio.wav").exists());
    // The task's record of what the run handed back says what the file is
    // too (live run 11), and so does what the run said it made (run 7).
    let result = record.result.unwrap();
    let mimes: Vec<&str> = result.outputs.iter().map(|o| o.mime.as_str()).collect();
    assert_eq!(mimes, ["audio/mpeg"]);
    assert!(
        result
            .summary
            .contains("Produced audio (audio/mpeg, 724 KB)."),
        "{}",
        result.summary
    );
    assert!(!result.summary.contains("audio/wav"), "{}", result.summary);
    h.stop();
}

#[test]
fn music_whose_bytes_its_piece_takes_none_of_is_not_kept_and_says_why() {
    let only_wav =
        super::media_lands::SOUND.replace(r#"accepts = ["audio/*"]"#, r#"accepts = ["audio/wav"]"#);
    let (h, _, record) = composed_mp3(&only_wav, "A loop.");
    let failed = matches!(&record.status,
        TaskStatus::Failed { message } if message.starts_with("Nothing landed"));
    assert!(failed, "{:?}", record.status);
    let notes = record.result.unwrap().notes.join("\n");
    assert!(
        notes.contains(
            "its bytes are audio/mpeg, not the audio/wav the run said, and sound/theme's \
             audio takes no audio/mpeg"
        ),
        "{notes}"
    );
    assert!(!h.rig.project.root.join("sounds").exists());
    h.stop();
}

#[test]
fn a_run_that_hands_back_no_declared_artifact_or_whose_listing_cant_be_read_says_so() {
    let mut h = asked(composing());
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    finish(&h, &task, "run-s", "Composed.");
    let record = ended(&mut h, &task);
    let notes = record.result.unwrap().notes.join("\n");
    assert!(
        notes.contains(
            "The run handed back no file named `audio`, which is what fills the audio piece."
        ),
        "{notes}"
    );
    h.stop();

    let mut h = asked(composing());
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    let unread = BackendError::Transport("offline".to_string());
    h.rig.backend.inner.on_run_outputs(Err(unread));
    finish(&h, &task, "run-s", "Composed.");
    let record = ended(&mut h, &task);
    let notes = record.result.unwrap().notes.join("\n");
    assert!(
        notes.contains("PolyWright couldn't read what the run handed back: "),
        "{notes}"
    );
    h.stop();
}

#[test]
fn a_required_input_whose_piece_is_empty_is_refused_before_anything_starts() {
    let rig = composing();
    let mut graph = sound_maker();
    graph["inputs"][2]["required"] = json!(true);
    let manifest = blueprints::saved_manifest("sound-maker", "1", "Makes a sound.", &graph);
    rig.backend
        .inner
        .seed_blueprint("sound-maker", &manifest.unwrap());
    // Unwired, the hookup itself is unsound.
    let unwired = refused(rig);
    assert_eq!(
        unwired,
        "The agent \"composer\" can't start:\n- the required input `plate` (a file (image/*)) \
         is not filled: name a piece for it in [inputs], or set it in [with]"
    );
    // Wired to a piece this sound has nothing in, it says which.
    let rig = composing();
    rig.backend
        .inner
        .seed_blueprint("sound-maker", &manifest_of(&graph));
    let sound: KindDef = toml::from_str(&format!(
        "{}\n[[parts]]\nname = \"cover\"\naccepts = [\"image/*\"]\n",
        timed_sound_of(2)
    ))
    .unwrap();
    rig.store.inner.save_kind(&sound).unwrap();
    let mut hookup = composer();
    hookup
        .inputs
        .insert("plate".to_string(), "sound.cover".parse().unwrap());
    rig.store.inner.save_hookup(&hookup).unwrap();
    assert_eq!(
        refused(rig),
        "The agent \"composer\" can't start on sound/theme:\n- sound/theme has nothing in \
         `sound.cover` for the required input `plate`"
    );
}

/// `graph` as the manifest the sound maker is installed from.
fn manifest_of(graph: &Value) -> String {
    blueprints::saved_manifest("sound-maker", "1", "Makes a sound.", graph).unwrap()
}

#[test]
fn a_later_step_of_a_plan_that_is_a_hooked_up_agent_starts_when_the_step_before_lands() {
    // The sheet artist draws the new character's sheet, then the frame
    // artist draws the shot she is in from it: the frame's reference is
    // empty when the plan is checked, and the step before it makes it.
    let mut args = dispatch("sheet-artist", "character/nia");
    args["then"] = json!([dispatch("frame-artist", "shot/second")]);
    let rig = rig(args);
    rig.store.inner.save_hookup(&sheet_artist()).unwrap();
    rig.store.inner.save_item(&item("character/nia")).unwrap();
    let mut second = item("shot/second");
    second.refs = vec![link("characters", "character/nia")];
    rig.store.inner.save_item(&second).unwrap();
    let mut h = asked(rig);
    let first = h.task_started();
    let request = h.rig.backend.started_task(&first);
    assert_eq!(request.specialist, "sheet-artist");
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(RUN, &[("image", "image/png", "nia.png")])));
    fake.on_run_file(Ok(png()));
    finish(&h, &first, RUN, &passed("Nia, front view."));
    landed(&mut h, &first);
    // The frame artist starts by itself, handed the sheet just made.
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
fn a_piece_another_hooked_up_agent_makes_must_exist_first() {
    let rig = rig(dispatch("frame-artist", "shot/second"));
    rig.store.inner.save_hookup(&sheet_artist()).unwrap();
    rig.store.inner.save_item(&item("character/nia")).unwrap();
    let mut second = item("shot/second");
    second.refs = vec![link("characters", "character/nia")];
    rig.store.inner.save_item(&second).unwrap();
    let said = refused(rig);
    assert!(
        said.starts_with(
            "shot/second is made from character/nia's sheet, which is empty, so nothing was \
             started. sheet-artist makes character/nia's sheet."
        ),
        "{said}"
    );
}

#[test]
fn a_piece_that_leads_to_no_one_kind_is_neither_read_nor_made() {
    let mut kinds = story_kinds();
    let note = "id = \"note\"\nname = \"Note\"\n[[refs]]\nname = \"about\"\n";
    kinds.push(toml::from_str(note).unwrap());
    let catalog = polywright_core::kind::KindCatalog::with_project(kinds).0;
    let mut hookup = frame_artist();
    let wired = [
        // No such link, no such kind, and a link to items of any kind.
        ("a", "shot.nowhere.sheet"),
        ("b", "ghost.characters.sheet"),
        ("c", "note.about.title"),
        // The same piece twice is read once.
        ("d", "shot.title"),
        ("e", "shot.title"),
    ];
    hookup.inputs = wired
        .iter()
        .map(|(input, at)| (input.to_string(), at.parse().unwrap()))
        .collect();
    let seen = crate::run::as_specialist(&hookup, &catalog);
    let title = KindRef {
        kind: super::kinds::kind("shot"),
        slot: Some("title".to_string()),
    };
    assert_eq!(seen.consumes, vec![title]);
    assert_eq!((seen.id.as_str(), seen.read_only), ("frame-artist", false));
}

/// An installed blueprint that films a clip from pictures, in the order
/// they are given.
fn clip_maker() -> Value {
    json!({
        "title": "Clip maker",
        "entry": "film",
        "inputs": [
            task_input(),
            {"name": "frames", "required": true, "binds": [{"region": "frames"}],
             "type": {"kind": "list", "item": {"kind": "file", "accepts": ["image/*"]}}},
        ],
        "layout": layout(vec![
            pinned("task"),
            taking("frames", "image/*"),
            json!({"name": "conversation", "kind": {"kind": "sliding_window", "max_items": 40}, "budget": "30%"}),
        ]),
        "stages": [
            {"name": "film", "mode": "output", "allow_complete": true,
             "require_output": true, "tools": ["submit_output"],
             "model": {"models": [{"model": "muse-spark-1.3"}]},
             "output": {"format": "markdown",
                        "artifacts": [{"name": "clip", "mime_type": "video/*", "required": true}]}},
        ],
        "edges": [],
    })
}

#[test]
fn a_clip_maker_is_handed_the_frames_that_link_to_its_beat_in_the_frames_order() {
    let rig = rig(json!({
        "specialist": "clip-maker",
        "title": "Film the beat",
        "task": "Film this beat from its frames",
        "target": "beat/dawn",
    }));
    rig.backend.inner.keep_blueprints();
    let manifest = blueprints::saved_manifest("clip-maker", "1", "Films a clip.", &clip_maker());
    rig.backend
        .inner
        .seed_blueprint("clip-maker", &manifest.unwrap());
    let kinds = [
        "id = \"beat\"\nname = \"Beat\"\n[[parts]]\nname = \"clip\"\naccepts = [\"video/*\"]\n",
        "id = \"frame\"\nname = \"Frame\"\n\
         fields = { type = \"object\", properties = { order = { type = \"integer\" } } }\n\
         [[parts]]\nname = \"picture\"\naccepts = [\"image/*\"]\n\
         [[refs]]\nname = \"beat\"\nkind = \"beat\"\n",
    ];
    for kind in kinds {
        let kind: KindDef = toml::from_str(kind).unwrap();
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let store = &rig.store.inner;
    store.save_item(&item("beat/dawn")).unwrap();
    // Saved out of order: the frames say where they come.
    for (id, order) in [("wave", 2), ("lamp", 1), ("gull", 3)] {
        let path = format!("art/{id}.png");
        std::fs::write(rig.project.root.join(&path), png()).unwrap();
        let mut frame = item(&format!("frame/{id}"));
        frame.fields.insert("order".to_string(), json!(order));
        frame
            .parts
            .push(part("picture", &path, "image/png", &png()));
        frame.refs = vec![link("beat", "beat/dawn")];
        store.save_item(&frame).unwrap();
    }
    let hookup: Hookup = toml::from_str(
        "schema = 2\nid = \"clip-maker\"\nname = \"Clip maker\"\nblueprint = \"clip-maker\"\n\
         for = \"beat\"\n[inputs]\nframes = \"beat<frame.picture\"\n\
         [outputs]\nclip = \"beat.clip\"\n",
    )
    .unwrap();
    store.save_hookup(&hookup).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(
        input(&request, "frames"),
        Some(InputValue::files(&["lamp.png", "wave.png", "gull.png"]))
    );
    let placed: Vec<(&str, Option<&str>)> = request
        .attachments
        .iter()
        .map(|file| (file.name.as_str(), file.region.as_deref()))
        .collect();
    assert_eq!(
        placed,
        vec![
            ("lamp.png", Some("frames")),
            ("wave.png", Some("frames")),
            ("gull.png", Some("frames")),
        ]
    );
    h.stop();
}

/// What the service warned of since the last call.
fn warned(unit: &Unit) -> Vec<String> {
    let events = unit.events().into_iter();
    events
        .filter_map(|event| match event {
            Event::Notice { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

/// The dispatch `args` as the service reads it.
fn args_of(args: Value) -> DispatchArgs {
    serde_json::from_value(args).unwrap()
}

#[test]
fn hooked_up_agents_are_listed_with_what_they_read_and_make() {
    let unit = rig(json!({})).unit();
    let service = &unit.service;
    let artist = "frame-artist".to_string();
    assert!(service.known_agents().contains(&artist));
    assert!(service.button_agents().contains(&artist));
    assert!(service.knows_agent(&artist));
    let maker = service.maker(&artist).unwrap();
    let named = |kind: &str, slot: &str| KindRef {
        kind: super::kinds::kind(kind),
        slot: Some(slot.to_string()),
    };
    assert_eq!(
        maker.consumes,
        vec![named("shot", "title"), named("character", "sheet")]
    );
    assert_eq!(maker.produces, vec![named("shot", "frame")]);
    // What it makes costs money to make, so its dispatch is asked about
    // where one that spends is.
    assert!(service.spends(&artist));
    assert!(!service.spends("nobody"));
    // Hookups that can't be read are none, and said.
    unit.rig.store.fail.set("load_hookups");
    assert_eq!(service.hooked_agents(), Vec::new());
    let said = warned(&unit).join("\n");
    assert!(
        said.contains("Could not read this project's hooked-up agents"),
        "{said}"
    );
    // And a folder with no project state has none.
    let bare = Rig::new(Vec::new()).without_state().unit();
    assert_eq!(bare.service.hooked_agents(), Vec::new());
}

#[test]
fn what_cant_be_read_refuses_the_dispatch_in_words() {
    let args = args_of(dispatch("frame-artist", "shot/opening"));
    let unit = rig(json!({})).unit();
    unit.rig.store.fail.set("load_kinds");
    let said = unit.service.hooked_problem(&frame_artist(), &args).unwrap();
    assert!(
        said.starts_with("PolyWright couldn't read this project's kinds"),
        "{said}"
    );
    // The models Leviath can reach, unread: no block can be rendered.
    let rig = rig(json!({}));
    let offline = BackendError::Transport("offline".to_string());
    rig.backend.inner.on_models(Err(offline));
    let unit = rig.unit();
    let _ = unit.service.snapshot();
    let said = unit.service.hooked_problem(&frame_artist(), &args).unwrap();
    assert!(
        said.starts_with("Could not read which models the task runner can use"),
        "{said}"
    );
    let id = polywright_core::ConversationId::generate();
    let begun = unit.service.begin_hooked(
        (&id, "c"),
        args,
        crate::tasks::After::Report,
        &frame_artist(),
    );
    assert_eq!(begun.err(), Some(said));
}

#[test]
fn a_task_is_handed_what_the_project_holds_when_it_starts_or_is_refused_then() {
    let unit = rig(json!({})).unit();
    let service = &unit.service;
    let hookup = frame_artist();
    let graph = service.hooked_start(&hookup).unwrap().graph;
    let dir = unit.rig.project.root.clone();
    let args = args_of(dispatch("frame-artist", "shot/opening"));
    // The items its files come from are what it makes comes from.
    let handed = service.hand_hooked(&hookup, &args, (&graph, &dir));
    let plan = handed.unwrap().plan.unwrap();
    assert_eq!(plan.from, vec![key("character/mira")]);
    assert_eq!(
        (plan.target, plan.slot, plan.makes),
        (
            Some(key("shot/opening")),
            Some("frame".to_string()),
            vec!["image/*".to_string()]
        )
    );
    // A hookup the kinds no longer fit, by the time the task starts.
    let mut unsound = hookup.clone();
    unsound
        .inputs
        .insert("context".to_string(), "shot.synopsis".parse().unwrap());
    let said = service.hand_hooked(&unsound, &args, (&graph, &dir));
    let said = said.err().unwrap();
    assert!(
        said.starts_with("The agent \"frame-artist\" can't start:\n- `shot` has no piece"),
        "{said}"
    );
    // And a required input nothing fills by then.
    let mut wordless = dispatch("frame-artist", "shot/opening");
    wordless["task"] = json!("  ");
    let said = service.hand_hooked(&hookup, &args_of(wordless), (&graph, &dir));
    assert_eq!(
        said.err().unwrap(),
        "The agent \"frame-artist\" can't start on shot/opening:\n- the required input `task` \
         has no value for this run, and no piece of shot/opening is wired to it"
    );
}

/// The sound kind of [`composing`] with a `cover` picture beside its audio.
fn sound_with_cover() -> KindDef {
    let text = format!(
        "{}\n[[parts]]\nname = \"cover\"\naccepts = [\"image/*\"]\n",
        timed_sound_of(2)
    );
    toml::from_str(&text).unwrap()
}

#[test]
fn a_file_its_input_does_not_take_is_left_out_and_said() {
    // The plate takes a PNG alone, and the theme's cover is a JPEG.
    let rig = composing();
    let mut graph = sound_maker();
    graph["inputs"][2]["type"]["accepts"] = json!(["image/png"]);
    rig.backend
        .inner
        .seed_blueprint("sound-maker", &manifest_of(&graph));
    rig.store.inner.save_kind(&sound_with_cover()).unwrap();
    let root = rig.project.root.clone();
    std::fs::write(root.join("art/cover.jpg"), b"jpeg").unwrap();
    let mut theme = item("sound/theme");
    theme
        .parts
        .push(part("cover", "art/cover.jpg", "image/jpeg", b"jpeg"));
    rig.store.inner.save_item(&theme).unwrap();
    let mut hookup = composer();
    hookup
        .inputs
        .insert("plate".to_string(), "sound.cover".parse().unwrap());
    let unit = rig.unit();
    let service = &unit.service;
    let graph = service.hooked_start(&hookup).unwrap().graph;
    let args = args_of(json!({
        "specialist": "composer", "title": "Compose", "task": "A theme", "target": "sound/theme",
    }));
    let handed = service
        .hand_hooked(&hookup, &args, (&graph, &root))
        .unwrap();
    assert_eq!(handed.attachments, Vec::new());
    assert_eq!(
        warned(&unit),
        vec![
            "\"composer\" was not handed every file of sound/theme: art/cover.jpg (it is \
             image/jpeg, and the input takes image/png)."
                .to_string()
        ]
    );
}

#[test]
fn an_agent_whose_hookup_lands_nothing_only_answers() {
    let rig = composing();
    let mut graph = sound_maker();
    graph["stages"][0]["output"]["artifacts"][0]["required"] = json!(false);
    rig.backend
        .inner
        .seed_blueprint("sound-maker", &manifest_of(&graph));
    let mut hookup = composer();
    hookup.outputs.clear();
    rig.store.inner.save_hookup(&hookup).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    let record = super::following::record(&h, &task);
    let plan = record.landing.unwrap().items.unwrap();
    assert_eq!((plan.slot, plan.makes), (None, Vec::new()));
    finish(&h, &task, "run-s", "Listened: it loops cleanly.");
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded);
    h.stop();
}

#[test]
fn a_block_s_copy_polywright_wrote_follows_the_machine_without_a_question() {
    let again = dispatch("frame-artist", "shot/opening");
    let rig = rig_with(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, again.clone())]),
        reply("Started."),
        calls(vec![call("e", DISPATCH_SPECIALIST, again)]),
        reply("Started again."),
    ]);
    rig.backend.inner.keep_blueprints();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the opening's frame");
    let first = h.task_started();
    let before = h.rig.backend.started_task(&first).blueprint.unwrap();
    h.turn_finished();
    // A second picture maker is connected: the block renders with both,
    // so the copy PolyWright installed is out of date. Nothing of the
    // user's is in it, and the next run brings it up to date unasked.
    let mut second = image_maker();
    second.provider = "google".to_string();
    second.model = "imagen-5".to_string();
    let models = vec![muse(), image_maker(), second];
    h.rig.backend.inner.on_models(Ok(models.clone()));
    h.rig.backend.inner.on_models(Ok(models));
    h.say(&conversation, "And once more");
    let started = h.rig.backend.wait_started(2);
    let after = started[1].blueprint.clone().unwrap();
    assert_eq!(after.name, IMAGE_BLOCK);
    assert_ne!(after.digest, before.digest);
    let installed = h.rig.backend.inner.installed_blueprints();
    let block = installed.iter().find(|b| b.name == IMAGE_BLOCK).unwrap();
    assert_eq!(after.digest, block.digest);
    let updates = h.rig.backend.calls().into_iter();
    let updates = updates.filter(|call| matches!(call, FakeBackendCall::UpdateBlueprint { .. }));
    assert_eq!(updates.count(), 1);
    h.stop();
}

/// A request as a dispatch leaves it for [`crate::service::Service::name_hooked`]:
/// `graph`, marked as the picture block's run on `target`.
fn marked(mut graph: Value, target: &str) -> TaskRequest {
    graph[HOOKED_KEY] = json!({
        "name": IMAGE_BLOCK, "digest": null, "target": target, "slot": null,
    });
    TaskRequest {
        task: TaskId("task_params".to_string()),
        specialist: "composer".to_string(),
        title: "Compose".to_string(),
        instructions: "A theme".to_string(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        workdir: std::path::PathBuf::from("."),
        graph,
        context: Vec::new(),
        attachments: Vec::new(),
        metadata: Default::default(),
        unattended: true,
        run_without_asking: false,
        allow: Vec::new(),
        blueprint: None,
        inputs: Vec::new(),
    }
}

#[test]
fn a_block_s_run_whose_piece_says_a_length_is_sent_its_graph_with_the_length_in_it() {
    // A block that makes a sound, as one will: a stage that routes audio,
    // on a model that takes a duration. The theme's audio asks 2 seconds.
    let rig = composing();
    rig.backend
        .take_parameters(&[("lyria-3-clip-preview", &["duration"])]);
    let unit = rig.unit();
    let block = json!({
        "entry": "make",
        "inputs": [task_input()],
        "stages": [
            {"name": "make", "tools": [],
             "model": {"models": [{"model": "lyria-3-clip-preview"}]},
             "output_routing": {"audio/*": "made"}},
        ],
    });
    let task = TaskId("task_params".to_string());
    let sent = unit
        .service
        .name_hooked(&task, marked(block.clone(), "sound/theme"));
    // Its graph goes with the run, the length written into the stage that
    // makes the sound: no start by name can carry a model parameter.
    assert_eq!(sent.blueprint, None);
    assert_eq!(
        sent.graph["stages"][0]["model"]["params"],
        json!({"extra": {"duration": 2.0}})
    );
    assert_eq!(sent.graph.get(HOOKED_KEY), None);
    // A piece that says no length changes nothing: that run is named, as
    // every other is, here from the picture block as this machine renders
    // it.
    let named = unit
        .service
        .name_hooked(&task, marked(block, "shot/opening"));
    assert_eq!(named.graph["entry"], json!("prepare"));
    assert_eq!(named.graph["stages"][1].get("params"), None);
}

#[test]
fn a_part_that_also_kept_a_file_that_holds_is_no_shortfall() {
    let unit = composing().unit();
    let landing = polywright_core::task::TaskLanding {
        hookup: Some(polywright_core::hookup::HookedRun {
            agent: "composer".to_string(),
            blueprint: "sound-maker".to_string(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut record = TaskRecord {
        id: TaskId("task_held".to_string()),
        conversation: None,
        specialist: "composer".to_string(),
        title: "Compose".to_string(),
        instructions: "A theme".to_string(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::from("."),
        branch: None,
        base: None,
        created_at: polywright_core::clock::Timestamp::now(),
        status: TaskStatus::Succeeded,
        run_id: Some("run-s".to_string()),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: Some(landing),
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    };
    let theme = key("sound/theme");
    let finding = crate::mend::Finding {
        item: theme.clone(),
        slot: "audio".to_string(),
        errors: Vec::new(),
        file: Some("audio".to_string()),
        sha256: None,
    };
    let checked = crate::mend::Checked {
        findings: vec![finding],
        sound: vec![(theme, "audio".to_string())],
    };
    assert_eq!(unit.service.shortfall(&mut record, &checked), None);
    assert_eq!(record.landing.unwrap().hookup.unwrap().continued, 0);
}
