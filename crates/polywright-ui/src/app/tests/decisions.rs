//! The Decisions view: the ledger, newest first, with door badges.

use polywright_core::Event;
use polywright_core::decision::{DecidedBy, DecisionCategory, DecisionStatus, Door};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands};
use crate::tests::fixtures::decision;
use crate::views::decisions::{EMPTY, INTRO, when};

#[test]
fn an_empty_ledger_says_so() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.show("Decisions");
    assert!(rig.has_label(INTRO));
    assert!(rig.has_label(EMPTY));
}

#[test]
fn the_ledger_shows_its_loading_state() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.click("Decisions");
    assert!(rig.has_label("Loading the ledger..."));
    rig.emit(Event::Decisions(Vec::new()));
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label(EMPTY));
}

#[test]
fn each_decision_shows_its_door_category_status_author_and_undo() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    let mut asked = decision("d2", "Theme source", 120);
    asked.door = Door::OneWay;
    asked.category = DecisionCategory::Architecture;
    asked.decided_by = DecidedBy::User;
    asked.status = DecisionStatus::Rejected;
    asked.rationale = String::new();
    asked.revert = None;
    rig.emit(Event::Decisions(vec![
        decision("d1", "Accent color", 60),
        asked.clone(),
    ]));
    rig.show("Decisions");
    assert!(rig.has_label("One-way door"));
    assert!(rig.has_label("Two-way door"));
    assert!(rig.has_label("Architecture"));
    assert!(rig.has_label("Design"));
    assert!(rig.has_label("Rejected"));
    assert!(rig.has_label("Accepted"));
    assert!(rig.has_label("Decided by you"));
    assert!(rig.has_label("Assumed by the Project Agent"));
    assert_eq!(rig.label_count("Choice: Keep it"), 2);
    assert_eq!(
        rig.label_count("Easy to change."),
        1,
        "only one has a reason"
    );
    assert_eq!(rig.label_count("To undo: Ask for another"), 1);
    assert_eq!(when(&asked), "1970-01-01 00:02 UTC");
    assert!(rig.has_label("1970-01-01 00:01 UTC"));
}
