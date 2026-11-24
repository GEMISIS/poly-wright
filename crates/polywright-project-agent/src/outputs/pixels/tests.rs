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
