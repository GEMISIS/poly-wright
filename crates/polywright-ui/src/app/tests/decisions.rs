//! The Decisions page: the ledger, those that need the user first, with
//! door tags.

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
    assert!(rig.has_label("No decisions yet"));
    assert!(rig.has_label(EMPTY));
}

#[test]
fn the_ledger_shows_its_loading_state() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.show("Decisions");
    assert!(!rig.has_label(EMPTY), "skeletons while it loads");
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
    let mut pending = decision("d3", "Which database", 180);
    pending.status = DecisionStatus::Pending;
    rig.emit(Event::Decisions(vec![
        decision("d1", "Accent color", 60),
        asked.clone(),
        pending,
    ]));
    rig.show("Decisions");
    assert!(rig.has_label("NEEDS YOU"));
    assert!(rig.has_label("RECENT"));
    assert!(rig.has_label("one-way door"));
    assert_eq!(rig.label_count("two-way door"), 2);
    assert!(rig.has_label("architecture"));
    assert!(rig.has_label("rejected"));
    assert!(rig.has_label("accepted"));
    assert!(rig.has_label("pending"));
    assert!(rig.has_label("Decided by you"));
    assert_eq!(rig.label_count("Choice: Keep it"), 3);
    assert_eq!(rig.label_count("Easy to change."), 2, "one has no reason");
    assert_eq!(rig.label_count("To undo: Ask for another"), 2);
    assert_eq!(when(&asked), "1970-01-01 00:02 UTC");
    assert!(rig.has_label("1970-01-01 00:01 UTC"));
    assert_eq!(rig.nav_value("Decisions"), "3", "the nav counts them");
}

#[test]
fn only_recent_decisions_skip_the_needs_you_group() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Decisions(vec![decision("d1", "Accent color", 60)]));
    rig.show("Decisions");
    assert!(!rig.has_label("NEEDS YOU"));
    assert!(rig.has_label("RECENT"));
}
