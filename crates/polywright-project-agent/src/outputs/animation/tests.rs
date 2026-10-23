//! An animated part's staged frames, landed on its item.

use std::path::{Path, PathBuf};

use chrono::Utc;
use polywright_core::TaskId;
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::job::{AnimationAsk, Budget};
use polywright_core::landing::{FileChange, Lander};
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
    let spec = slot.animation.as_ref().unwrap();
    AnimationJob::plan((&kind(kind_id), &slot.name), spec, ask, None).unwrap()
}

fn record(job: AnimationJob, target: Option<&str>) -> TaskRecord {
    let plan = ItemPlan {
        agent: "animator".to_string(),
        produces: Vec::new(),
        from: Vec::new(),
        target: target.map(key),
        prompt: "Animate a knight".to_string(),
        animation: Some(job),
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
        created_at: Utc::now(),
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
    }
}

/// Stage `files` (name and bytes) in `dir`, as the run added them.
fn stage(unit: &Unit, dir: &Path, files: &[(&str, Vec<u8>)]) {
    let mut added = Vec::new();
    for (name, bytes) in files {
        let path = format!("{STAGING}/{name}");
        std::fs::create_dir_all(dir.join(STAGING)).unwrap();
        std::fs::write(dir.join(&path), bytes).unwrap();
        added.push(FileChange::Added(path));
    }
    added.push(FileChange::Added("notes.md".to_string()));
    unit.rig.lander.set_changes(&task(), added);
}

fn keep(unit: &Unit, record: &TaskRecord) -> TaskResult {
    let mut result = TaskResult::default();
    unit.service
        .keep_outputs(record, &TaskStatus::Succeeded, &mut result);
    result
}

fn whole() -> AnimationAsk {
    AnimationAsk {
        budget: Budget::Cheap,
        ..AnimationAsk::default()
    }
}

#[test]
fn a_run_s_frames_land_as_the_target_s_sheet_and_index() {
    let (unit, dir) = rig();
    stage(
        &unit,
        &dir,
        &[
            ("walk-2.png", drawn(16)),
            ("key.png", drawn(16)),
            ("idle-1.png", drawn(16)),
            ("idle-2.png", drawn(8)),
            ("walk-1.png", drawn(16)),
            ("walk-3.png", b"not a picture".to_vec()),
            // A state the job didn't plan still lands where it says.
            ("jump-1.png", drawn(16)),
        ],
    );
    let result = keep(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
    assert!(result.notes[0].starts_with(".pw-animation/walk-3.png wasn't kept"));
    assert_eq!(
        result.summary,
        "Kept as hero/knight: 6 frames in 3 states, with their index."
    );
    assert!(!dir.join(STAGING).exists(), "the staging folder is gone");
    let knight = FsStateStore::new(&dir)
        .load_item(&key("hero/knight"))
        .unwrap()
        .unwrap();
    let paths: Vec<&str> = knight.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "art/heroes/knight/sprite.json",
            "art/heroes/knight/sprite-key.png",
            "art/heroes/knight/sprite.png"
        ]
    );
    let catalog = KindCatalog::with_project(animated_kinds()).0;
    let spec = catalog
        .slot("hero", "sprite")
        .unwrap()
        .animation
        .clone()
        .unwrap();
    let read = files::read(&dir, &knight, "sprite", &spec);
    let counts: Vec<(&str, usize)> = read
        .states
        .iter()
        .map(|strip| (strip.name.as_str(), strip.frames.len()))
        .collect();
    // walk-3 failed, so it is blank; each frame is cut out to 4x4.
    assert_eq!(counts, [("idle", 2), ("walk", 3), ("jump", 1)]);
    assert_eq!(read.states[0].frames[0].dimensions(), (4, 4));
    assert_eq!(
        read.states[0].frames[0].get_pixel(0, 0).0[..3],
        [200, 30, 30],
        "cut out"
    );
    assert!(read.key.is_some());
}

#[test]
fn a_frame_drawn_alone_replaces_only_that_frame() {
    let (unit, dir) = rig();
    let first = job("slime", &AnimationAsk::default());
    stage(
        &unit,
        &dir,
        &[("wiggle-1.png", drawn(8)), ("wiggle-2.png", drawn(8))],
    );
    let mut blob = item("slime/blob");
    blob.fields.insert("hp".to_string(), serde_json::json!(3));
    FsStateStore::new(&dir).save_item(&blob).unwrap();
    let result = keep(&unit, &record(first, Some("slime/blob")));
    assert_eq!(result.notes, Vec::<String>::new());
    let ask = AnimationAsk {
        state: Some("wiggle".to_string()),
        frame: Some(2),
        budget: Budget::Full,
    };
    stage(&unit, &dir, &[("wiggle-2.png", drawn(4))]);
    let again = keep(&unit, &record(job("slime", &ask), Some("slime/blob")));
    assert_eq!(again.notes, Vec::<String>::new());
    let blob = FsStateStore::new(&dir)
        .load_item(&key("slime/blob"))
        .unwrap()
        .unwrap();
    // No layout: the kind's own folder; a frame folder, two frames.
    let paths: Vec<&str> = blob.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "slime/blob-body.json",
            "slime/blob-body-wiggle-1.png",
            "slime/blob-body-wiggle-2.png"
        ]
    );
}

#[test]
fn what_can_t_land_is_said() {
    let (unit, dir) = rig();
    // Nothing staged.
    stage(&unit, &dir, &[]);
    let nothing = keep(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    assert!(nothing.notes[0].starts_with("The run handed back no frames for hero's sprite"));
    // A part no longer animated.
    let mut gone = job("hero", &whole());
    gone.slot = "portrait".to_string();
    stage(&unit, &dir, &[("key.png", drawn(8))]);
    let moved = keep(&unit, &record(gone, None));
    assert!(moved.notes[0].starts_with("hero's part portrait is no longer animated"));
    // A record that can't be read.
    let records = dir.join(".polywright/items/hero");
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(records.join("knight.toml"), "not = [toml").unwrap();
    stage(&unit, &dir, &[("key.png", drawn(8))]);
    let unread = keep(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    assert!(unread.notes[0].starts_with("PolyWright couldn't read hero/knight"));
    // Files that can't be written.
    std::fs::write(dir.join("art"), "").unwrap();
    stage(&unit, &dir, &[("key.png", drawn(8))]);
    let unwritten = keep(&unit, &record(job("hero", &whole()), Some("hero/paladin")));
    assert!(unwritten.notes[0].starts_with("hero/paladin's frames weren't kept"));
    // A staged picture that can't be read.
    std::fs::create_dir_all(dir.join(STAGING).join("wiggle-1.png")).unwrap();
    let staged = format!("{STAGING}/wiggle-1.png");
    unit.rig
        .lander
        .set_changes(&task(), vec![FileChange::Added(staged)]);
    let unread = keep(&unit, &record(job("slime", &whole()), None));
    assert!(unread.notes[0].starts_with(".pw-animation/wiggle-1.png wasn't kept"));
    // An item that breaks its kind lands its files, not its record.
    stage(&unit, &dir, &[("wiggle-1.png", drawn(8))]);
    let unfit = keep(&unit, &record(job("slime", &whole()), None));
    assert!(
        unfit.notes[0].contains("wasn't recorded as an item"),
        "{:?}",
        unfit.notes
    );
}
