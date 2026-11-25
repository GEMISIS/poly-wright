//! A repair that changed nothing on the same model ends the loop; one that
//! fixed part of it, failed differently or ran on another model carries on.

use super::{could_stall, same_diff};
use crate::mend::{Repair, RepairDiff};

#[test]
fn a_measured_problem_is_never_the_same_as_one_found_otherwise() {
    let found = RepairDiff {
        off: None,
        file: None,
        params: Vec::new(),
        check: "audio@1 /seconds".to_owned(),
        expected: "60 s".to_owned(),
        found: "30 s".to_owned(),
        repair_hint: String::new(),
    };
    let measured = RepairDiff {
        off: Some(panel_spec::contract::Off::Under),
        ..found.clone()
    };
    assert!(!same_diff(&found, &measured));
    assert!(same_diff(&found, &found));
}

#[test]
fn a_part_with_no_attempt_yet_never_stalls() {
    let repair = Repair {
        item: polywright_core::item::ItemKey::parse("fighter/knight").unwrap(),
        slot: "sprite".to_owned(),
        agent: "media-editor".to_owned(),
        asked: String::new(),
        failures: Vec::new(),
        repairs: Vec::new(),
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    };
    assert!(could_stall(&repair).is_none());
}

#[test]
fn a_reason_said_as_a_sentence_loses_its_own_full_stop() {
    let stop = crate::mend::Stop::from("Not started, so nothing was spent. ".to_owned());
    assert_eq!(stop.why, "Not started, so nothing was spent");
    assert_eq!(
        crate::mend::Stop::from("its task belongs to no conversation".to_owned()).why,
        "its task belongs to no conversation"
    );
}
