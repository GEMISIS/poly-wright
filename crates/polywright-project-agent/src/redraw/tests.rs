//! A state an animation's run left out lands without it, and is redrawn
//! once: the rest lands, the index lists what was drawn, and a redraw that
//! comes back empty leaves the state missing, never retried.

use polywright_backend::TaskEvent;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_context::testing::Seed;
use polywright_core::TaskId;
use polywright_core::conversation::MessageContent;
use polywright_core::creation::{CreationRecord, SLICE_PART};
use polywright_core::decision::AutonomyLevel;
use polywright_core::kind::KindDef;
use polywright_core::kind::animation::job::{AnimationAsk, Budget, STAGING};
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::task::{ItemPlan, TaskLanding, TaskResult, TaskStatus};
use serde_json::{Value, json};

use super::*;
use crate::tests::animation::{animator, drawn};
use crate::tests::designer::running_in;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// A fighter whose sprite idles, walks and attacks, two frames each on a
/// cheap budget.
const FIGHTER: &str = r#"
id = "fighter"
name = "Fighter"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
pixel_art = true
alpha = true
frame_size = "4x4"
states = [{ name = "idle", frames = 2 }, { name = "walk", frames = 2 }, { name = "attack", frames = 2 }]
[layout]
folder = "art/fighters"
file = "{id}/{slot}.{ext}"
"#;

/// The Project Agent dispatching the fighter's animator on the knight,
/// cheaply, started.
fn animating() -> (Harness, TaskId) {
    let args = json!({
        "specialist": "fighter-animator",
        "title": "Animate the knight",
        "task": "Animate the knight in plate armour",
        "target": "fighter/knight",
        "animation": {"budget": "cheap"},
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    })
    .with_lander();
    let fighter: KindDef = toml::from_str(FIGHTER).unwrap();
    rig.store.inner.save_kind(&fighter).unwrap();
    rig.store
        .inner
        .save_specialist(&animator("fighter"))
        .unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Animate the knight");
    let task = h.task_started();
    (h, task)
}

/// Stage `frames` in the workspace of the `at`th task started, as its run
/// drew them.
fn stage(h: &Harness, at: usize, frames: &[&str]) {
    let request = h.rig.backend.wait_started(at + 1)[at].clone();
    let dir = request.workdir.join(STAGING);
    std::fs::create_dir_all(&dir).unwrap();
    for name in frames {
        std::fs::write(dir.join(name), drawn(16)).unwrap();
    }
}

/// The run of `task` ends, saying it succeeded.
fn finish(h: &Harness, task: &TaskId, run: &str) {
    running_in(h, task, run, "report");
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: crate::tests::support::passed_report("Every state's worker reported."),
                ..TaskResult::default()
            }),
        },
    );
}

/// `task`'s card, once its end is over: what it said.
fn card(h: &mut Harness, task: &TaskId) -> (TaskStatus, String) {
    let task = task.clone();
    let content = h
        .message("the task's card", &|content| {
            matches!(content, MessageContent::TaskFinished { task: done, .. } if *done == task)
        })
        .content;
    match content {
        MessageContent::TaskFinished {
            status, summary, ..
        } => (status, summary),
        other => unreachable!("{other:?}"),
    }
}

/// The states the knight's sprite index lists in the project.
fn indexed(h: &Harness) -> Vec<String> {
    let path = h.rig.project.root.join("art/fighters/knight/sprite.json");
    let index: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let states = index["states"].as_array().unwrap().iter();
    states
        .map(|state| state["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The knight animated with attack left out: what its task said, and the
/// redraw it queued.
fn attack_left_out() -> (Harness, TaskId, String) {
    let (mut h, task) = animating();
    let drew = [
        "key.png",
        "idle-1.png",
        "idle-2.png",
        "walk-1.png",
        "walk-2.png",
    ];
    stage(&h, 0, &drew);
    finish(&h, &task, "run_1");
    // The redraw starts once what was drawn landed, before the card.
    let redraw = h.task_started();
    let (status, summary) = card(&mut h, &task);
    assert_eq!(status, TaskStatus::Succeeded, "{summary}");
    (h, redraw, summary)
}

#[test]
fn a_sprite_with_attack_left_out_lands_idle_and_walk_and_queues_one_attack_redraw() {
    let (mut h, redraw, summary) = attack_left_out();
    // What was drawn landed, and the task says plainly what is redrawn.
    assert!(
        summary.contains(
            "Kept as fighter/knight: 4 of the 6 frames planned, with the index. No frame of \
             attack came back, so the index leaves it out; it is being redrawn on its own, once."
        ),
        "{summary}"
    );
    assert_eq!(indexed(&h), ["idle", "walk"]);
    // Exactly one redraw, of attack alone, by the same agent on the same
    // item and part.
    let started = h.rig.backend.wait_started(2);
    assert_eq!(started.len(), 2);
    let request = &started[1];
    assert_eq!(request.task, redraw);
    assert_eq!(request.specialist, "fighter-animator");
    assert_eq!(request.title, "Redraw fighter/knight's attack");
    assert!(
        request.instructions.starts_with(&format!(
            "{REDRAW_LEAD} draw the attack state of fighter/knight's sprite again"
        )),
        "{}",
        request.instructions
    );
    let brief = request
        .context
        .iter()
        .find(|(name, _)| name == "animation")
        .map(|(_, text)| text.clone())
        .unwrap();
    assert!(brief.contains("State attack: frames 1-2 of 2."), "{brief}");
    assert!(!brief.contains("State idle"), "{brief}");
    let saved = h.rig.store.inner.load_tasks().unwrap();
    let job = saved
        .iter()
        .find(|record| record.id == redraw)
        .and_then(|record| record.landing.clone()?.items?.animation)
        .unwrap();
    assert_eq!(job.redraw.unwrap().then, Vec::<String>::new());
    // Its frames land beside the others.
    stage(&h, 1, &["attack-1.png", "attack-2.png"]);
    finish(&h, &redraw, "run_2");
    let (status, summary) = card(&mut h, &redraw);
    assert_eq!(status, TaskStatus::Succeeded, "{summary}");
    assert_eq!(indexed(&h), ["idle", "walk", "attack"]);
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 2);
    h.stop();
}

#[test]
fn a_redraw_that_comes_back_empty_leaves_attack_missing_and_is_never_retried() {
    let (mut h, redraw, _) = attack_left_out();
    finish(&h, &redraw, "run_2");
    let (status, _) = card(&mut h, &redraw);
    assert_eq!(
        status,
        TaskStatus::Failed {
            message: "No frame of attack came back on its one redraw either, so it stays \
                      missing from fighter/knight's sprite; the states drawn before keep what \
                      they have."
                .to_string()
        }
    );
    // Attack stays missing; idle and walk stay as they landed.
    assert_eq!(indexed(&h), ["idle", "walk"]);
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 2, "no second retry");
    h.stop();
}

/// The task `id` of the agent `agent`, which drew `job` on
/// `fighter/knight`, ended `status`.
fn ended(id: &str, agent: &str, job: AnimationJob, status: TaskStatus) -> TaskRecord {
    let mut task = crate::tests::records::task(1, status, &[]);
    task.id = TaskId(id.to_string());
    task.landing = Some(TaskLanding {
        items: Some(ItemPlan {
            agent: agent.to_string(),
            produces: Vec::new(),
            from: Vec::new(),
            target: Some(key("fighter/knight")),
            slot: Some("sprite".to_string()),
            count: None,
            prompt: format!("{REDRAW_LEAD} draw it again.\n\nAnimate the knight."),
            animation: Some(job),
            pieces: None,
            makes: Vec::new(),
        }),
        ..TaskLanding::default()
    });
    task
}

fn job(state: Option<&str>, redraw: Option<Redraw>) -> AnimationJob {
    let fighter: KindDef = toml::from_str(FIGHTER).unwrap();
    let spec = fighter.parts[0].animation().unwrap();
    let ask = AnimationAsk {
        state: state.map(str::to_owned),
        budget: Budget::Cheap,
        redraw,
        ..AnimationAsk::default()
    };
    AnimationJob::plan((&fighter.id, "sprite"), &spec, &ask, None).unwrap()
}

fn undrawn(states: &[&str]) -> Option<Undrawn> {
    Some(Undrawn {
        item: Some(key("fighter/knight")),
        states: states.iter().map(|state| (*state).to_owned()).collect(),
        short: Vec::new(),
    })
}

/// A unit setting up slice first, with `task` playing the slice's first
/// media piece.
fn setting_up(task: &str) -> Unit {
    let rig = Rig::new(Vec::new());
    let fighter: KindDef = toml::from_str(FIGHTER).unwrap();
    rig.store.inner.save_kind(&fighter).unwrap();
    let unit = rig.unit();
    let mut record = CreationRecord {
        slice_first: true,
        ..CreationRecord::default()
    };
    record.slice = Some(json!({"summary": "s", "media": [
        {"item": "fighter/knight", "slot": "sprite", "agent": "fighter-animator", "what": "x"}
    ]}));
    record.tasks.insert(piece(), TaskId(task.to_string()));
    unit.service.begin_record(record);
    unit
}

fn piece() -> String {
    format!("{SLICE_PART}media_0")
}

#[test]
fn a_slice_s_state_that_stays_missing_is_held_with_why_and_its_piece_is_done() {
    let redraw = Redraw {
        of: TaskId("task_0".to_string()),
        then: vec!["walk".to_string()],
    };
    // A redraw that comes back empty holds its state, and the next one
    // queued can't start here: no agent draws it any more.
    let unit = setting_up("task_r");
    let failed = TaskStatus::Failed {
        message: "none again".to_string(),
    };
    let mut task = ended("task_r", "gone", job(Some("attack"), Some(redraw)), failed);
    unit.service
        .redraw_left_out(&mut task, undrawn(&["attack"]));
    let record = unit.service.creation_record().unwrap();
    assert_eq!(record.slice_done[&held_key(&piece(), "attack")], NOT_AGAIN);
    let why = &record.slice_done[&held_key(&piece(), "walk")];
    assert!(
        why.starts_with("its redraw couldn't start: there is no agent"),
        "{why}"
    );
    let notes = task.result.unwrap().notes;
    assert!(
        notes[0].starts_with("The redraw of walk couldn't start"),
        "{notes:?}"
    );
    // The piece is done, though its redraw failed: it made its item.
    let mut redrawn = job(Some("attack"), None);
    redrawn.redraw = Some(Redraw {
        of: TaskId("task_0".to_string()),
        then: Vec::new(),
    });
    let failed = TaskStatus::Failed {
        message: "none again".to_string(),
    };
    unit.service
        .piece_ended(&piece(), &ended("task_r", "a", redrawn, failed));
    let record = unit.service.creation_record().unwrap();
    assert_eq!(record.slice_done[&piece()], crate::slice_build::DONE);
    // What it made says the sprite landed, and attack is held, with why.
    let mut knight = item("fighter/knight");
    knight.parts.push(part(
        "sprite",
        "art/fighters/knight/sprite.json",
        "application/json",
        b"{}",
    ));
    unit.service.store.save_item(&knight).unwrap();
    let made = unit.service.setup_made();
    let media: Vec<&String> = made
        .iter()
        .filter(|line| line.starts_with("Media"))
        .collect();
    assert_eq!(
        media,
        [
            "Media landed: fighter/knight sprite",
            "Media held: fighter/knight sprite's attack (no frame came back, even on its one \
             redraw); fighter/knight sprite's walk (its redraw couldn't start: there is no \
             agent \"gone\" any more)"
        ]
    );
}

#[test]
fn a_state_short_of_frames_is_redrawn_for_the_ones_it_lacks_keeping_those_it_has() {
    // Live run 6: the frog's idle came back with 2 of its 4 frames, and
    // the index listed 4, two blank. Now it lists 1 here, and the redraw
    // draws only the frame it lacks, from the one it has.
    let (mut h, task) = animating();
    let drew = [
        "key.png",
        "idle-1.png",
        "walk-1.png",
        "walk-2.png",
        "attack-1.png",
        "attack-2.png",
    ];
    stage(&h, 0, &drew);
    finish(&h, &task, "run_1");
    let redraw = h.task_started();
    let (status, summary) = card(&mut h, &task);
    assert_eq!(status, TaskStatus::Succeeded, "{summary}");
    assert!(
        summary.contains(
            "Only what came back is indexed: idle has 1 of 2 frames; the frames missing are \
             being drawn on their own, once."
        ),
        "{summary}"
    );
    assert_eq!(indexed(&h), ["idle", "walk", "attack"]);
    let request = h.rig.backend.wait_started(2)[1].clone();
    assert_eq!(request.task, redraw);
    let brief = request
        .context
        .iter()
        .find(|(name, _)| name == "animation")
        .map(|(_, text)| text.clone())
        .unwrap();
    assert!(brief.contains("State idle: frames 2 of 2."), "{brief}");
    assert!(brief.contains("Key pose: keep the one at"), "{brief}");
    // The frame before the one it lacks, and the key pose, are staged.
    let staged = request.workdir.join(STAGING);
    assert!(staged.join("previous.png").exists() && staged.join("key.png").exists());
    stage(&h, 1, &["idle-2.png"]);
    finish(&h, &redraw, "run_2");
    let (status, summary) = card(&mut h, &redraw);
    assert_eq!(status, TaskStatus::Succeeded, "{summary}");
    let path = h.rig.project.root.join("art/fighters/knight/sprite.json");
    let index: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(index["states"][0]["frames"].as_array().unwrap().len(), 2);
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 2, "no second redraw");
    h.stop();
}

#[test]
fn a_slice_s_state_its_redraw_leaves_short_is_held_with_how_many_it_has() {
    let unit = setting_up("task_r");
    let redraw = Redraw {
        of: TaskId("task_0".to_string()),
        then: Vec::new(),
    };
    let succeeded = TaskStatus::Succeeded;
    let mut task = ended("task_r", "a", job(Some("idle"), Some(redraw)), succeeded);
    let short = Some(Undrawn {
        item: Some(key("fighter/knight")),
        states: Vec::new(),
        short: vec![("idle".to_string(), "1 of 2 frames".to_string())],
    });
    unit.service.redraw_left_out(&mut task, short);
    let record = unit.service.creation_record().unwrap();
    assert_eq!(
        record.slice_done[&held_key(&piece(), "idle")],
        "it has 1 of 2 frames; the rest didn't come back, even on its one redraw"
    );
    // A first task that is stopped holds what it left short as well.
    let stopped = Redraw {
        of: TaskId("task_0".to_string()),
        then: vec!["walk".to_string()],
    };
    let cancelled = TaskStatus::Cancelled;
    let mut task = ended("task_r", "a", job(Some("idle"), Some(stopped)), cancelled);
    let short = Some(Undrawn {
        item: None,
        states: Vec::new(),
        short: vec![("attack".to_string(), "1 of 2 frames".to_string())],
    });
    unit.service.redraw_left_out(&mut task, short);
    let record = unit.service.creation_record().unwrap();
    assert_eq!(record.slice_done[&held_key(&piece(), "attack")], STOPPED);
    assert_eq!(record.slice_done[&held_key(&piece(), "walk")], STOPPED);
}

#[test]
fn a_piece_a_redraw_plays_now_is_over_only_when_the_redraw_is() {
    let unit = setting_up("task_r");
    let first = ended("task_0", "a", job(None, None), TaskStatus::Succeeded);
    unit.service.piece_ended(&piece(), &first);
    let record = unit.service.creation_record().unwrap();
    assert!(!record.slice_done.contains_key(&piece()));
}

#[test]
fn a_stopped_redraw_holds_its_state_and_those_after_it() {
    let unit = setting_up("task_r");
    let redraw = Redraw {
        of: TaskId("task_0".to_string()),
        then: vec!["walk".to_string()],
    };
    let mut task = ended(
        "task_r",
        "a",
        job(Some("attack"), Some(redraw)),
        TaskStatus::Cancelled,
    );
    unit.service
        .redraw_left_out(&mut task, undrawn(&["attack"]));
    let record = unit.service.creation_record().unwrap();
    for state in ["attack", "walk"] {
        assert_eq!(record.slice_done[&held_key(&piece(), state)], STOPPED);
    }
    // A first task that didn't succeed queues nothing, and one with no
    // animation, or nothing left out, has nothing to redraw.
    let unit = setting_up("task_0");
    let failed = TaskStatus::Failed {
        message: "its own check failed".to_string(),
    };
    let mut first = ended("task_0", "gone", job(None, None), failed);
    unit.service
        .redraw_left_out(&mut first, undrawn(&["attack"]));
    let mut first = ended("task_0", "gone", job(None, None), TaskStatus::Succeeded);
    unit.service.redraw_left_out(&mut first, None);
    unit.service.redraw_left_out(&mut first, undrawn(&[]));
    let record = unit.service.creation_record().unwrap();
    assert!(record.slice_done.is_empty(), "{:?}", record.slice_done);
    assert_eq!(first.result, None);
}

#[test]
fn a_redraw_is_asked_what_the_first_task_was() {
    let knight = key("fighter/knight");
    let plan = |prompt: &str| ItemPlan {
        agent: "a".to_string(),
        produces: Vec::new(),
        from: Vec::new(),
        target: None,
        slot: None,
        count: None,
        prompt: prompt.to_string(),
        animation: None,
        pieces: None,
        makes: Vec::new(),
    };
    let first = redraw_task(&plan("Animate the knight."), &knight, "sprite", "attack");
    assert_eq!(
        first,
        format!(
            "{REDRAW_LEAD} draw the attack state of fighter/knight's sprite again; its other \
             states stay as they are.\n\nAnimate the knight."
        )
    );
    let again = redraw_task(&plan(&first), &knight, "sprite", "walk");
    assert!(
        again.ends_with("as they are.\n\nAnimate the knight."),
        "{again}"
    );
    assert!(again.contains("the walk state"), "{again}");
    // With no item, the kind is named.
    let lost = stays_missing(&job(Some("attack"), None), None);
    assert!(
        lost.contains("stays missing from fighter's sprite"),
        "{lost}"
    );
}

/// Why the slice's redraw of walk, queued after attack, couldn't start
/// when the fighter's animator runs on `models`.
fn next_redraw_held(models: Vec<polywright_core::capability::ModelInfo>) -> String {
    let rig = Rig::new(Vec::new());
    let fighter: KindDef = toml::from_str(FIGHTER).unwrap();
    rig.store.inner.save_kind(&fighter).unwrap();
    rig.store
        .inner
        .save_specialist(&animator("fighter"))
        .unwrap();
    rig.backend.inner.on_models(Ok(models));
    let unit = rig.unit();
    let mut record = CreationRecord {
        slice_first: true,
        ..CreationRecord::default()
    };
    record.slice = Some(json!({"summary": "s", "media": [
        {"item": "fighter/knight", "slot": "sprite", "agent": "fighter-animator", "what": "x"}
    ]}));
    record.tasks.insert(piece(), TaskId("task_r".to_string()));
    unit.service.begin_record(record);
    unit.service.snapshot().unwrap();
    let redraw = Redraw {
        of: TaskId("task_0".to_string()),
        then: vec!["walk".to_string()],
    };
    let failed = TaskStatus::Failed {
        message: "none again".to_string(),
    };
    let job = job(Some("attack"), Some(redraw));
    let mut task = ended("task_r", "fighter-animator", job, failed);
    unit.service
        .redraw_left_out(&mut task, undrawn(&["attack"]));
    let record = unit.service.creation_record().unwrap();
    record.slice_done[&held_key(&piece(), "walk")].clone()
}

#[test]
fn a_slice_s_next_redraw_waits_for_a_model_or_for_a_home_to_run_in() {
    // With no model that draws, the animator waits for one.
    let why = next_redraw_held(vec![muse()]);
    assert!(
        why.ends_with("it waits for a model that can draw it"),
        "{why}"
    );
    // With one, it is the slice's piece, started where setting up talks.
    let why = next_redraw_held(vec![muse(), brush()]);
    assert!(why.starts_with("its redraw couldn't start: "), "{why}");
    assert!(!why.contains("waits for a model"), "{why}");
}

#[test]
fn a_redraw_with_nothing_to_draw_on_or_nowhere_to_talk_says_why_it_cant_start() {
    // A state left out of no item says so, by the kind.
    let missing = stays_missing(&job(Some("attack"), None), None);
    assert!(
        missing.contains("missing from fighter's sprite"),
        "{missing}"
    );
    // Neither the run nor its plan named an item.
    let unit = setting_up("task_0");
    let mut first = ended("task_0", "gone", job(None, None), TaskStatus::Succeeded);
    if let Some(plan) = first
        .landing
        .as_mut()
        .and_then(|landing| landing.items.as_mut())
    {
        plan.target = None;
    }
    let left_out = Some(Undrawn {
        item: None,
        states: vec!["attack".to_string()],
        short: Vec::new(),
    });
    unit.service.redraw_left_out(&mut first, left_out);
    let notes = first.result.unwrap().notes;
    assert!(notes[0].contains("it has no item to draw on"), "{notes:?}");
    // Outside setting up, a ready animator's redraw needs the task's
    // conversation, which this one has none of.
    let rig = Rig::new(Vec::new());
    let fighter: KindDef = toml::from_str(FIGHTER).unwrap();
    rig.store.inner.save_kind(&fighter).unwrap();
    rig.store
        .inner
        .save_specialist(&animator("fighter"))
        .unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    let unit = rig.unit();
    unit.service.snapshot().unwrap();
    let mut first = ended(
        "task_0",
        "fighter-animator",
        job(None, None),
        TaskStatus::Succeeded,
    );
    first.conversation = None;
    unit.service
        .redraw_left_out(&mut first, undrawn(&["attack"]));
    let notes = first.result.unwrap().notes;
    assert!(
        notes[0].contains("its task belongs to no conversation"),
        "{notes:?}"
    );
    // Nor can an animator start when the project's kinds can't be read.
    unit.rig.store.fail.set("load_kinds");
    let mut again = ended(
        "task_0",
        "fighter-animator",
        job(None, None),
        TaskStatus::Succeeded,
    );
    unit.service
        .redraw_left_out(&mut again, undrawn(&["attack"]));
    let notes = again.result.unwrap().notes;
    assert!(
        notes[0].contains("couldn't read this project's kinds"),
        "{notes:?}"
    );
}
