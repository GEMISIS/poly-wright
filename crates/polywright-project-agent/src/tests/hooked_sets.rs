//! Set blocks end to end on the scripted backend: an agent hooked up to
//! the frames, the pieces or a long block has its job planned in code,
//! sent as records, handed out by its run a worker an item, and what each
//! worker made read back from that worker's own run by the item's id and
//! put together by the landing any agent's job goes through: the frames
//! laid out as the sheet, the tiles packed in order, the segments joined
//! in order. An item no worker made is said, and the old frame kept.

use image::Rgba;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_backend::{
    BackendError, ChildOutputs, InputValue, RunArtifact, RunFile, RunOutputs, RunStanding,
    TaskEvent, TaskRequest,
};
use polywright_context::testing::Seed;
use polywright_core::capability::limits::{Limits, note_take};
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::MessageContent;
use polywright_core::decision::AutonomyLevel;
use polywright_core::hookup::Hookup;
use polywright_core::item::ItemRecord;
use polywright_core::kind::animation::files::{self, Animation};
use polywright_core::kind::{KindCatalog, KindDef};
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::{Event, TaskId};
use serde_json::{Value, json};

use super::animation::{animated_kinds, drawn, knight_sheet};
use super::designer::{record, running_in};
use super::kinds::*;
use super::media_lands::{ended, lyria, passed, timed_sound_of};
use super::support::*;
use super::wrong_files::wav;
use crate::pieces::tests::{SHEET, hop_kinds, named_set, sheet_kind};
use polywright_testkit::wait_until;

const FRAMES: &str = "polywright-make-frames";
const SPRITE: &str = "polywright-make-sprite";
const RUN: &str = "make-frames-1793005905-57702a5df581";

/// The providers of the models, connected, in the user's order.
fn connected() -> (Vec<ProviderInfo>, Vec<String>) {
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

/// The agent `id`, hooked up to `blueprint` for `kind` items, its file
/// landing as `output` on `piece`.
fn hooked(id: &str, blueprint: &str, kind: &str, (output, piece): (&str, &str)) -> Hookup {
    let text = format!(
        "schema = 2\nid = \"{id}\"\nname = \"{id}\"\nblueprint = \"{blueprint}\"\nfor = \
         \"{kind}\"\n\n[with]\ninstructions = \"Crisp pixel art.\"\n\n[outputs]\n{output} = \
         \"{kind}.{piece}\"\n"
    );
    toml::from_str(&text).unwrap()
}

/// The hero animator: the frames block, hooked up to a hero's sprite.
fn animator() -> Hookup {
    hooked("hero-animator", FRAMES, "hero", ("key_pose", "sprite"))
}

/// A rig whose Project Agent dispatches `agent` on `target` with `extra`
/// arguments, autonomously, on `kinds` with `models` connected, `agent`
/// saved, and a real lander.
fn rig_for(
    (agent, target): (&Hookup, &str),
    extra: Value,
    (kinds, models): (Vec<KindDef>, Vec<ModelInfo>),
    settings: UserSettings,
) -> Rig {
    let mut args = json!({
        "specialist": agent.id,
        "title": "Make it",
        "task": "Make it in the project's style",
        "target": target,
    });
    let extra = extra.as_object().cloned().unwrap_or_default();
    args.as_object_mut().unwrap().extend(extra);
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..settings
    })
    .with_lander();
    for kind in kinds {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.store.inner.save_hookup(agent).unwrap();
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok(connected()));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    rig
}

/// A rig dispatching the hero animator on the knight with `extra`.
fn animating(extra: Value) -> Rig {
    let models = vec![muse(), brush()];
    let setup = (animated_kinds(), models);
    rig_for(
        (&animator(), "hero/knight"),
        extra,
        setup,
        UserSettings::default(),
    )
}

/// Start `rig` and ask for the work.
fn asked(rig: Rig) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make it");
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

/// The typed input `name` of `request`.
fn input(request: &TaskRequest, name: &str) -> Option<InputValue> {
    let mut inputs = request.inputs.iter();
    let found = inputs.find(|input| input.name == name);
    found.map(|input| input.value.clone())
}

/// The records of the list input `name` of `request`.
fn records(request: &TaskRequest, name: &str) -> Vec<InputValue> {
    match input(request, name) {
        Some(InputValue::List(records)) => records,
        other => panic!("{name} is {other:?}"),
    }
}

/// The field `name` of `record`.
fn field(record: &InputValue, name: &str) -> Option<InputValue> {
    match record {
        InputValue::Record(fields) => fields.get(name).cloned(),
        other => panic!("{other:?} is no record"),
    }
}

/// The text of `value`.
fn text(value: Option<InputValue>) -> String {
    match value {
        Some(InputValue::Text(text)) => text,
        other => panic!("{other:?} is no text"),
    }
}

/// What the run `run` handed back itself: `files`, each `(name, path)`.
fn handed(run: &str, files: &[(&str, &str)]) -> RunOutputs {
    RunOutputs {
        run_id: run.to_string(),
        standing: RunStanding::Done,
        answer: None,
        artifacts: files
            .iter()
            .map(|(name, path)| RunArtifact {
                name: name.to_string(),
                mime_type: "image/png".to_string(),
                path: path.to_string(),
                sha256: None,
                size: None,
            })
            .collect(),
        segment: 1,
        segment_artifacts: files.iter().map(|(name, ..)| name.to_string()).collect(),
    }
}

/// The run below the task's that `blueprint`'s worker ran for `item`,
/// handing back `artifact` when it `made` one, ending as `standing`.
fn worker(
    (blueprint, artifact): (&str, &str),
    item: &str,
    made: bool,
    standing: RunStanding,
) -> ChildOutputs {
    let artifacts = made.then(|| RunArtifact {
        name: artifact.to_string(),
        mime_type: "application/octet-stream".to_string(),
        path: format!("{item}.bin"),
        sha256: None,
        size: None,
    });
    ChildOutputs {
        parent_id: "a-state-run".to_string(),
        work_item: Some(item.to_string()),
        blueprint: blueprint.to_string(),
        outputs: RunOutputs {
            run_id: format!("worker-{item}"),
            standing,
            answer: None,
            artifacts: artifacts.into_iter().collect(),
            segment: 1,
            segment_artifacts: Vec::new(),
        },
    }
}

/// A sprite worker that drew `item`.
fn frame(item: &str) -> ChildOutputs {
    worker((SPRITE, "image"), item, true, RunStanding::Done)
}

/// The worker that ran the state `name`: a stage of the frames block,
/// which hands nothing back of its own.
fn state(name: &str) -> ChildOutputs {
    ChildOutputs {
        parent_id: RUN.to_string(),
        ..worker((FRAMES, "image"), name, false, RunStanding::Done)
    }
}

/// The run `run` of `task` ends well, answering `summary`.
fn finish(h: &Harness, task: &TaskId, run: &str, summary: &str) {
    running_in(h, task, run, "report");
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

/// Wait until `task` has landed.
fn landed(h: &mut Harness, task: &TaskId) {
    let task = task.clone();
    h.until("the task lands", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
                if record.id == task && record.disposition == TaskDisposition::Landed)
        })
    });
}

/// The item `key` as the project has it.
fn saved(h: &Harness, key: &str) -> ItemRecord {
    let item = h.rig.store.inner.load_item(&super::kinds::key(key));
    item.unwrap().unwrap()
}

/// The knight's sprite as the project at `root` has it.
fn sprite_of(root: &std::path::Path, knight: &ItemRecord) -> Animation {
    let catalog = KindCatalog::with_project(animated_kinds()).0;
    let spec = catalog.slot("hero", "sprite").unwrap().animation().unwrap();
    files::read(root, knight, "sprite", &spec)
}

/// Each state's name and frame count.
fn counts(animation: &Animation) -> Vec<(String, usize)> {
    let states = animation.states.iter();
    states.map(|s| (s.name.clone(), s.frames.len())).collect()
}

/// The notes of `record`'s result.
fn notes(record: &TaskRecord) -> Vec<String> {
    record.result.clone().unwrap_or_default().notes
}

/// Whether one of `notes` is `note`.
fn said(notes: &[String], note: &str) -> bool {
    notes.iter().any(|said| said == note)
}

#[test]
fn a_sprite_sheet_is_drawn_a_worker_a_frame_and_laid_out_from_what_each_worker_made() {
    let rig = animating(json!({}));
    rig.store.inner.save_item(&item("hero/knight")).unwrap();
    rig.backend.inner.keep_blueprints();
    let mut h = asked(rig);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    let named = request.blueprint.clone().unwrap();
    assert_eq!(named.name, FRAMES);
    // The sprite block its workers run is installed beside it, and the
    // copy PolyWright wrote is recorded as its own.
    let installed = h.rig.backend.inner.installed_blueprints();
    assert!(installed.iter().any(|b| b.name == SPRITE));
    let settings = h.rig.settings.inner.load().unwrap();
    assert!(settings.installed_agents.contains_key(SPRITE));
    // The job planned in code, a record a frame, each with where its
    // picture is saved for the next; no key pose kept, so one is drawn.
    let frames = records(&request, "frames");
    let ids: Vec<String> = frames.iter().map(|f| text(field(f, "id"))).collect();
    assert_eq!(ids, ["idle-1", "idle-2", "walk-1", "walk-2", "walk-3"]);
    assert_eq!(
        frames[0],
        InputValue::record(&[
            ("id", InputValue::text("idle-1")),
            ("state", InputValue::text("idle")),
            ("frame", InputValue::Int(1)),
            ("save_as", InputValue::text(".pw-sets/idle-1.png")),
            (
                "pose",
                InputValue::text("standing at rest, weight centered")
            ),
        ])
    );
    assert_eq!(input(&request, "key_pose"), None);
    let animation = text(input(&request, "animation"));
    assert!(
        animation.contains("State walk: frames 1-3 of 3."),
        "{animation}"
    );
    assert!(animation.contains(".pw-sets/walk-3.png"), "{animation}");
    assert!(!animation.contains(".pw-animation"), "{animation}");
    let kept = record(&h, &task);
    let hooked = kept.landing.as_ref().unwrap().hookup.clone().unwrap();
    assert_eq!(hooked.items, ids);
    // Its workers wrote their pictures into the shared folder too.
    std::fs::write(kept.workdir.join("idle-1.bin"), drawn(64)).unwrap();
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(RUN, &[("key_pose", "key.png")])));
    let mut children = vec![state("idle"), state("walk")];
    children.extend(ids.iter().map(|id| frame(id)));
    fake.on_child_outputs(Ok(children));
    for _ in 0..6 {
        fake.on_run_file(Ok(drawn(64)));
    }
    finish(&h, &task, RUN, &passed("Drew the knight."));
    let ended = ended(&mut h, &task);
    assert_eq!(ended.status, TaskStatus::Succeeded, "{:?}", notes(&ended));
    landed(&mut h, &task);
    let root = h.rig.project.root.clone();
    let knight = saved(&h, "hero/knight");
    let sprite = sprite_of(&root, &knight);
    assert!(sprite.key.is_some());
    assert_eq!(
        counts(&sprite),
        [("idle".to_string(), 2), ("walk".to_string(), 3)]
    );
    assert_eq!(sprite.states[0].frames[0].dimensions(), (4, 4));
    // Nothing the run or its workers left in the shared folder lands.
    for stray in ["idle-1.bin", ".pw-sets", ".pw-animation"] {
        assert!(!root.join(stray).exists(), "{stray}");
    }
    // The key pose came from the run's own artifact, and each frame from
    // its worker's run, by name.
    let calls = h.rig.backend.calls();
    assert!(calls.contains(&FakeBackendCall::ChildOutputs(RUN.to_string())));
    let fetched = |run: &str, name: &str| {
        let file = RunFile::Artifact(name.to_string());
        calls.contains(&FakeBackendCall::RunFile {
            run_id: run.to_string(),
            file,
        })
    };
    assert!(fetched(RUN, "key_pose"));
    for id in &ids {
        assert!(fetched(&format!("worker-{id}"), "image"), "{id}");
    }
    h.stop();
}

#[test]
fn a_frame_whose_worker_failed_keeps_the_frame_the_part_had_and_is_said() {
    let rig = animating(json!({}));
    let (knight, _) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(RUN, &[("key_pose", "key.png")])));
    let refused = RunStanding::Failed(Some("the model refused".to_string()));
    fake.on_child_outputs(Ok(vec![
        frame("idle-1"),
        frame("idle-2"),
        frame("walk-1"),
        worker((SPRITE, "image"), "walk-2", false, refused),
        frame("walk-3"),
    ]));
    // The key pose, idle 1; idle 2 can't be fetched; walk 1 and 3.
    fake.on_run_file(Ok(drawn(64)));
    fake.on_run_file(Ok(drawn(64)));
    fake.on_run_file(Err(BackendError::Transport("connection reset".into())));
    fake.on_run_file(Ok(drawn(64)));
    fake.on_run_file(Ok(drawn(64)));
    finish(&h, &task, RUN, &passed("Drew the knight."));
    let ended = ended(&mut h, &task);
    assert_eq!(ended.status, TaskStatus::Succeeded, "{:?}", notes(&ended));
    let notes = notes(&ended);
    for note in [
        "walk frame 2's worker handed back no image: it failed (the model refused).",
        "walk frame 2 wasn't drawn, so it keeps the frame it had.",
        "PolyWright couldn't fetch the image idle frame 2's worker made: could not reach the \
         backend: connection reset",
        "idle frame 2 wasn't drawn, so it keeps the frame it had.",
    ] {
        assert!(said(&notes, note), "{note}\n{notes:#?}");
    }
    landed(&mut h, &task);
    let root = h.rig.project.root.clone();
    let sprite = sprite_of(&root, &saved(&h, "hero/knight"));
    assert_eq!(
        counts(&sprite),
        [("idle".to_string(), 2), ("walk".to_string(), 3)]
    );
    let blue = Rgba([0, 0, 255, 255]);
    assert_eq!(*sprite.states[1].frames[1].get_pixel(1, 1), blue);
    assert_eq!(*sprite.states[0].frames[1].get_pixel(1, 1), blue);
    assert_ne!(*sprite.states[1].frames[0].get_pixel(1, 1), blue);
    h.stop();
}

#[test]
fn a_frame_the_split_skipped_keeps_the_frame_it_had_and_is_said() {
    let rig = animating(json!({}));
    let (knight, _) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(RUN, &[("key_pose", "key.png")])));
    // No worker ran walk 2, one ran a frame nobody asked for, and the key
    // pose the run drew can't be fetched.
    let ran = ["idle-1", "idle-2", "walk-1", "walk-3", "jump-1"];
    fake.on_child_outputs(Ok(ran.iter().map(|id| frame(id)).collect()));
    fake.on_run_file(Err(BackendError::NotFound("key_pose".into())));
    for _ in 0..4 {
        fake.on_run_file(Ok(drawn(64)));
    }
    finish(&h, &task, RUN, &passed("Drew the knight."));
    let ended = ended(&mut h, &task);
    assert_eq!(ended.status, TaskStatus::Succeeded, "{:?}", notes(&ended));
    let notes = notes(&ended);
    for note in [
        "PolyWright couldn't fetch the key pose the run drew: not found: key_pose",
        "The key pose wasn't drawn, so the part keeps the one it had.",
        "walk frame 2 was never handed to a worker, so nothing was made of it.",
        "walk frame 2 wasn't drawn, so it keeps the frame it had.",
        "A worker made jump-1, which wasn't asked for, so it was left out.",
    ] {
        assert!(said(&notes, note), "{note}\n{notes:#?}");
    }
    landed(&mut h, &task);
    let root = h.rig.project.root.clone();
    let sprite = sprite_of(&root, &saved(&h, "hero/knight"));
    let blue = Rgba([0, 0, 255, 255]);
    assert_eq!(*sprite.key.as_ref().unwrap().get_pixel(1, 1), blue);
    assert_eq!(*sprite.states[1].frames[1].get_pixel(1, 1), blue);
    h.stop();
}

#[test]
fn a_sheet_short_of_its_frames_has_the_same_run_go_on_to_draw_them() {
    let rig = animating(json!({}));
    rig.store.inner.save_item(&item("hero/knight")).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(RUN, &[("key_pose", "key.png")])));
    // No worker ran idle 2, and the part had none: its idle is short.
    // Its second round hands the frame out. (The fake answers each round
    // in turn, so both are queued now.)
    let ran = ["idle-1", "walk-1", "walk-2", "walk-3"];
    fake.on_child_outputs(Ok(ran.iter().map(|id| frame(id)).collect()));
    let all = ["idle-1", "idle-2", "walk-1", "walk-2", "walk-3"];
    fake.on_child_outputs(Ok(all.iter().map(|id| frame(id)).collect()));
    for _ in 0..11 {
        fake.on_run_file(Ok(drawn(64)));
    }
    finish(&h, &task, RUN, &passed("Drew the knight."));
    wait_until("the run to be continued", &mut || {
        let calls = h.rig.backend.calls();
        calls
            .iter()
            .any(|call| matches!(call, FakeBackendCall::Continue { .. }))
    });
    let told = h
        .rig
        .backend
        .calls()
        .into_iter()
        .find_map(|call| match call {
            FakeBackendCall::Continue { text, .. } => Some(text),
            _ => None,
        });
    let told = told.unwrap();
    assert!(
        told.contains("hero/knight's sprite came back lacking"),
        "{told}"
    );
    // The same task runs again; the folder its workers drew from stays
    // for the run that goes on.
    wait_until("the task to run again", &mut || {
        let again = record(&h, &task);
        let hooked = again.landing.as_ref().and_then(|l| l.hookup.clone());
        !again.status.is_terminal() && hooked.is_some_and(|hooked| hooked.continued == 1)
    });
    let workdir = record(&h, &task).workdir;
    std::fs::create_dir_all(workdir.join(".pw-sets")).unwrap();
    // Its second round hands the frame out; everything lands.
    finish(&h, &task, RUN, &passed("Drew idle frame 2."));
    let ended = ended(&mut h, &task);
    assert_eq!(ended.status, TaskStatus::Succeeded, "{:?}", notes(&ended));
    landed(&mut h, &task);
    let root = h.rig.project.root.clone();
    let sprite = sprite_of(&root, &saved(&h, "hero/knight"));
    assert_eq!(
        counts(&sprite),
        [("idle".to_string(), 2), ("walk".to_string(), 3)]
    );
    assert!(!root.join(".pw-sets").exists());
    h.stop();
}

#[test]
fn a_change_redraws_each_frame_from_the_one_the_part_has_by_path() {
    let rig = animating(json!({"animation": {"change": true}}));
    let (knight, _) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    // A Leviath that keeps no blueprints can't be made sure of the
    // sprite block, which is said.
    let mut h = asked(rig);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    // The key pose is redrawn first, from the one the part has; each frame
    // from its own. What PolyWright staged is where the workers draw from.
    assert_eq!(
        input(&request, "key_from"),
        Some(InputValue::Path(".pw-sets/old/key.png".to_string()))
    );
    assert_eq!(input(&request, "key_pose"), None);
    let frames = records(&request, "frames");
    assert_eq!(frames.len(), 5);
    assert_eq!(
        text(field(&frames[3], "redraw_from")),
        ".pw-sets/old/walk-2.png"
    );
    assert_eq!(field(&frames[3], "pose"), None);
    let workdir = record(&h, &task).workdir;
    assert!(workdir.join(".pw-sets/old/walk-2.png").is_file());
    assert!(!workdir.join(".pw-animation").exists());
    h.until("the warning", &|seen: &[Event]| {
        seen.iter().any(|event| {
            matches!(event, Event::Notice { text, .. } if text.starts_with(
                "The make-frames block hands its work to polywright-make-sprite, which \
                 PolyWright couldn't make sure is installed in Leviath, so its workers may not \
                 start: Leviath (lev) is too old"))
        })
    });
    // The workers' runs can't be read: said, and nothing is drawn.
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(RUN, &[])));
    fake.on_child_outputs(Err(BackendError::Transport("gone".into())));
    finish(&h, &task, RUN, &passed("Changed the knight."));
    let ended = ended(&mut h, &task);
    assert!(
        said(
            &notes(&ended),
            "PolyWright couldn't read what the run's workers handed back: could not reach the \
             backend: gone"
        ),
        "{:?}",
        notes(&ended)
    );
    h.stop();
}

#[test]
fn a_frame_redrawn_alone_keeps_the_key_pose_and_follows_the_frame_before_it() {
    let rig = animating(json!({"animation": {"state": "walk", "frame": 2}}));
    let (knight, _) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(
        input(&request, "key_pose"),
        Some(InputValue::Path(".pw-sets/key.png".to_string()))
    );
    let frames = records(&request, "frames");
    assert_eq!(frames.len(), 1);
    assert_eq!(text(field(&frames[0], "id")), "walk-2");
    assert_eq!(text(field(&frames[0], "before")), ".pw-sets/previous.png");
    // Only that frame is drawn; the key pose and every other frame stay.
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(RUN, &[])));
    fake.on_child_outputs(Ok(vec![frame("walk-2")]));
    fake.on_run_file(Ok(drawn(64)));
    finish(&h, &task, RUN, &passed("Drew walk frame 2."));
    let ended = ended(&mut h, &task);
    assert_eq!(ended.status, TaskStatus::Succeeded, "{:?}", notes(&ended));
    landed(&mut h, &task);
    let root = h.rig.project.root.clone();
    let sprite = sprite_of(&root, &saved(&h, "hero/knight"));
    let blue = Rgba([0, 0, 255, 255]);
    assert_eq!(*sprite.key.as_ref().unwrap().get_pixel(1, 1), blue);
    assert_eq!(*sprite.states[1].frames[0].get_pixel(1, 1), blue);
    assert_ne!(sprite.states[1].frames[1], sprite.states[1].frames[0]);
    h.stop();
}

#[test]
fn a_set_block_asked_for_what_it_does_not_make_is_refused_before_it_starts() {
    // Nothing missing: the knight has every frame.
    let rig = animating(json!({"animation": {"missing": true}}));
    let (knight, _) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    assert_eq!(
        refused(rig),
        "\"hero-animator\" can't start on hero/knight: every state asked for already has all \
         its frames"
    );
    // A shot's frame is one picture, no animation and no set.
    for (blueprint, output, what) in [
        (FRAMES, "key_pose", "an animated sprite's frames"),
        (
            "polywright-make-pieces",
            "pieces",
            "a part of several still pictures",
        ),
    ] {
        let agent = hooked("frame-maker", blueprint, "shot", (output, "frame"));
        let setup = (story_kinds(), vec![muse(), brush()]);
        let rig = rig_for(
            (&agent, "shot/opening"),
            json!({}),
            setup,
            UserSettings::default(),
        );
        with_story(&rig);
        assert_eq!(
            refused(rig),
            format!(
                "\"frame-maker\" runs {blueprint}, which makes {what}, and shot/opening's \
                 `frame` is none: hook it up to a piece that is."
            )
        );
    }
}

/// A job that could be planned when it was dispatched may not be when its
/// task starts (the part was finished meanwhile): its task is refused
/// then, in the same words.
#[test]
fn a_set_job_that_can_no_longer_be_planned_as_its_task_starts_is_refused() {
    let rig = animating(json!({}));
    let (knight, _) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    let unit = rig.unit();
    let args = json!({
        "specialist": "hero-animator",
        "title": "Make it",
        "task": "Make what is missing",
        "target": "hero/knight",
        "animation": {"missing": true},
    });
    let args = serde_json::from_value(args).unwrap();
    let start = unit.service.hooked_start(&animator()).unwrap();
    let copy = tempfile::tempdir().unwrap();
    let handed = unit.service.hand_items(&args, &start.graph, copy.path());
    let said = match handed {
        Err(crate::spec_first::Unmade::Said(refused)) => refused.said,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        said,
        "\"hero-animator\" can't start on hero/knight: every state asked for already has all \
         its frames"
    );
}

/// The tile artist: the pieces block, hooked up to a tile set's sheet.
fn tile_artist() -> Hookup {
    hooked(
        "tile-artist",
        "polywright-make-pieces",
        "tileset",
        ("pieces", "sheet"),
    )
}

/// A tile set whose sheet is packed from 16 pixel tiles: the pond set's
/// kind, its sheet named apart from the tiles its items name, which a
/// hookup reads as a field of their own.
fn sheet_set() -> KindDef {
    let mut kind = sheet_kind(SHEET);
    kind.parts[0].name = "sheet".to_string();
    kind
}

/// A rig dispatching the tile artist on the pond tiles, with `models`.
fn tiling(models: Vec<ModelInfo>) -> Rig {
    tiling_with(models, json!({}))
}

/// [`tiling`], the dispatch carrying `extra`.
fn tiling_with(models: Vec<ModelInfo>, extra: Value) -> Rig {
    let mut kinds = hop_kinds();
    kinds[0] = sheet_set();
    let setup = (kinds, models);
    rig_for(
        (&tile_artist(), "tileset/pond-tiles"),
        extra,
        setup,
        UserSettings::default(),
    )
}

/// A picture as a model draws one, `side` pixels a side: a square of
/// `color` on white, marked so no two are the same.
fn tinted(side: u32, color: [u8; 4]) -> Vec<u8> {
    let mut picture = image::load_from_memory(&drawn(side)).unwrap().to_rgba8();
    for pixel in picture.pixels_mut() {
        if pixel.0[..2] == [200, 30] {
            *pixel = Rgba(color);
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn a_tile_set_is_drawn_a_worker_a_tile_and_packed_in_the_spec_s_order() {
    let rig = tiling(vec![muse(), brush()]);
    // The water's spec gives its look.
    let mut set = named_set(&["grass-top", "dirt", "water"], None);
    set.fields["tiles"][2]["look"] = json!("still blue water");
    rig.store.inner.save_item(&set).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    let pieces = records(&request, "pieces");
    let ids: Vec<String> = pieces.iter().map(|p| text(field(p, "id"))).collect();
    assert_eq!(ids, ["piece-1", "piece-2", "piece-3"]);
    assert_eq!(text(field(&pieces[2], "called")), "piece 3 (water)");
    assert_eq!(text(field(&pieces[2], "shape")), "fill");
    assert_eq!(text(field(&pieces[2], "save_as")), ".pw-sets/3.png");
    assert_eq!(text(field(&pieces[2], "look")), "still blue water");
    assert_eq!(field(&pieces[0], "look"), None);
    assert!(text(field(&pieces[2], "alone")).starts_with("Draw exactly one picture"));
    let set = text(input(&request, "set"));
    assert!(set.contains("save it as .pw-sets/3.png"), "{set}");
    // The workers finish out of order; each tile is still its own cell.
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed("make-pieces-1", &[])));
    let tile = |id: &str| {
        worker(
            ("polywright-make-image", "image"),
            id,
            true,
            RunStanding::Done,
        )
    };
    // A run below it that is no worker of an item (one a worker spawned)
    // is no piece.
    let spawned = ChildOutputs {
        work_item: None,
        ..tile("spawned")
    };
    let children = vec![tile("piece-3"), spawned, tile("piece-1"), tile("piece-2")];
    fake.on_child_outputs(Ok(children));
    for color in [[220, 20, 20, 255], [20, 200, 20, 255], [20, 20, 220, 255]] {
        fake.on_run_file(Ok(tinted(48, color)));
    }
    finish(&h, &task, "make-pieces-1", &passed("Drew the tiles."));
    let ended = ended(&mut h, &task);
    assert_eq!(ended.status, TaskStatus::Succeeded, "{:?}", notes(&ended));
    landed(&mut h, &task);
    let root = h.rig.project.root.clone();
    let set = saved(&h, "tileset/pond-tiles");
    let sheet = image::open(root.join(set.parts[0].path.as_str()))
        .unwrap()
        .to_rgba8();
    assert_eq!(sheet.dimensions(), (48, 16));
    let at = |x: u32| sheet.get_pixel(x, 8).0;
    let (red, green, blue) = (at(8), at(24), at(40));
    assert!(red[0] > red[1] && red[0] > red[2], "{red:?}");
    assert!(green[1] > green[0] && green[1] > green[2], "{green:?}");
    assert!(blue[2] > blue[0] && blue[2] > blue[1], "{blue:?}");
    // In the order handed out, whatever order the workers ended in.
    let calls = h.rig.backend.calls();
    let fetched: Vec<String> = calls
        .iter()
        .filter_map(|call| match call {
            FakeBackendCall::RunFile { run_id, .. } => Some(run_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        fetched,
        ["worker-piece-1", "worker-piece-2", "worker-piece-3"]
    );
    assert!(!root.join(".pw-pieces").exists());
    h.stop();
}

#[test]
fn a_set_block_whose_workers_no_connected_model_can_draw_for_is_refused() {
    let rig = tiling(vec![muse()]);
    rig.store
        .inner
        .save_item(&named_set(&["grass-top", "dirt"], None))
        .unwrap();
    let said = refused(rig);
    assert!(
        said.starts_with(
            "No connected model makes image/* for illustration, which the make-image block's \
             draw stage needs."
        ),
        "{said}"
    );
    // A tile set whose spec names no tiles yet can't be planned, whatever
    // of it is asked for.
    let rig = tiling_with(vec![muse(), brush()], json!({"missing": true}));
    rig.store
        .inner
        .save_item(&item("tileset/pond-tiles"))
        .unwrap();
    let said = refused(rig);
    assert!(
        said.starts_with("\"tile-artist\" can't start on tileset/pond-tiles: "),
        "{said}"
    );
}

/// The composer: the long music block, hooked up to a sound's audio.
fn composer() -> Hookup {
    hooked(
        "composer",
        "polywright-make-long-music",
        "sound",
        ("joined", "audio"),
    )
}

/// Settings that know the music model was seen to make 30.8 s of 60.
fn seen_short() -> UserSettings {
    let mut limits = Limits::new();
    note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 30.8),
        Timestamp::now(),
    );
    UserSettings {
        limits,
        ..UserSettings::default()
    }
}

#[test]
fn music_longer_than_a_request_is_made_in_segments_and_joined_in_their_order() {
    let sound: KindDef = toml::from_str(&timed_sound_of(60)).unwrap();
    let setup = (vec![sound], vec![muse(), lyria()]);
    let rig = rig_for((&composer(), "sound/theme"), json!({}), setup, seen_short());
    rig.store.inner.save_item(&item("sound/theme")).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    // Two segments of the most one request was seen to make.
    let segment = |n: i64| {
        InputValue::record(&[
            ("id", InputValue::text(&format!("segment-{n}"))),
            ("n", InputValue::Int(n)),
            ("of", InputValue::Int(2)),
            ("seconds", InputValue::Int(30)),
        ])
    };
    assert_eq!(records(&request, "segments"), [segment(1), segment(2)]);
    // The second ends first; the first is the shorter of the two.
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed("make-long-1", &[])));
    let made = |id: &str| {
        worker(
            ("polywright-make-music", "audio"),
            id,
            true,
            RunStanding::Done,
        )
    };
    fake.on_child_outputs(Ok(vec![made("segment-2"), made("segment-1")]));
    fake.on_run_file(Ok(wav(20.0)));
    fake.on_run_file(Ok(wav(45.0)));
    finish(&h, &task, "make-long-1", &passed("Composed the theme."));
    let ended = ended(&mut h, &task);
    let notes = notes(&ended);
    assert_eq!(ended.status, TaskStatus::Succeeded, "{notes:?}");
    let joined = notes
        .iter()
        .find(|note| note.starts_with("Joined"))
        .unwrap();
    assert!(
        joined.starts_with(
            "Joined sound/theme's audio from 2 segments in order: 60.0 s, its seams at 19.9 s \
             (50 ms crossfade), cut by "
        ),
        "{joined}"
    );
    landed(&mut h, &task);
    let theme = saved(&h, "sound/theme");
    assert_eq!(theme.parts.len(), 1);
    let root = h.rig.project.root.clone();
    assert!(!root.join(".pw-joined").exists());
    assert!(!root.join(".pw-sets").exists());
    h.stop();
}

#[test]
fn a_sound_joined_from_segments_counts_as_made_by_an_agent_that_joins() {
    let sound: KindDef = toml::from_str(&timed_sound_of(60)).unwrap();
    let setup = (vec![sound], vec![muse(), lyria()]);
    let rig = rig_for((&composer(), "sound/theme"), json!({}), setup, seen_short());
    // An agent of another set block joins nothing.
    rig.store.inner.save_hookup(&animator()).unwrap();
    let unit = rig.unit();
    assert!(!unit.service.joins_for("hero-animator", "sprite"));
    assert!(unit.service.joined_by_any(&kind("sound"), "audio"));
    assert!(!unit.service.joined_by_any(&kind("sound"), "cover"));
    assert!(unit.service.joins_for("composer", "audio"));
}

/// A model that films clips.
fn filmer() -> ModelInfo {
    ModelInfo {
        provider: "acme".to_string(),
        model: "film-1".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: vec!["video/mp4".to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

#[test]
fn clips_that_can_t_be_joined_are_said_and_nothing_lands() {
    let beat: KindDef = toml::from_str(
        "id = \"beat\"\nname = \"Beat\"\n[[parts]]\nname = \"clip\"\naccepts = [\"video/*\"]\n\
         contract = \"video@1\"\nspec = { width = 64, height = 36, seconds = 8 }\n",
    )
    .unwrap();
    let agent = hooked(
        "filmer",
        "polywright-make-long-video",
        "beat",
        ("joined", "clip"),
    );
    let setup = (vec![beat], vec![muse(), filmer()]);
    let rig = rig_for(
        (&agent, "beat/one"),
        json!({}),
        setup,
        UserSettings::default(),
    );
    rig.store.inner.save_item(&item("beat/one")).unwrap();
    let mut h = asked(rig);
    let task = h.task_started();
    h.rig.backend.started_task(&task);
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed("make-long-1", &[])));
    let made = worker(
        ("polywright-make-video", "video"),
        "segment-1",
        true,
        RunStanding::Done,
    );
    fake.on_child_outputs(Ok(vec![made]));
    fake.on_run_file(Ok(b"not a clip at all".to_vec()));
    finish(&h, &task, "make-long-1", &passed("Filmed the beat."));
    let ended = ended(&mut h, &task);
    let notes = notes(&ended);
    assert!(
        notes
            .iter()
            .any(|note| note.starts_with("beat/one's clip wasn't joined from its segments: ")),
        "{notes:?}"
    );
    assert!(
        matches!(ended.status, TaskStatus::Failed { .. }),
        "{:?}",
        ended.status
    );
    h.stop();
}
