use panel_spec::slice::ModelSlice;
use serde_json::json;

use super::*;
use crate::tests::item;

#[test]
fn a_slice_s_subject_is_what_it_shows_and_a_pending_one_has_none() {
    let one = item("command", "check", json!({}));
    assert_eq!(subject(&ModelSlice::Pending), None);
    assert_eq!(
        subject(&ModelSlice::Item { item: one.clone() }).as_deref(),
        Some("command/check")
    );
    assert_eq!(
        subject(&ModelSlice::Asset {
            item: one.clone(),
            slot: "log".into()
        })
        .as_deref(),
        Some("command/check#log")
    );
    assert_eq!(
        subject(&ModelSlice::Field {
            item: "command/check".into(),
            path: "/title".into(),
            value: json!("Check")
        })
        .as_deref(),
        Some("command/check/title")
    );
    assert_eq!(
        subject(&ModelSlice::Empty {
            hint: String::new()
        })
        .as_deref(),
        Some("empty")
    );
    assert_eq!(
        subject(&ModelSlice::Collection { items: vec![one] }).as_deref(),
        Some("collection")
    );
    assert_eq!(
        subject(&ModelSlice::Log {
            entries: Vec::new()
        })
        .as_deref(),
        Some("log")
    );
    assert_eq!(
        subject(&ModelSlice::Value { value: json!(1) }).as_deref(),
        Some("value")
    );
}

#[test]
fn what_a_view_drew_is_held_for_its_subject_at_its_width() {
    let mut held = BTreeMap::new();
    let one = || Some("command/check".to_owned());
    // The first measurement is taken and held: later growth is not.
    assert_eq!(drawn(&mut held, "check", one(), 300.0, 60.0), 60.0);
    assert_eq!(drawn(&mut held, "check", one(), 300.0, 180.0), 60.0);
    // A hair's width of difference is the same pane.
    assert_eq!(drawn(&mut held, "check", one(), 300.4, 180.0), 60.0);
    // Another width is measured afresh, and held.
    assert_eq!(drawn(&mut held, "check", one(), 240.0, 190.0), 190.0);
    assert_eq!(drawn(&mut held, "check", one(), 240.0, 70.0), 190.0);
    // Another subject (the selection moved) is measured afresh.
    let other = || Some("command/lint".to_owned());
    assert_eq!(drawn(&mut held, "check", other(), 240.0, 90.0), 90.0);
    assert_eq!(drawn(&mut held, "check", other(), 240.0, 10.0), 90.0);
    // Each instance has its own.
    assert_eq!(drawn(&mut held, "lint", other(), 240.0, 40.0), 40.0);
    assert_eq!(held.len(), 2);
}

#[test]
fn a_pending_slice_holds_nothing_and_lets_go_of_what_was_held() {
    let mut held = BTreeMap::new();
    let one = || Some("command/check".to_owned());
    assert_eq!(drawn(&mut held, "check", one(), 300.0, 60.0), 60.0);
    // Pending (the model changed and the slice is on its way): what it
    // draws now (a spinner) counts as it is, and the hold is dropped, so
    // the slice that comes is measured afresh.
    assert_eq!(drawn(&mut held, "check", None, 300.0, 24.0), 24.0);
    assert!(held.is_empty());
    assert_eq!(drawn(&mut held, "check", one(), 300.0, 150.0), 150.0);
    assert_eq!(
        held["check"],
        Held {
            subject: "command/check".into(),
            width: 300.0,
            drawn: 150.0
        }
    );
}
