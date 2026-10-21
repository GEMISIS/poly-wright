//! Mending a panel file that isn't JSON: exact edits, at most two rounds,
//! with the parser's error and the text around it; a builder's broken
//! panel mended before it is checked.

use std::cell::RefCell;

use polywright_core::panel::PanelStorage;
use serde_json::json;

use super::*;
use crate::tests::designer::put;
use crate::tests::support::{Rig, reply};

/// The Spells panel's slip: a missing `]` before the next member.
const BROKEN: &str =
    r#"{"pipeui": 1, "tests": [{"expect": {"name": "New spell"}}, "inputs": {"click": 1}}"#;

#[test]
fn edits_apply_only_where_they_are_exact_and_once() {
    let edits = [Edit {
        old: "b".to_owned(),
        new: "c".to_owned(),
    }];
    assert_eq!(apply("abd", &edits).as_deref(), Some("acd"));
    assert_eq!(apply("abb", &edits), None, "twice");
    assert_eq!(apply("ad", &edits), None, "nowhere");
    let empty = [Edit {
        old: String::new(),
        new: "x".to_owned(),
    }];
    assert_eq!(apply("ad", &empty), None);
    assert_eq!(
        edits_of("Here: [{\"old\": \"a\", \"new\": \"b\"}] done")
            .unwrap()
            .len(),
        1
    );
    assert!(edits_of("none").is_none());
    assert!(edits_of("] [").is_none());
    assert!(edits_of("[ never closed").is_none());
}

#[test]
fn the_ask_holds_the_exact_error_and_the_text_around_it() {
    let error = serde_json::from_str::<serde_json::Value>(BROKEN).unwrap_err();
    let asked = asking(BROKEN, &error);
    assert!(asked.contains("expected `,` or `]`"), "{asked}");
    assert!(asked.contains("A comma is missing"), "{asked}");
    assert!(asked.contains(r#""inputs": {"click": 1}"#), "{asked}");
    let long = format!("[{}\n,,]", " ".repeat(5_000));
    let error = serde_json::from_str::<serde_json::Value>(&long).unwrap_err();
    let asked = asking(&long, &error);
    assert!(asked.contains("(characters 3502 to 5005)"), "{asked}");
}

#[test]
fn a_file_is_mended_in_at_most_two_rounds() {
    let fixed = r#"[{"old": "}}, \"inputs\"", "new": "}}], \"inputs\""}]"#;
    let asked = RefCell::new(Vec::new());
    let ask = |request: String| {
        asked.borrow_mut().push(request);
        Some(fixed.to_owned())
    };
    let mended = mend(BROKEN, &ask).unwrap();
    assert!(
        serde_json::from_str::<serde_json::Value>(&mended).is_ok(),
        "{mended}"
    );
    assert_eq!(asked.borrow().len(), 1);
    // A first edit that leaves it broken gets a second round.
    let half = r#"[{"old": "\"pipeui\": 1,", "new": "\"pipeui\": 1, "}]"#;
    let answers = RefCell::new(vec![fixed.to_owned(), half.to_owned()]);
    let ask = |_: String| answers.borrow_mut().pop();
    assert!(mend(BROKEN, &ask).is_some());
    // Two rounds that never fix it, an answer with no edits, edits that
    // don't apply, and no answer all give up.
    assert!(mend(BROKEN, &|_| Some(half.to_owned())).is_none());
    assert!(mend(BROKEN, &|_| Some("I can't.".to_owned())).is_none());
    assert!(
        mend(BROKEN, &|_| Some(
            r#"[{"old": "zzz", "new": ""}]"#.to_owned()
        ))
        .is_none()
    );
    assert!(mend(BROKEN, &|_| None).is_none());
    assert!(mend("{}", &|_| None).is_none(), "nothing to mend");
}

#[test]
fn a_builder_s_broken_panel_file_is_mended_before_it_is_checked() {
    let fixed = r#"[{"old": "}}, \"inputs\"", "new": "}}], \"inputs\""}]"#;
    // Its reply carries a reasoning item beside its text.
    let reasoned = crate::tests::support::Step {
        gate: crate::tests::support::Gate::Open,
        events: Vec::new(),
        outcome: crate::tests::support::outcome(
            vec![
                TurnItem::Opaque {
                    item: json!({"type": "reasoning"}),
                },
                TurnItem::Agent {
                    text: fixed.to_owned(),
                },
            ],
            polywright_backend::StopReason::EndTurn,
        ),
    };
    let unit = Rig::new(vec![reasoned, reply("no")]).unit();
    let work = tempfile::tempdir().unwrap();
    let at = PanelAt::own(work.path(), PanelStorage::Committed);
    // No file, or a file that parses, asks nothing.
    assert!(!unit.service.mend_panel(&at, "spells"));
    put(
        work.path(),
        &at.file("spells"),
        &json!({"pipeui": 1}).to_string(),
    );
    assert!(!unit.service.mend_panel(&at, "spells"));
    assert_eq!(unit.rig.reasoner.request_count(), 0);
    put(work.path(), &at.file("spells"), BROKEN);
    assert!(unit.service.mend_panel(&at, "spells"));
    let text = at.text("spells").unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&text).is_ok());
    let asked = unit.rig.reasoner.requests();
    assert_eq!(asked[0].instructions, MEND);
    // One Muse can't mend is left as it is.
    put(work.path(), &at.file("spells"), BROKEN);
    assert!(!unit.service.mend_panel(&at, "spells"));
    assert_eq!(at.text("spells").as_deref(), Some(BROKEN));
}

#[test]
fn a_mended_file_that_can_t_be_written_back_stays_refused() {
    let fixed = r#"[{"old": "}}, \"inputs\"", "new": "}}], \"inputs\""}]"#;
    let unit = Rig::new(vec![reply(fixed)]).unit();
    let work = tempfile::tempdir().unwrap();
    put(work.path(), "broken.json", BROKEN);
    let at = PanelAt {
        work: work.path(),
        storage: PanelStorage::Committed,
        path: Some("broken.json"),
    };
    let file = work.path().join("broken.json");
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();
    assert!(!unit.service.mend_panel(&at, "spells"));
}
