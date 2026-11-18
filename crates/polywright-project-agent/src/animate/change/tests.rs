//! A change of what an animated part has: whether it runs, what is
//! staged for it, and the graph it runs on.

use std::path::Path;

use polywright_backend::tools::DispatchArgs;
use polywright_core::item::ItemRecord;
use polywright_core::kind::animation::job::{AnimationAsk, PREVIOUS};
use polywright_core::specialist::ProjectSpecialist;
use serde_json::json;

use super::super::{graph as graph_of, prepare};
use super::*;
use crate::tests::animation::{animated_kinds, animator, knight_sheet};
use crate::tests::kinds::{artist_graph, handing, item};

fn catalog() -> KindCatalog {
    KindCatalog::with_project(animated_kinds()).0
}

/// The hero animator's dispatch on the knight, a change narrowed by
/// `state` and `frame`.
fn asking(state: Option<&str>, frame: Option<u32>) -> DispatchArgs {
    DispatchArgs {
        animation: Some(AnimationAsk {
            state: state.map(str::to_owned),
            frame,
            change: true,
            ..AnimationAsk::default()
        }),
        slot: Some("sprite".to_owned()),
        ..handing("hero-animator", &[], Some("hero/knight"))
    }
}

/// `args`, dispatched to `agent` aimed at `knight`, prepared against the
/// project at `root` and seeded in `copy`: the job, or why not.
fn prepared(
    (root, copy): (&Path, &Path),
    (agent, args): (&ProjectSpecialist, &DispatchArgs),
    knight: Option<&ItemRecord>,
) -> Result<AnimationJob, String> {
    let aim = knight.map(ItemRecord::key);
    let aimed = (&catalog(), aim.as_ref(), knight);
    match prepare(agent, args, aimed, (root, copy)) {
        Ok(Some(job)) => Ok(job),
        Ok(None) => Err("no job".to_owned()),
        Err(refused) => Err(refused.to_string()),
    }
}

/// A change of the knight in `root` as `knight_sheet` writes it (a key
/// pose, an idle of two and a walk of three), narrowed by `state` and
/// `frame`, seeded in `copy`.
fn change_of(
    (root, copy): (&Path, &Path),
    knight: &ItemRecord,
    (state, frame): (Option<&str>, Option<u32>),
) -> AnimationJob {
    let args = asking(state, frame);
    prepared((root, copy), (&animator("hero"), &args), Some(knight)).unwrap()
}

/// The files staged in `copy`, a folder's with its name, in order.
fn staged_in(copy: &Path) -> Vec<String> {
    let mut names = Vec::new();
    let Ok(entries) = std::fs::read_dir(copy.join(STAGING)) else {
        return names;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().into_string().unwrap();
        match entry.path().is_dir() {
            true => {
                for inner in std::fs::read_dir(entry.path()).unwrap().flatten() {
                    let inner = inner.file_name().into_string().unwrap();
                    names.push(format!("{name}/{inner}"));
                }
            }
            false => names.push(name),
        }
    }
    names.sort();
    names
}

fn stage_names(graph: &Value) -> Vec<String> {
    let stages = graph["stages"].as_array().unwrap().iter();
    stages
        .map(|stage| stage["name"].as_str().unwrap().to_owned())
        .collect()
}

fn stage<'a>(graph: &'a Value, name: &str) -> &'a Value {
    let stages = graph["stages"].as_array().unwrap().iter();
    stages
        .into_iter()
        .find(|stage| stage["name"] == name)
        .unwrap()
}

fn edge<'a>(graph: &'a Value, name: &str) -> &'a Value {
    let edges = graph["edges"].as_array().unwrap().iter();
    edges.into_iter().find(|edge| edge["name"] == name).unwrap()
}

/// The regions stage `name` of `graph` shows its model.
fn shown(graph: &Value, name: &str) -> Vec<String> {
    let hidden = stage(graph, name)["hide"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let regions = graph["layout"]["regions"].as_array().unwrap().iter();
    regions
        .filter_map(|region| region["name"].as_str())
        .filter(|name| !hidden.contains(&json!(name)))
        .map(str::to_owned)
        .collect()
}

fn prompt(graph: &Value, name: &str) -> String {
    stage(graph, name)["system_prompt"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_change_redraws_the_key_pose_from_the_part_s_then_each_frame_from_its_own() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    let job = change_of((root.path(), copy.path()), &knight, (None, None));
    assert!(job.change);
    assert_eq!((job.key, job.key_missing), (KeyPose::Draw, false));
    // Every picture the part has is staged where no keep step saves.
    assert_eq!(
        staged_in(copy.path()),
        [
            "old/idle-1.png",
            "old/idle-2.png",
            "old/key.png",
            "old/walk-1.png",
            "old/walk-2.png",
            "old/walk-3.png"
        ]
    );
    let graph = graph_of(&artist_graph(), &job).unwrap();
    let names = stage_names(&graph);
    // Nothing is planned: the key pose first, from the one it has.
    assert_eq!(names[..4], ["load_key", "key_pose", "keep_key", "states"]);
    assert!(!names.contains(&"plan".to_owned()));
    assert_eq!(graph["entry"], "load_key");
    assert!(
        prompt(&graph, "load_key")
            .contains("put .pw-animation/old/key.png in the `reference` region")
    );
    assert!(shown(&graph, "load_key").contains(&"task".to_owned()));
    assert!(shown(&graph, "key_pose").contains(&"reference".to_owned()));
    assert_eq!(edge(&graph, "load_key_draw")["to"], "key_pose");
    // The hand-out tells each worker the change.
    assert!(shown(&graph, "states").contains(&"task".to_owned()));
    let split = stage(&graph, "states")["mode"]["fan_out"]["split_prompt"]
        .as_str()
        .unwrap();
    assert!(split.contains("the change `task` asks for"), "{split}");
    // Each frame's load attaches the frame it has and the new key pose;
    // its draw sees them; its keep saves only what was drawn.
    let load = prompt(&graph, "load_walk_2");
    assert!(
        load.contains(
            "put .pw-animation/old/walk-2.png in the `reference` region under the key \
             \"frame\", and .pw-animation/key.png under the key \"key\""
        ),
        "{load}"
    );
    assert!(load.contains("the same pose, size and place"), "{load}");
    assert!(!load.contains(PREVIOUS), "{load}");
    assert_eq!(
        stage(&graph, "load_walk_2")["description"],
        "Load walk frame 2 as the part has it"
    );
    assert_eq!(
        stage(&graph, "draw_walk_2")["description"],
        "Redraw walk frame 2 with the change"
    );
    assert!(shown(&graph, "draw_walk_2").contains(&"reference".to_owned()));
    let keep = prompt(&graph, "keep_walk_2");
    assert!(keep.contains("save it with context_export as .pw-animation/walk-2.png"));
    assert!(keep.contains("When `frames` holds no picture, save nothing."));
    assert_eq!(
        edge(&graph, "load_walk_2_draw")["gate"]["message"],
        "Attach .pw-animation/old/walk-2.png to reference first."
    );
    // A draw that comes back with nothing skips the keep step.
    assert_eq!(edge(&graph, "draw_walk_2_skip")["to"], "load_walk_3");
}

#[test]
fn a_change_s_load_step_starts_empty_counts_what_it_attached_and_never_draws_cut_off() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    let job = change_of((root.path(), copy.path()), &knight, (None, None));
    let graph = graph_of(&artist_graph(), &job).unwrap();
    // The frame before stays out of `reference`: each load step empties
    // it, and its gate counts the frame and the key pose it attached.
    for name in ["load_key", "load_walk_1", "load_walk_3"] {
        assert_eq!(
            stage(&graph, name)["reset"],
            json!(["conversation", "reference"]),
            "{name}"
        );
    }
    let gate = |name: &str| edge(&graph, name)["gate"]["require_region_entries"].clone();
    assert_eq!(
        gate("load_walk_2_draw"),
        json!({"region": "reference", "at_least": 2})
    );
    assert_eq!(
        gate("load_key_draw"),
        json!({"region": "reference", "at_least": 1})
    );
    // Cut off at its limit, a load draws nothing: the frame is skipped,
    // the last of a state to its done; the key pose's, to the report, so
    // no frame is told to keep to a key pose that isn't there.
    assert_eq!(edge(&graph, "load_walk_2_anyway")["to"], "load_walk_3");
    assert_eq!(edge(&graph, "load_walk_3_anyway")["to"], "done_walk");
    assert_eq!(edge(&graph, "load_key_cut_off")["to"], "report");
    assert_eq!(edge(&graph, "load_key_cut_off")["when"], "max_iterations");
    // With no key pose kept, one frame is all a load attaches.
    let keyless = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(keyless.0.path(), [0, 0, 255, 255]);
    std::fs::remove_file(keyless.0.path().join("art/heroes/knight/sprite-key.png")).unwrap();
    let job = change_of(
        (keyless.0.path(), keyless.1.path()),
        &knight,
        (Some("walk"), None),
    );
    let graph = graph_of(&artist_graph(), &job).unwrap();
    let gate = edge(&graph, "load_walk_1_draw")["gate"]["require_region_entries"].clone();
    assert_eq!(gate, json!({"region": "reference", "at_least": 1}));
}

#[test]
fn each_frame_is_told_of_the_key_pose_only_what_the_run_has() {
    let words = |graph: &Value| prompt(graph, "load_walk_1");
    // Redrawn by this run: it has the change.
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    let whole = change_of((root.path(), copy.path()), &knight, (None, None));
    let redrawn = words(&graph_of(&artist_graph(), &whole).unwrap());
    assert!(
        redrawn.contains(", in the look of the key pose, which has the change."),
        "{redrawn}"
    );
    // Kept as the part has it: its look, and the task wins.
    let copy = tempfile::tempdir().unwrap();
    let narrowed = change_of((root.path(), copy.path()), &knight, (Some("walk"), None));
    let kept = words(&graph_of(&artist_graph(), &narrowed).unwrap());
    assert!(
        kept.contains(
            ", in the look of the key pose as the part has it (its subject, colors and style); \
             the change is what `task` says, and where the two differ, `task` wins."
        ),
        "{kept}"
    );
    assert!(!kept.contains("which has the change"), "{kept}");
    // None: none is named.
    std::fs::remove_file(root.path().join("art/heroes/knight/sprite-key.png")).unwrap();
    let copy = tempfile::tempdir().unwrap();
    let keyless = change_of((root.path(), copy.path()), &knight, (Some("walk"), None));
    let none = words(&graph_of(&artist_graph(), &keyless).unwrap());
    assert!(!none.contains("key pose") && !none.contains(KEY), "{none}");
    assert!(none.contains("You are done when it is attached"), "{none}");
}

#[test]
fn a_change_narrowed_to_a_frame_keeps_the_key_pose_and_draws_that_frame_alone() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    let job = change_of((root.path(), copy.path()), &knight, (Some("walk"), Some(2)));
    assert_eq!(job.key, KeyPose::Keep);
    assert_eq!(staged_in(copy.path()), ["key.png", "old/walk-2.png"]);
    let graph = graph_of(&artist_graph(), &job).unwrap();
    assert_eq!(graph["entry"], "states");
    assert_eq!(
        stage_names(&graph),
        [
            "states",
            "load_walk_2",
            "draw_walk_2",
            "keep_walk_2",
            "done_walk",
            "report"
        ]
    );
}

#[test]
fn a_change_stages_enlarged_copies_and_each_step_says_how_many_times() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, sheet) = knight_sheet(root.path(), [0, 0, 255, 255]);
    let sheet_before = std::fs::read(root.path().join(&sheet)).unwrap();
    // The knight's frames are 4 pixels: each staged copy is 256 times
    // that, a model's size, and the project's sheet is as it was.
    let job = change_of((root.path(), copy.path()), &knight, (None, None));
    assert_eq!(job.enlarged.len(), 6);
    assert!(job.enlarged.values().all(|by| *by == 256));
    for name in staged_in(copy.path()) {
        let staged = image::open(copy.path().join(STAGING).join(&name)).unwrap();
        assert_eq!((staged.width(), staged.height()), (1024, 1024), "{name}");
    }
    assert_eq!(
        std::fs::read(root.path().join(&sheet)).unwrap(),
        sheet_before
    );
    let graph = graph_of(&artist_graph(), &job).unwrap();
    let load_key = prompt(&graph, "load_key");
    assert!(
        load_key.contains(
            "Say in the brief that .pw-animation/old/key.png is the picture as it is now, \
             enlarged 256 times: each square is one pixel of the real picture, so keep the \
             squares' grid."
        ),
        "{load_key}"
    );
    // A frame beside the key pose this run redraws: only the frame is the
    // enlarged copy; the new key pose is the model's own.
    let load = prompt(&graph, "load_walk_2");
    assert!(
        load.contains(
            "Say in the brief that .pw-animation/old/walk-2.png is the picture as it is now, \
             enlarged 256 times"
        ),
        "{load}"
    );
    // A frame beside the key pose kept: both are.
    let copy = tempfile::tempdir().unwrap();
    let job = change_of((root.path(), copy.path()), &knight, (Some("walk"), None));
    let graph = graph_of(&artist_graph(), &job).unwrap();
    let load = prompt(&graph, "load_walk_2");
    assert!(
        load.contains(
            "Say in the brief that .pw-animation/old/walk-2.png and .pw-animation/key.png are \
             the pictures as they are now, enlarged 256 times: each square is one pixel of the \
             real picture, so keep the squares' grid."
        ),
        "{load}"
    );
    // The job's own brief says so too.
    assert!(job.brief().contains("enlarged 256 times"));
}

/// The load step of walk frame 2 in a change of the knight's walk alone,
/// its key pose kept, PolyWright having staged what `enlarged` records.
fn kept_walk_2(enlarged: &[(&str, u32)]) -> String {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    let mut job = change_of((root.path(), copy.path()), &knight, (Some("walk"), None));
    job.enlarged = enlarged
        .iter()
        .map(|(file, by)| ((*file).to_owned(), *by))
        .collect();
    let graph = graph_of(&artist_graph(), &job).unwrap();
    prompt(&graph, "load_walk_2")
}

#[test]
fn a_key_pose_at_a_model_s_size_beside_48_pixel_frames_names_only_the_frame_enlarged() {
    // The key pose went as it is, so it is not recorded; the frames 21
    // times.
    let load = kept_walk_2(&[
        (".pw-animation/old/walk-1.png", 21),
        (".pw-animation/old/walk-2.png", 21),
    ]);
    assert!(
        load.contains(
            " Say in the brief that .pw-animation/old/walk-2.png is the picture as it is now, \
             enlarged 21 times: each square is one pixel of the real picture, so keep the \
             squares' grid."
        ),
        "{load}"
    );
    assert!(!load.contains("walk-1.png"), "{load}");
    assert!(!load.contains("key.png is"), "{load}");
    assert!(!load.contains("key.png are"), "{load}");
}

#[test]
fn a_32_pixel_key_pose_beside_48_pixel_frames_is_said_at_each_one_s_factor() {
    let load = kept_walk_2(&[
        (".pw-animation/key.png", 32),
        (".pw-animation/old/walk-2.png", 21),
    ]);
    assert!(
        load.contains(
            " Say in the brief that .pw-animation/old/walk-2.png is the picture as it is now, \
             enlarged 21 times"
        ),
        "{load}"
    );
    assert!(
        load.contains(
            " Say in the brief that .pw-animation/key.png is the picture as it is now, \
             enlarged 32 times"
        ),
        "{load}"
    );
}

#[test]
fn a_change_of_a_part_whose_key_pose_is_gone_draws_from_its_first_frame_or_its_own() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    std::fs::remove_file(root.path().join("art/heroes/knight/sprite-key.png")).unwrap();
    let job = change_of((root.path(), copy.path()), &knight, (None, None));
    assert_eq!((job.key, job.key_missing), (KeyPose::Draw, true));
    let seeded = std::fs::read(copy.path().join(AnimationJob::had_key())).unwrap();
    let first = std::fs::read(copy.path().join(AnimationJob::had("idle", 1))).unwrap();
    assert_eq!(seeded, first);
    // Narrowed: nothing is drawn from nothing; each frame from its own.
    let copy = tempfile::tempdir().unwrap();
    let job = change_of((root.path(), copy.path()), &knight, (Some("walk"), None));
    assert_eq!((job.key, job.key_missing), (KeyPose::Keep, true));
    assert_eq!(
        staged_in(copy.path()),
        ["old/walk-1.png", "old/walk-2.png", "old/walk-3.png"]
    );
}

/// The knight's index in `root`, its walk given a fourth cell beyond the
/// sheet, which holds three.
fn a_fourth_walk_frame(root: &Path) {
    let path = root.join("art/heroes/knight/sprite.json");
    let mut index: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let walk = index["states"][1]["frames"].as_array_mut().unwrap();
    walk.push(json!({"x": 12, "y": 4}));
    std::fs::write(&path, index.to_string()).unwrap();
}

#[test]
fn a_change_whose_pictures_can_t_all_be_staged_never_starts() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    a_fourth_walk_frame(root.path());
    let args = asking(None, None);
    let refused = prepared(
        (root.path(), copy.path()),
        (&animator("hero"), &args),
        Some(&knight),
    );
    assert_eq!(
        refused.unwrap_err(),
        "`hero/knight`'s `sprite` can't be changed as it stands: its files don't hold walk \
         frame 4, so there is nothing to redraw from. Nothing ran: have it made again first, or \
         change only the states whose frames it holds, named in `state`."
    );
    assert!(staged_in(copy.path()).is_empty());
    // A part with no key pose whose first frame is gone has nothing to
    // draw its new key pose from.
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    std::fs::remove_file(root.path().join("art/heroes/knight/sprite-key.png")).unwrap();
    std::fs::remove_file(root.path().join("art/heroes/knight/sprite.png")).unwrap();
    let refused = prepared(
        (root.path(), copy.path()),
        (&animator("hero"), &args),
        Some(&knight),
    );
    let refused = refused.unwrap_err();
    assert!(
        refused.contains("idle frame 1, which its new key pose is drawn from, idle frame 1"),
        "{refused}"
    );
    // A staging folder that can't be written: refused, and nothing left
    // a run could start from.
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    std::fs::write(copy.path().join(STAGING), "in the way").unwrap();
    let refused = prepared(
        (root.path(), copy.path()),
        (&animator("hero"), &args),
        Some(&knight),
    );
    let refused = refused.unwrap_err();
    assert!(
        refused.starts_with("PolyWright couldn't stage its key pose for the change of"),
        "{refused}"
    );
    assert!(refused.ends_with("so nothing ran."), "{refused}");
    assert_eq!(pictured(".pw-animation/key.png"), "its key pose");
    assert_eq!(pictured(".pw-animation/old/walk-3.png"), "walk frame 3");
    assert_eq!(pictured(".pw-animation/old/key.png"), "its key pose");
}

#[test]
fn a_change_with_no_part_to_change_is_refused_with_its_own_reason() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    let at = (root.path(), copy.path());
    let hero = animator("hero");
    let refuse = |args: &DispatchArgs, knight: Option<&ItemRecord>| {
        prepared(at, (&hero, args), knight).unwrap_err()
    };
    // No item named.
    assert_eq!(
        refuse(&asking(None, None), None),
        "A change of what an animated part has names the item whose part it changes: give it \
         in `target` (as kind/id), with its part in `slot`. Nothing ran."
    );
    // A slot that isn't animated, or an item of a kind the agent animates
    // no part of.
    let mut icon = asking(None, None);
    icon.slot = Some("icon".to_owned());
    assert_eq!(
        refuse(&icon, Some(&knight)),
        "`hero-animator` makes no animated part of `hero/knight` in `icon`: `change` is for an \
         animated part, whose frames it redraws, so it doesn't apply here. Nothing ran."
    );
    let shot = item("shot/opening");
    let mut other = asking(None, None);
    other.slot = None;
    assert!(
        refuse(&other, Some(&shot))
            .starts_with("`hero-animator` makes no animated part of `shot/opening`:")
    );
    // Files whose index can't be read.
    std::fs::write(
        root.path().join("art/heroes/knight/sprite.json"),
        "not json",
    )
    .unwrap();
    assert_eq!(
        refuse(&asking(None, None), Some(&knight)),
        "`hero/knight`'s `sprite` has files, but its index can't be read, so PolyWright can't \
         tell which picture is which frame to change it: it has to be made again first, by the \
         agent that makes it. Nothing ran."
    );
    // Nothing yet: the one case to make it, without `change`.
    let bare = item("hero/knight");
    assert_eq!(
        refuse(&asking(None, None), Some(&bare)),
        "the part has no frames to change yet: make it, without `change`"
    );
    assert!(staged_in(copy.path()).is_empty());
}

#[test]
fn a_change_of_a_part_that_breaks_its_contract_is_refused_as_the_editor_s_is() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut knight, _) = knight_sheet(root.path(), [0, 0, 255, 255]);
    // The item's spec now asks for a walk of four; the part has three.
    knight.fields.insert(
        "states".to_owned(),
        json!([{"name": "idle", "frames": 2}, {"name": "walk", "frames": 4}]),
    );
    let args = asking(None, None);
    let refused = prepared(
        (root.path(), copy.path()),
        (&animator("hero"), &args),
        Some(&knight),
    );
    let refused = refused.unwrap_err();
    assert!(
        refused.starts_with("`hero/knight`'s `sprite` doesn't hold to its contract as it stands ("),
        "{refused}"
    );
    assert!(
        refused.ends_with(
            "so it can't be changed: it has to be made again, or have its missing frames drawn, \
             first, by the agent that makes it. Nothing ran."
        ),
        "{refused}"
    );
    assert!(staged_in(copy.path()).is_empty());
}
