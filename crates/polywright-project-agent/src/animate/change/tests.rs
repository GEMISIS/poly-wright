//! A change of what an animated part has: whether it runs, what is
//! staged for it, and the graph it runs on.

use std::path::Path;

use polywright_backend::tools::DispatchArgs;
use polywright_core::item::ItemRecord;
use polywright_core::kind::animation::job::AnimationAsk;
use polywright_core::specialist::ProjectSpecialist;
use serde_json::json;

use super::super::prepare;
use super::*;
use crate::tests::animation::{animated_kinds, animator, knight_sheet};
use crate::tests::kinds::{handing, item};
use serde_json::Value;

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
