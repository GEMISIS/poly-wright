//! Findings made by measuring pictures, and the pictures they name.

use super::*;

fn diff(check: &str) -> RepairDiff {
    RepairDiff {
        check: check.to_owned(),
        expected: "one size".to_owned(),
        found: "too large".to_owned(),
        repair_hint: "draw it again".to_owned(),
        file: None,
        params: Vec::new(),
        off: None,
    }
}

#[test]
fn a_finding_about_a_frame_names_it_and_a_repair_s_check_is_read_back() {
    let found = oversized("run", 4, 1.62);
    assert_eq!(found.pointer, "/drawn/frames/run/4");
    assert_eq!(
        found.actual,
        "run frame 4 is 1.6 times too large for its cell at that scale"
    );
    assert!(found.fix.starts_with("draw run frame 4 again"));
    // A repair's check is its contract and the pointer.
    let check = format!("sprite_animation@1 {}", found.pointer);
    assert_eq!(frame_at(&check), Some(("run".to_owned(), 4)));
    assert_eq!(
        frame_at("/drawn/frames/wind-up/12"),
        Some(("wind-up".to_owned(), 12))
    );
    // Any other check is about no one frame.
    assert_eq!(frame_at("sprite_animation@1 /states/0/frames"), None);
    assert_eq!(frame_at("/drawn/frames/run"), None);
    assert_eq!(frame_at("/drawn/frames/run/four"), None);
}

#[test]
fn a_finding_about_a_picture_not_drawn_again_is_carried_as_it_was_said() {
    let last = [
        diff("sprite_animation@1 /drawn/frames/run/4"),
        diff("sprite_animation@1 /drawn/frames/run/5"),
        diff("sprite_animation@1 /states"),
    ];
    let carried = carried(&last, &|pointer| pointer == "/drawn/frames/run/5");
    assert_eq!(
        carried,
        [ContractError::new("/drawn/frames/run/4", "one size", "too large").fix("draw it again")]
    );
}

#[test]
fn a_frame_that_is_the_one_before_again_is_said_with_the_frame_it_repeats() {
    let found = still("idle", 3);
    assert_eq!(found.pointer, "/drawn/frames/idle/3");
    assert_eq!(found.actual, "idle frame 3 is the same picture as frame 2");
    assert_eq!(
        found.fix,
        "draw idle frame 3 again in its own pose, moved on from frame 2"
    );
}

#[test]
fn a_finding_about_a_tile_names_it_and_a_repair_s_pictures_are_read_from_its_checks() {
    assert_eq!(tile_pointer(7), "/drawn/tiles/7");
    assert_eq!(tile_at("tile_sheet@1 /drawn/tiles/7"), Some(7));
    assert_eq!(tile_at("tile_sheet@1 /drawn/tiles/seven"), None);
    assert_eq!(tile_at("tile_sheet@1 the whole file"), None);
    // A sprite's frames by state and number; a set's tiles under no state.
    let diffs = [
        diff("sprite_animation@1 /drawn/frames/run/4"),
        diff("sprite_animation@1 /states"),
        diff("tile_sheet@1 /drawn/tiles/2"),
    ];
    assert_eq!(redo(&diffs), [("run".to_owned(), 4), (String::new(), 2)]);
}
