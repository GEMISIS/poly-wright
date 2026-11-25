use polywright_core::TaskId;

use super::*;
use crate::mend::{Failure, RepairDiff};
use crate::tests::kinds::key;

/// The storyboard frames two live runs kept, each scaled to 96x54: four of
/// a porch at dusk (2026-11-19), of which `porch-copy` came back as
/// `porch` again, and four of a foggy harbour (2026-11-24).
const FRAMES: [(&str, &[u8]); 8] = [
    ("porch", include_bytes!("fixtures/porch.png")),
    ("porch-copy", include_bytes!("fixtures/porch-copy.png")),
    (
        "porch-goodbye",
        include_bytes!("fixtures/porch-goodbye.png"),
    ),
    (
        "porch-first-light",
        include_bytes!("fixtures/porch-first-light.png"),
    ),
    ("fog-voice", include_bytes!("fixtures/fog-voice.png")),
    ("fog-lamps", include_bytes!("fixtures/fog-lamps.png")),
    ("fog-just-you", include_bytes!("fixtures/fog-just-you.png")),
    ("fog-friends", include_bytes!("fixtures/fog-friends.png")),
];

#[test]
fn the_frame_that_was_copied_is_its_sibling_again_and_no_other_pair_is() {
    let mut copies = Vec::new();
    for (at, (a, one)) in FRAMES.iter().enumerate() {
        for (b, other) in &FRAMES[at + 1..] {
            let differ = similar::difference(&scaled(one).unwrap(), &scaled(other).unwrap());
            match same_picture(one, other) {
                true => {
                    // The copied pair: a few pixels apart.
                    assert!(differ < 0.01, "{a} and {b}: {differ}");
                    copies.push((*a, *b));
                }
                // Every other pair is far over the floor, the frames of
                // one place and one evening among them.
                false => assert!(differ > 0.3, "{a} and {b}: {differ}"),
            }
        }
    }
    assert_eq!(copies, [("porch", "porch-copy")]);
    // A picture is itself, at any size it is kept.
    let porch = FRAMES[0].1;
    assert!(same_picture(porch, porch));
    let small = image::load_from_memory(porch).unwrap().thumbnail(48, 27);
    let mut bytes = Vec::new();
    small
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    assert!(same_picture(porch, &bytes));
    // What is no picture is never one drawn again.
    assert!(!same_picture(porch, b"not a picture"));
    assert!(!same_picture(b"not a picture", porch));
}

/// A repair of `frame/talk`'s picture whose attempts each came back with
/// `checks`, having sent `sent` repairs.
fn repair(checks: &[&str], sent: usize) -> Repair {
    let failure = |check: &&str| Failure {
        task: TaskId("task_0".to_owned()),
        diffs: vec![RepairDiff {
            check: (*check).to_owned(),
            expected: String::new(),
            found: String::new(),
            repair_hint: String::new(),
            file: None,
            params: Vec::new(),
            off: None,
        }],
        late: false,
    };
    Repair {
        item: key("frame/talk"),
        slot: "picture".to_owned(),
        agent: "artist".to_owned(),
        asked: "Draw it".to_owned(),
        failures: checks.iter().map(failure).collect(),
        repairs: (0..sent).map(|n| TaskId(format!("repair_{n}"))).collect(),
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    }
}

#[test]
fn a_picture_still_a_sibling_after_one_repair_is_not_sent_again() {
    let alike = "image@1 /drawn/alike";
    // Found for the first time: it is sent back.
    assert!(!spent(&repair(&[alike], 0)));
    // Still one after the repair: no second.
    assert!(spent(&repair(&[alike, alike], 1)));
    // A repair that came back wrong another way carries on as any does,
    // and a part never found is nothing.
    assert!(!spent(&repair(&[alike, "image@1 the whole file"], 1)));
    assert!(!spent(&repair(&[], 1)));
    let error = copied(&key("frame/talk"), "picture", &key("frame/porch"));
    assert_eq!(error.pointer, POINTER);
    assert_eq!(
        error.to_string(),
        "at /drawn/alike: expected a picture of its own, not one already made (frame/porch's \
         picture), found nearly the same picture as frame/porch's picture. draw frame/talk's \
         picture again from its own fields, as another picture than frame/porch's: frame/porch \
         shows what is already drawn"
    );
}
