//! The picture review: its contact sheet, its answer, and its one round.

use std::sync::atomic::Ordering;

use polywright_backend::ReasonerError;
use serde_json::json;

use super::*;
use crate::mend::{Failure, RepairDiff};
use crate::tests::kinds::key;
use crate::tests::support::*;

fn cell(pointer: &str, label: &str, color: [u8; 4]) -> Cell {
    Cell {
        pointer: pointer.to_owned(),
        label: label.to_owned(),
        picture: RgbaImage::from_pixel(16, 16, Rgba(color)),
    }
}

fn rows() -> Vec<Vec<Cell>> {
    vec![
        vec![
            cell("/drawn/frames/idle/1", "idle frame 1", [200, 30, 30, 255]),
            cell("/drawn/frames/idle/2", "idle frame 2", [0, 0, 0, 0]),
        ],
        vec![cell(
            "/drawn/frames/run/1",
            "run frame 1",
            [30, 30, 200, 255],
        )],
    ]
}

const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
const GUTTER: Rgba<u8> = Rgba([64, 64, 64, 255]);

#[test]
fn the_contact_sheet_shows_each_picture_enlarged_under_its_number() {
    let sheet = contact_sheet(&rows());
    // Two pictures across and two rows, each 16 pixels enlarged 8 times.
    assert_eq!(sheet.dimensions(), (8 + 2 * 136, 8 + 2 * 158));
    // A picture's own color, and mid grey where it draws nothing.
    assert_eq!(sheet.get_pixel(8, 30), &Rgba([200, 30, 30, 255]));
    assert_eq!(
        sheet.get_pixel(8 + 136 + 127, 30 + 127),
        &Rgba([128, 128, 128, 255])
    );
    assert_eq!(sheet.get_pixel(8, 30 + 158), &Rgba([30, 30, 200, 255]));
    // The second row's second place holds nothing.
    assert_eq!(sheet.get_pixel(8 + 136, 30 + 158), &GUTTER);
    // The number 1 over the first: its top is its middle square alone.
    assert_eq!(sheet.get_pixel(8, 8), &GUTTER);
    assert_eq!(sheet.get_pixel(11, 8), &WHITE);
    // 2 over the second and 3 over the third: each top is three squares.
    assert_eq!(sheet.get_pixel(8 + 136, 8), &WHITE);
    assert_eq!(sheet.get_pixel(8, 8 + 158), &WHITE);
    // Ten pictures in a row: the tenth's number has two digits.
    let ten: Vec<Cell> = (0..10).map(|_| cell("", "", [0, 0, 0, 0])).collect();
    let sheet = contact_sheet(&[ten]);
    let (left, top) = (8 + 9 * 136, 8);
    assert_eq!(sheet.get_pixel(left + 3, top), &WHITE);
    assert_eq!(sheet.get_pixel(left + 12, top), &WHITE);
    assert_eq!(sheet.get_pixel(left + 12 + 3, top + 3), &GUTTER);
    // A picture larger than the size shown is shown as it is.
    let large = Cell {
        picture: RgbaImage::new(200, 100),
        ..cell("", "", [0; 4])
    };
    assert_eq!(contact_sheet(&[vec![large]]).dimensions(), (216, 238));
    // No pictures, a sheet all the same.
    assert_eq!(contact_sheet(&[]).dimensions(), (144, 166));
}

#[test]
fn a_review_s_problems_are_findings_on_the_pictures_they_name() {
    let rows = rows();
    let cells: Vec<&Cell> = rows.iter().flatten().collect();
    let review = json!({"problems": [
        {"picture": 3, "problem": " A second slime is fused to its side; draw one slime. "},
        {"picture": 1, "problem": "The cloak is blue; draw it red."},
        // Said twice of one picture, of a picture there is none of, and
        // saying nothing.
        {"picture": 3, "problem": "Again."},
        {"picture": 0, "problem": "Nowhere."},
        {"picture": 9, "problem": "Nowhere."},
        {"picture": 2, "problem": "  "},
    ]});
    let found = findings(&review, &cells).unwrap();
    assert_eq!(
        found,
        [
            ContractError::new(
                "/drawn/frames/run/1",
                REVIEWED,
                "run frame 1: A second slime is fused to its side; draw one slime."
            )
            .fix(
                "draw run frame 1 again so this is put right: A second slime is fused to its \
                 side; draw one slime."
            ),
            ContractError::new(
                "/drawn/frames/idle/1",
                REVIEWED,
                "idle frame 1: The cloak is blue; draw it red."
            )
            .fix("draw idle frame 1 again so this is put right: The cloak is blue; draw it red."),
        ]
    );
    assert_eq!(findings(&json!({"problems": []}), &cells).unwrap(), []);
    assert_eq!(findings(&json!({}), &cells).unwrap(), []);
    let wrong = findings(&json!({"problems": "none"}), &cells).unwrap_err();
    assert!(
        wrong.starts_with("the review didn't hold to its fields:"),
        "{wrong}"
    );
}

/// A part on the repairs ledger, each attempt found lacking what `found`
/// says: by the review, or by measuring.
fn repair(found: &[bool]) -> Repair {
    let failure = |reviewed: &bool| Failure {
        task: TaskId("task_1".to_owned()),
        diffs: vec![RepairDiff {
            check: "sprite_animation@1 /drawn/frames/run/1".to_owned(),
            expected: match reviewed {
                true => REVIEWED.to_owned(),
                false => "one size".to_owned(),
            },
            found: "wrong".to_owned(),
            repair_hint: "draw it again".to_owned(),
            file: None,
            params: Vec::new(),
            off: None,
        }],
        late: false,
    };
    Repair {
        item: key("hero/knight"),
        slot: "sprite".to_owned(),
        agent: "animator".to_owned(),
        asked: "Animate a knight".to_owned(),
        failures: found.iter().map(failure).collect(),
        repairs: Vec::new(),
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    }
}

#[test]
fn the_review_gets_one_round_of_repair() {
    // Found wrong by the review: its repair is owed a review too.
    assert!(owed(&repair(&[true])));
    assert!(!spent(&repair(&[true])));
    // Still wrong after the repair it asked for: its round is spent.
    assert!(spent(&repair(&[true, true])));
    assert!(spent(&repair(&[true, false, true])));
    // What was measured alone is no review's; nor is nothing.
    assert!(!owed(&repair(&[true, false])));
    assert!(!spent(&repair(&[true, false])));
    assert!(!spent(&repair(&[false, true])));
    assert!(!owed(&repair(&[])));
    assert!(!spent(&repair(&[])));
}

fn review(unit: &Unit) -> Result<Vec<ContractError>, String> {
    let task = TaskId("task_1".to_owned());
    let what = "The frames of hero/knight's sprite.";
    unit.service
        .review_sheet(&task, &rows(), (what, " A knight in a red cloak. "))
}

#[test]
fn a_review_is_one_call_to_a_model_that_reads_pictures_answered_by_its_tool() {
    let problem = json!({"problems": [{"picture": 2, "problem": "It is empty; draw the knight."}]});
    let unit = Rig::new(vec![calls(vec![call("c1", SUBMIT_REVIEW, problem)])]).unit();
    let found = review(&unit).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].pointer, "/drawn/frames/idle/2");
    let asked = unit.rig.reasoner.requests();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].instructions, RUBRIC);
    assert_eq!(asked[0].tools.len(), 1);
    assert_eq!(asked[0].tools[0].name, SUBMIT_REVIEW);
    assert_eq!(
        asked[0].tools[0].parameters["properties"]["problems"]["items"]["properties"]["picture"]["maximum"],
        3
    );
    let TurnItem::User { text, parts } = &asked[0].history[0] else {
        panic!("a user turn");
    };
    assert_eq!(
        text,
        "The frames of hero/knight's sprite.\n\nWhat was asked for:\nA knight in a red \
         cloak.\n\nThe pictures, by the number over each:\n1: idle frame 1\n2: idle frame 2\n3: \
         run frame 1"
    );
    // The one picture it is sent is the contact sheet, read by its hash.
    assert_eq!(parts.len(), 1);
    let leviath_core::mime::PartBody::Stored(stored) = &parts[0].body else {
        panic!("a stored picture");
    };
    let bytes = asked[0].blobs.fetch(stored).unwrap();
    let sheet = image::load_from_memory(&bytes).unwrap().to_rgba8();
    assert_eq!(sheet, contact_sheet(&rows()));
    let mut other = stored.clone();
    other.sha256 = "0".repeat(64);
    assert!(asked[0].blobs.fetch(&other).is_none());
}

#[test]
fn a_review_that_can_t_be_had_says_why() {
    // The model fails; it answers in words alone; and it never answers.
    let unit = Rig::new(vec![
        fails(ReasonerError::Protocol("no such model".to_owned())),
        reply("They look fine to me."),
        Step {
            gate: Gate::Cancel,
            ..reply("late")
        },
    ])
    .unit();
    let failed = review(&unit).unwrap_err();
    assert!(
        failed.starts_with("the model that reads pictures failed:"),
        "{failed}"
    );
    assert_eq!(
        review(&unit).unwrap_err(),
        "the model that reads pictures gave no review"
    );
    unit.service.look_budget_ms.store(20, Ordering::SeqCst);
    assert_eq!(
        review(&unit).unwrap_err(),
        "no model that reads pictures answered in time"
    );
    assert!(unit.rig.reasoner.requests()[2].cancel.is_cancelled());
}
