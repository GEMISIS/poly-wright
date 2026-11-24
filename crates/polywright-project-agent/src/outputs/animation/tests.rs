//! An animated part's staged frames, landed on its item.

use polywright_context::testing::Seed;
use std::path::{Path, PathBuf};

use polywright_core::TaskId;
use polywright_core::clock::Timestamp;
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::job::AnimationAsk;
use polywright_core::landing::Lander;
use polywright_core::store::{FsStateStore, ItemStore};
use polywright_core::task::{
    ItemPlan, TaskDisposition, TaskLanding, TaskRecord, TaskResult, TaskStatus,
};

use super::*;
use crate::tests::animation::{animated_kinds, drawn};
use crate::tests::kinds::*;
use crate::tests::support::*;

fn task() -> TaskId {
    TaskId("task_1".to_string())
}

/// A rig with the animated kinds, and the task's workspace open.
fn rig() -> (Unit, PathBuf) {
    let rig = Rig::new(Vec::new());
    for kind in animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let workspace = rig.lander.open(&task()).unwrap();
    std::fs::create_dir_all(FsStateStore::new(&workspace.dir).dir()).unwrap();
    (rig.unit(), workspace.dir)
}

fn job(kind_id: &str, ask: &AnimationAsk) -> AnimationJob {
    let catalog = KindCatalog::with_project(animated_kinds()).0;
    let slot = catalog.get(kind_id).unwrap().parts[0].clone();
    let spec = slot.animation().unwrap();
    AnimationJob::plan((&kind(kind_id), &slot.name), &spec, ask, None).unwrap()
}

fn record(job: AnimationJob, target: Option<&str>) -> TaskRecord {
    let plan = ItemPlan {
        repairing: None,
        agent: "animator".to_string(),
        produces: Vec::new(),
        from: Vec::new(),
        target: target.map(key),
        slot: None,
        count: None,
        prompt: "Animate a knight".to_string(),
        animation: Some(job),
        pieces: None,
        makes: Vec::new(),
        passed_over: None,
    };
    TaskRecord {
        id: task(),
        conversation: None,
        specialist: "animator".to_string(),
        title: "Animate".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Running { stage: None },
        run_id: Some("run_1".to_string()),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: Some(TaskLanding {
            items: Some(plan),
            ..TaskLanding::default()
        }),
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

/// Stage `files` (name and bytes) in `dir`'s staging folder, as the run
/// wrote them; the lander is never asked, as the project's ignore rules
/// may hide the folder from it.
fn stage(dir: &Path, files: &[(&str, Vec<u8>)]) {
    std::fs::create_dir_all(dir.join(STAGING)).unwrap();
    for (name, bytes) in files {
        std::fs::write(dir.join(STAGING).join(name), bytes).unwrap();
    }
}

fn keep_as(unit: &Unit, record: &TaskRecord, status: TaskStatus) -> TaskResult {
    let mut result = TaskResult::default();
    let kept = unit.service.keep_outputs(record, &status, &mut result);
    if let Some(missing) = &kept.missing {
        result.notes.push(missing.clone());
    }
    kept.say(&status, &mut result);
    result
}

fn keep(unit: &Unit, record: &TaskRecord) -> TaskResult {
    keep_as(unit, record, TaskStatus::Succeeded)
}

fn whole() -> AnimationAsk {
    AnimationAsk {
        ..AnimationAsk::default()
    }
}

fn spec(kind_id: &str) -> AnimationSpec {
    let catalog = KindCatalog::with_project(animated_kinds()).0;
    catalog.get(kind_id).unwrap().parts[0].animation().unwrap()
}

fn counts(animation: &Animation) -> Vec<(&str, usize)> {
    animation
        .states
        .iter()
        .map(|strip| (strip.name.as_str(), strip.frames.len()))
        .collect()
}

fn says(notes: &[String], text: &str) -> bool {
    notes.iter().any(|note| note.contains(text))
}

#[test]
fn a_run_s_planned_frames_land_as_the_target_s_sheet_and_index() {
    let (unit, dir) = rig();
    stage(
        &dir,
        &[
            ("walk-2.png", drawn(16)),
            ("key.png", drawn(16)),
            ("idle-1.png", drawn(16)),
            ("idle-2.png", drawn(8)),
            ("walk-1.png", drawn(16)),
            ("walk-3.png", b"not a picture".to_vec()),
            // What the job didn't plan is left out, and said.
            ("jump-1.png", drawn(16)),
            ("walk-9.png", drawn(16)),
            ("notes.txt", b"hi".to_vec()),
            // What PolyWright put there itself is passed over quietly.
            ("previous.png", drawn(16)),
        ],
    );
    let result = keep(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    let notes = &result.notes;
    for said in [
        ".pw-animation/jump-1.png was left out",
        ".pw-animation/walk-9.png was left out",
        ".pw-animation/notes.txt was left out",
        ".pw-animation/walk-3.png wasn't kept",
        "walk frame 3 wasn't drawn, so the state has 2 of its 3 frames.",
        // What was written is held to the contract, and the findings said
        // with it: the state short of a frame, the sheet short of its grid.
        "hero/knight's sprite doesn't hold to its contract yet:\nhero/knight's sprite at \
         /states/1/frames: expected 3 frames, found 2 frames\nhero/knight's sprite at the \
         whole: expected a sheet of exactly 12x8 pixels",
    ] {
        assert!(says(notes, said), "{said}: {notes:?}");
    }
    assert_eq!(notes.len(), 6, "{notes:?}");
    // Live run 6: the frog's idle came back with 2 of its 4 frames and its
    // index listed 4, two of them blank. A frame not drawn is no frame.
    assert_eq!(
        result.summary,
        "Kept as hero/knight: 4 of the 5 frames planned, with the index. It doesn't hold to \
         its contract yet, so its agent is repairing it."
    );
    assert!(!dir.join(STAGING).exists(), "the staging folder is gone");
    let knight = made(&dir).load_item(&key("hero/knight")).unwrap().unwrap();
    let paths: Vec<&str> = knight.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "art/heroes/knight/sprite.json",
            "art/heroes/knight/sprite-key.png",
            "art/heroes/knight/sprite.png"
        ]
    );
    let read = files::read(&dir, &knight, "sprite", &spec("hero"));
    assert_eq!(counts(&read), [("idle", 2), ("walk", 2)]);
    assert_eq!(read.states[0].frames[0].dimensions(), (4, 4));
    assert_eq!(
        read.states[0].frames[0].get_pixel(0, 0).0[..3],
        [200, 30, 30],
        "cut out"
    );
    assert!(read.key.is_some());
}

#[test]
fn staged_frames_the_run_hands_back_are_the_animation_s_never_a_part_of_their_own() {
    // The run hands its staged frames back as outputs too: they are
    // assembled into the sheet, never kept one by one in a slot that takes
    // their type, which would move them out from under the sheet.
    let (unit, dir) = rig();
    let frames = [
        ("key.png", drawn(16)),
        ("idle-1.png", drawn(16)),
        ("idle-2.png", drawn(16)),
        ("walk-1.png", drawn(16)),
        ("walk-2.png", drawn(16)),
        ("walk-3.png", drawn(16)),
    ];
    stage(&dir, &frames);
    let mut record = record(job("hero", &whole()), Some("hero/knight"));
    let plan = record.landing.as_mut().unwrap().items.as_mut().unwrap();
    plan.produces = vec![polywright_core::kind::KindRef {
        kind: kind("hero"),
        slot: None,
    }];
    let outputs = frames
        .iter()
        .map(|(name, _)| polywright_core::task::RunOutput {
            name: (*name).to_string(),
            path: format!("{STAGING}/{name}"),
            mime: "image/png".to_string(),
            sha256: None,
            size: None,
            part: false,
        })
        .collect();
    let mut result = TaskResult {
        outputs,
        ..TaskResult::default()
    };
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    assert_eq!(kept.missing, None);
    kept.say(&TaskStatus::Succeeded, &mut result);
    assert_eq!(result.notes, Vec::<String>::new());
    assert_eq!(
        result.summary,
        "Kept as hero/knight: 5 of the 5 frames planned, with the index."
    );
}

#[test]
fn a_planned_state_a_worker_drew_none_of_lands_the_rest_and_is_owed() {
    // The walk worker drew another state's frames instead (jump, which
    // the job didn't plan), so walk got none, and the fan-out still said
    // every worker succeeded.
    let (unit, dir) = rig();
    stage(
        &dir,
        &[
            ("key.png", drawn(16)),
            ("idle-1.png", drawn(16)),
            ("idle-2.png", drawn(16)),
            ("jump-1.png", drawn(16)),
        ],
    );
    let record = record(job("hero", &whole()), Some("hero/knight"));
    let mut result = TaskResult::default();
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    // The task did its job with what was drawn: idle lands, the index
    // leaves walk out, and the part is found breaking its contract, for
    // its agent to repair.
    assert_eq!(kept.missing, None);
    assert_eq!(kept.checked.sound, Vec::<(ItemKey, String)>::new());
    assert_eq!(kept.checked.findings.len(), 1, "{:?}", kept.checked);
    let finding = &kept.checked.findings[0];
    assert_eq!(
        (&finding.item, finding.slot.as_str()),
        (&key("hero/knight"), "sprite")
    );
    assert_eq!(finding.errors[0].pointer, "/states");
    assert_eq!(finding.errors[0].expected, "the states idle, walk");
    assert_eq!(finding.errors[0].actual, "idle");
    let knight = made(&dir).load_item(&key("hero/knight")).unwrap().unwrap();
    let index = knight
        .parts
        .iter()
        .find(|p| p.slot == "sprite" && p.path.as_str().ends_with(".json"));
    assert_eq!(
        finding.sha256.as_deref(),
        Some(index.unwrap().blob.sha256.as_str())
    );
    assert_eq!(
        kept.lines,
        [
            "Kept as hero/knight: 2 of the 5 frames planned, with the index. It doesn't hold \
             to its contract yet, so its agent is repairing it."
        ]
    );
    let index = std::fs::read_to_string(dir.join("art/heroes/knight/sprite.json")).unwrap();
    let index: serde_json::Value = serde_json::from_str(&index).unwrap();
    let states: Vec<&str> = index["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|state| state["name"].as_str().unwrap())
        .collect();
    assert_eq!(states, ["idle"]);
    // With every state drawn, it owes nothing.
    stage(
        &dir,
        &[
            ("idle-1.png", drawn(16)),
            ("idle-2.png", drawn(16)),
            ("walk-1.png", drawn(16)),
            ("walk-2.png", drawn(16)),
            ("walk-3.png", drawn(16)),
        ],
    );
    let mut result = TaskResult::default();
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    assert_eq!(kept.checked.findings, Vec::new());
    assert_eq!(
        kept.checked.sound,
        [(key("hero/knight"), "sprite".to_string())]
    );
}

#[test]
fn a_frame_that_is_the_one_before_saved_again_is_no_frame_and_the_state_is_owed_it() {
    // Live run 6: the frog's walk 1 and 2, and the beetle's hop 2 and 3,
    // were byte for byte the same file: the keep step saved the last
    // picture again when the draw made no new one.
    let (unit, dir) = rig();
    let same = drawn(16);
    stage(
        &dir,
        &[
            ("key.png", drawn(16)),
            ("idle-1.png", same.clone()),
            ("idle-2.png", same),
            ("walk-1.png", drawn(16)),
            ("walk-2.png", drawn(16)),
            ("walk-3.png", drawn(16)),
        ],
    );
    let record = record(job("hero", &whole()), Some("hero/knight"));
    let mut result = TaskResult::default();
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    assert!(
        says(
            &result.notes,
            ".pw-animation/idle-2.png is the same picture as .pw-animation/idle-1.png, so it \
             wasn't kept as a new frame."
        ),
        "{:?}",
        result.notes
    );
    let errors = &kept.checked.findings[0].errors;
    let short = errors
        .iter()
        .find(|e| e.pointer == "/states/0/frames")
        .unwrap();
    assert_eq!(
        (short.expected.as_str(), short.actual.as_str()),
        ("2 frames", "1 frames")
    );
    let knight = made(&dir).load_item(&key("hero/knight")).unwrap().unwrap();
    let read = files::read(&dir, &knight, "sprite", &spec("hero"));
    assert_eq!(counts(&read), [("idle", 1), ("walk", 3)]);
    // The frame kept is the picture drawn, never a blank.
    assert_ne!(read.states[0].frames[0], RgbaImage::new(4, 4));
}

#[test]
fn a_redraw_of_the_frames_a_state_lacks_keeps_those_it_has() {
    let (unit, dir) = rig();
    let land = |unit: &Unit, job: AnimationJob| keep(unit, &record(job, Some("hero/knight")));
    stage(
        &dir,
        &[
            ("key.png", drawn(16)),
            ("idle-1.png", drawn(16)),
            ("idle-2.png", drawn(16)),
            ("walk-1.png", drawn(16)),
        ],
    );
    land(&unit, job("hero", &whole()));
    let knight = || made(&dir).load_item(&key("hero/knight")).unwrap().unwrap();
    let first = files::read(&dir, &knight(), "sprite", &spec("hero"));
    assert_eq!(counts(&first), [("idle", 2), ("walk", 1)]);
    // The redraw is planned against the part as it is: walk's frames 2-3.
    let catalog = KindCatalog::with_project(animated_kinds()).0;
    let slot = catalog.get("hero").unwrap().parts[0].clone();
    let index = files::load_index(&dir, &knight(), "sprite").map(|(_, index)| index);
    let ask = AnimationAsk {
        state: Some("walk".to_string()),
        missing: true,
        ..whole()
    };
    let redraw = AnimationJob::plan(
        (&kind("hero"), "sprite"),
        &slot.animation().unwrap(),
        &ask,
        index.as_ref(),
    )
    .unwrap();
    assert_eq!(redraw.states[0].frames, [2, 3]);
    stage(
        &dir,
        &[("walk-2.png", drawn(16)), ("walk-3.png", drawn(16))],
    );
    let result = land(&unit, redraw);
    assert_eq!(result.notes, Vec::<String>::new());
    let second = files::read(&dir, &knight(), "sprite", &spec("hero"));
    assert_eq!(counts(&second), [("idle", 2), ("walk", 3)]);
    assert_eq!(second.states[1].frames[0], first.states[1].frames[0]);
}

#[test]
fn frames_that_didn_t_come_back_keep_what_the_part_had() {
    let (unit, dir) = rig();
    let mut blob = item("slime/blob");
    blob.fields.insert("hp".to_string(), serde_json::json!(3));
    FsStateStore::new(&dir).save_item(&blob).unwrap();
    let land = |unit: &Unit, job: AnimationJob| keep(unit, &record(job, Some("slime/blob")));
    let frames = || {
        let blob = made(&dir).load_item(&key("slime/blob")).unwrap().unwrap();
        files::read(&dir, &blob, "body", &spec("slime"))
    };
    stage(
        &dir,
        &[
            ("key.png", drawn(8)),
            ("wiggle-1.png", drawn(8)),
            ("wiggle-2.png", drawn(8)),
        ],
    );
    assert_eq!(
        land(&unit, job("slime", &AnimationAsk::default())).notes,
        Vec::<String>::new()
    );
    let first = frames();
    // Drawn whole again, with its second frame and the key pose missing.
    stage(&dir, &[("wiggle-1.png", drawn(16))]);
    let notes = land(&unit, job("slime", &AnimationAsk::default())).notes;
    assert_eq!(
        notes,
        [
            "The key pose wasn't drawn, so the part keeps the one it had.",
            "wiggle frame 2 wasn't drawn, so it keeps the frame it had."
        ]
    );
    let second = frames();
    assert_eq!(second.states[0].frames[1], first.states[0].frames[1]);
    assert_eq!(second.key, first.key);
    // Nothing of the state came back: it keeps every frame, which hold to
    // the contract, so nothing is owed.
    stage(&dir, &[("key.png", drawn(8))]);
    let landed = land(&unit, job("slime", &AnimationAsk::default()));
    assert_eq!(
        landed.notes,
        ["No wiggle frame was drawn, so the state keeps the frames it had."]
    );
    assert_eq!(
        landed.summary,
        "Kept as slime/blob: 0 of the 2 frames planned, with the index."
    );
    assert_eq!(frames().states, second.states);
    // One frame redrawn on its kept key pose: the key PolyWright staged is
    // passed over, never cut again.
    let ask = AnimationAsk {
        state: Some("wiggle".to_string()),
        frame: Some(2),
        redraw: None,
        ..AnimationAsk::default()
    };
    let mut alone = job("slime", &ask);
    alone.key = KeyPose::Keep;
    let kept = frames().key;
    stage(&dir, &[("key.png", drawn(4)), ("wiggle-2.png", drawn(4))]);
    let result = land(&unit, alone.clone());
    assert_eq!(result.notes, Vec::<String>::new());
    assert_eq!(frames().key, kept);
    let blob = made(&dir).load_item(&key("slime/blob")).unwrap().unwrap();
    let paths: Vec<&str> = blob.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "slime/blob-body.json",
            "slime/blob-body-key.png",
            "slime/blob-body-wiggle-1.png",
            "slime/blob-body-wiggle-2.png"
        ]
    );
    // A redraw whose key pose was missing says it drew a new one.
    alone.lost_key();
    stage(&dir, &[("key.png", drawn(8)), ("wiggle-2.png", drawn(8))]);
    let result = land(&unit, alone);
    assert!(
        result
            .summary
            .ends_with("It had no key pose, so a new one was drawn first.")
    );
}

#[test]
fn what_can_t_land_is_said_and_staging_never_lands() {
    let (unit, dir) = rig();
    // Nothing staged.
    let nothing = keep(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    assert!(nothing.notes[0].starts_with("The run handed back no frames for hero's sprite"));
    // A part no longer animated.
    let mut gone = job("hero", &whole());
    gone.slot = "portrait".to_string();
    stage(&dir, &[("key.png", drawn(8))]);
    let moved = keep(&unit, &record(gone, None));
    assert!(moved.notes[0].starts_with("hero's part portrait is no longer animated"));
    assert!(!dir.join(STAGING).exists());
    // A record that can't be read.
    stage(&dir, &[("key.png", drawn(8))]);
    unit.rig.store.fail.set("load_item");
    let unread = keep(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    unit.rig.store.fail.clear("load_item");
    assert!(unread.notes[0].starts_with("PolyWright couldn't read hero/knight"));
    // Nor one the task was given.
    let records = dir.join(".polywright/items/hero");
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(records.join("knight.yaml"), "not: [yaml").unwrap();
    stage(&dir, &[("key.png", drawn(8))]);
    let unread = keep(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    let said = "PolyWright couldn't read what the task was given: hero/knight";
    assert!(unread.notes[0].starts_with(said), "{:?}", unread.notes);
    std::fs::remove_file(records.join("knight.yaml")).unwrap();
    // Files that can't be written.
    std::fs::write(dir.join("art"), "").unwrap();
    stage(&dir, &[("key.png", drawn(8))]);
    let unwritten = keep(&unit, &record(job("hero", &whole()), Some("hero/paladin")));
    assert!(says(&unwritten.notes, "hero/paladin's frames weren't kept"));
    // A staged picture that can't be read.
    stage(&dir, &[]);
    std::fs::create_dir_all(dir.join(STAGING).join("wiggle-1.png")).unwrap();
    let unread = keep(&unit, &record(job("slime", &whole()), None));
    assert!(unread.notes[0].starts_with(".pw-animation/wiggle-1.png wasn't kept"));
    // An item that breaks its kind lands its files, not its record.
    stage(&dir, &[("wiggle-1.png", drawn(8))]);
    let unfit = keep(&unit, &record(job("slime", &whole()), None));
    assert!(
        says(&unfit.notes, "wasn't recorded as an item"),
        "{:?}",
        unfit.notes
    );
    // A task that failed lands nothing, its staging folder least of all.
    stage(&dir, &[("wiggle-1.png", drawn(8))]);
    let failed = TaskStatus::Failed {
        message: "stopped".to_string(),
    };
    keep_as(&unit, &record(job("slime", &whole()), None), failed.clone());
    assert!(!dir.join(STAGING).exists());
    // One with no animation leaves the folder alone.
    stage(&dir, &[("wiggle-1.png", drawn(8))]);
    let mut plain = record(job("slime", &whole()), None);
    plain
        .landing
        .as_mut()
        .unwrap()
        .items
        .as_mut()
        .unwrap()
        .animation = None;
    keep_as(&unit, &plain, failed);
    assert!(dir.join(STAGING).exists());
}

#[test]
fn a_frame_s_rules_are_its_spec_s_size_and_none_without_one() {
    let spec = spec("hero");
    let rules = frame_rules(&spec, None).unwrap();
    assert_eq!(rules.size(), spec.frame_dimensions().unwrap());
    assert!(
        rules.alpha && !rules.pixel_art,
        "a transparent background when the part says none"
    );
    let mut no_size = spec;
    no_size.frame_size = "big".to_owned();
    assert_eq!(frame_rules(&no_size, None), None);
}

#[test]
fn a_repair_that_still_leaves_a_state_short_keeps_what_came_back_and_is_found_again() {
    let (unit, dir) = rig();
    let land = |unit: &Unit, job: AnimationJob| keep(unit, &record(job, Some("hero/knight")));
    stage(
        &dir,
        &[
            ("key.png", drawn(16)),
            ("idle-1.png", drawn(16)),
            ("idle-2.png", drawn(16)),
            ("walk-1.png", drawn(16)),
        ],
    );
    land(&unit, job("hero", &whole()));
    let knight = made(&dir).load_item(&key("hero/knight")).unwrap().unwrap();
    let catalog = KindCatalog::with_project(animated_kinds()).0;
    let slot = catalog.get("hero").unwrap().parts[0].clone();
    let index = files::load_index(&dir, &knight, "sprite").map(|(_, index)| index);
    let ask = AnimationAsk {
        states: vec!["walk".to_string()],
        missing: true,
        ..whole()
    };
    let repair = AnimationJob::plan(
        (&kind("hero"), "sprite"),
        &slot.animation().unwrap(),
        &ask,
        index.as_ref(),
    )
    .unwrap();
    assert_eq!(repair.states[0].frames, [2, 3]);
    // The repair hands back one of the two frames walk lacks: it is kept,
    // so the next repair builds on it, and the part is found short again.
    stage(&dir, &[("walk-2.png", drawn(16))]);
    let result = land(&unit, repair);
    let found = result
        .notes
        .iter()
        .find(|note| note.contains("doesn't hold to its contract yet"))
        .unwrap();
    assert!(
        found.contains("at /states/1/frames: expected 3 frames, found 2 frames"),
        "{found}"
    );
    assert!(
        result
            .summary
            .starts_with("Kept as hero/knight: 1 of the 2 frames planned"),
        "{}",
        result.summary
    );
    let knight = made(&dir).load_item(&key("hero/knight")).unwrap().unwrap();
    let read = files::read(&dir, &knight, "sprite", &spec("hero"));
    assert_eq!(counts(&read), [("idle", 2), ("walk", 2)]);
}

/// The knight in the task's copy at `dir`, kept as a sheet with its index,
/// and a change of its sprite as `ask` (with `change` set) plans it from
/// that index, the pictures it redraws from staged as PolyWright seeds
/// them.
fn knight_change(dir: &Path, ask: AnimationAsk) -> AnimationJob {
    let (knight, _) = crate::tests::animation::knight_sheet(dir, [0, 0, 255, 255]);
    FsStateStore::new(dir).save_item(&knight).unwrap();
    let (_, index) = files::load_index(dir, &knight, "sprite").unwrap();
    let ask = AnimationAsk {
        change: true,
        ..ask
    };
    let job = AnimationJob::plan((&kind("hero"), "sprite"), &spec("hero"), &ask, Some(&index));
    let mut job = job.unwrap();
    let animation = files::read(dir, &knight, "sprite", &spec("hero"));
    for seed in job.seeds(&animation) {
        let at = dir.join(&seed.path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, &seed.bytes).unwrap();
        job.staged_seed(&seed);
    }
    job
}

/// Land `job` on the knight: what was kept, and the result.
fn land_knight(unit: &Unit, job: AnimationJob) -> (crate::outputs::Kept, TaskResult) {
    let record = record(job, Some("hero/knight"));
    let mut result = TaskResult::default();
    let status = TaskStatus::Succeeded;
    let kept = unit.service.keep_outputs(&record, &status, &mut result);
    (kept, result)
}

#[test]
fn a_change_whose_run_redrew_every_frame_lands_a_sheet_that_meets_its_contract() {
    let (unit, dir) = rig();
    let job = knight_change(&dir, AnimationAsk::default());
    // The model draws at its own size: each frame is made to fit.
    let mut drawn_files = vec![("key.png", drawn(32))];
    let names = [
        "idle-1.png",
        "idle-2.png",
        "walk-1.png",
        "walk-2.png",
        "walk-3.png",
    ];
    drawn_files.extend(names.map(|name| (name, drawn(32))));
    stage(&dir, &drawn_files);
    let before = files::read(
        &dir,
        &made(&dir).load_item(&key("hero/knight")).unwrap().unwrap(),
        "sprite",
        &spec("hero"),
    );
    let (kept, mut result) = land_knight(&unit, job);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    assert!(kept.checked.findings.is_empty(), "{:?}", result.notes);
    assert_eq!(kept.checked.sound.len(), 1);
    // What PolyWright staged to redraw from is never taken for a frame.
    assert!(!says(&result.notes, "left out"), "{:?}", result.notes);
    assert!(!says(&result.notes, "same picture"), "{:?}", result.notes);
    kept.say(&TaskStatus::Succeeded, &mut result);
    assert_eq!(
        result.summary,
        "Changed hero/knight's sprite: 5 of the 5 frames redrawn with the change, with the index."
    );
    let knight = made(&dir).load_item(&key("hero/knight")).unwrap().unwrap();
    let after = files::read(&dir, &knight, "sprite", &spec("hero"));
    assert_eq!(counts(&after), [("idle", 2), ("walk", 3)]);
    assert_ne!(after.states[1].frames[2], before.states[1].frames[2]);
    assert_ne!(after.key, before.key);
    assert!(!dir.join(STAGING).exists());
}

#[test]
fn a_change_that_left_a_frame_out_keeps_it_as_it_was_and_names_it() {
    let (unit, dir) = rig();
    let job = knight_change(&dir, AnimationAsk::default());
    let before = files::read(
        &dir,
        &made(&dir).load_item(&key("hero/knight")).unwrap().unwrap(),
        "sprite",
        &spec("hero"),
    );
    // The key pose and walk frame 3 never came back.
    let names = ["idle-1.png", "idle-2.png", "walk-1.png", "walk-2.png"];
    stage(&dir, &names.map(|name| (name, drawn(32))));
    let (kept, mut result) = land_knight(&unit, job);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    assert!(kept.checked.findings.is_empty(), "{:?}", result.notes);
    kept.say(&TaskStatus::Succeeded, &mut result);
    assert_eq!(
        result.summary,
        "Changed hero/knight's sprite: 4 of the 5 frames redrawn with the change, with the \
         index. Not redrawn, so as they were: its key pose, walk frame 3."
    );
    assert!(says(
        &result.notes,
        "walk frame 3 wasn't drawn, so it keeps the frame it had."
    ));
    let knight = made(&dir).load_item(&key("hero/knight")).unwrap().unwrap();
    let after = files::read(&dir, &knight, "sprite", &spec("hero"));
    assert_eq!(after.states[1].frames[2], before.states[1].frames[2]);
    assert_eq!(after.key, before.key);
}

#[test]
fn a_change_of_a_part_with_no_key_pose_says_its_new_one_came_from_its_first_frame() {
    let (unit, dir) = rig();
    let mut job = knight_change(&dir, AnimationAsk::default());
    job.key_missing = true;
    let mut drawn_files = vec![("key.png", drawn(8))];
    let names = [
        "idle-1.png",
        "idle-2.png",
        "walk-1.png",
        "walk-2.png",
        "walk-3.png",
    ];
    drawn_files.extend(names.map(|name| (name, drawn(8))));
    stage(&dir, &drawn_files);
    let (kept, mut result) = land_knight(&unit, job);
    kept.say(&TaskStatus::Succeeded, &mut result);
    assert!(
        result
            .summary
            .ends_with("It had no key pose, so its new one was drawn from its first frame."),
        "{}",
        result.summary
    );
}

#[test]
fn a_change_whose_part_had_no_key_pose_and_drew_none_says_it_still_has_none() {
    let (unit, dir) = rig();
    let mut job = knight_change(&dir, AnimationAsk::default());
    job.key_missing = true;
    // The key pose step drew nothing; every frame came back.
    let names = [
        "idle-1.png",
        "idle-2.png",
        "walk-1.png",
        "walk-2.png",
        "walk-3.png",
    ];
    stage(&dir, &names.map(|name| (name, drawn(8))));
    let (kept, mut result) = land_knight(&unit, job);
    assert!(says(
        &result.notes,
        "The key pose wasn't drawn, so the part still has none."
    ));
    kept.say(&TaskStatus::Succeeded, &mut result);
    assert_eq!(
        result.summary,
        "Changed hero/knight's sprite: 5 of the 5 frames redrawn with the change, with the \
         index. It had no key pose, and none was drawn: it still has none."
    );
}

/// Every file under `dir`, by path, with its bytes.
fn files_under(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        match path.is_dir() {
            true => found.extend(files_under(&path)),
            false => drop(found.insert(path.clone(), std::fs::read(&path).unwrap())),
        }
    }
    found
}

#[test]
fn a_kept_key_pose_is_staged_enlarged_and_lands_byte_for_byte_as_it_was() {
    let (unit, dir) = rig();
    let _ = crate::tests::animation::knight_sheet(&dir, [0, 0, 255, 255]);
    let art = files_under(&dir.join("art"));
    let key_file = art
        .keys()
        .find(|path| path.ends_with("knight/sprite-key.png"));
    let key_file = key_file.unwrap().clone();
    // A change of the walk alone keeps the key pose, staged where the run
    // reads it as a copy enlarged to a model's size: 4 pixels, 256 times.
    let job = knight_change(
        &dir,
        AnimationAsk {
            state: Some("walk".to_owned()),
            ..AnimationAsk::default()
        },
    );
    assert_eq!(job.key, KeyPose::Keep);
    assert_eq!(job.enlarged.get(".pw-animation/key.png"), Some(&256));
    let staged = image::open(dir.join(STAGING).join("key.png")).unwrap();
    assert_eq!((staged.width(), staged.height()), (1024, 1024));
    let old = image::open(dir.join(STAGING).join(OLD).join("walk-2.png")).unwrap();
    assert_eq!((old.width(), old.height()), (1024, 1024));
    // Staging changed none of the project's own files.
    assert_eq!(files_under(&dir.join("art")), art);
    // The run redraws the walk and saves a key pose of its own as well.
    let mut drawn_files = vec![("key.png", drawn(32))];
    drawn_files.extend(["walk-1.png", "walk-2.png", "walk-3.png"].map(|name| (name, drawn(32))));
    stage(&dir, &drawn_files);
    let (kept, mut result) = land_knight(&unit, job);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    kept.say(&TaskStatus::Succeeded, &mut result);
    assert!(
        result
            .summary
            .starts_with("Changed hero/knight's sprite: 3 of the 3 frames redrawn with the change"),
        "{}",
        result.summary
    );
    // The key pose is the file it was, byte for byte: never the enlarged
    // copy shrunk back, nor the run's own.
    assert_eq!(std::fs::read(&key_file).unwrap(), art[&key_file]);
}

mod seated;
