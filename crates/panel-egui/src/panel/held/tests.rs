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

/// What content of a natural `height` needs.
fn fixed(height: f32) -> Need {
    Need::fixed(height)
}

#[test]
fn a_need_grows_and_never_shrinks_for_its_subject_at_its_width() {
    let mut held = BTreeMap::new();
    let one = || Some("command/check".to_owned());
    // The first measurement is taken; more is taken, less is not.
    assert_eq!(
        need(&mut held, "check", one(), 300.0, fixed(60.0)),
        fixed(60.0)
    );
    assert_eq!(
        need(&mut held, "check", one(), 300.0, fixed(180.0)),
        fixed(180.0)
    );
    assert_eq!(
        need(&mut held, "check", one(), 300.0, fixed(70.0)),
        fixed(180.0)
    );
    // A hair's width of difference is the same pane.
    assert_eq!(
        need(&mut held, "check", one(), 300.4, fixed(10.0)),
        fixed(180.0)
    );
    // Another width is measured afresh, and held.
    assert_eq!(
        need(&mut held, "check", one(), 240.0, fixed(90.0)),
        fixed(90.0)
    );
    assert_eq!(
        need(&mut held, "check", one(), 240.0, fixed(70.0)),
        fixed(90.0)
    );
    // A view that starts to grow (a list that got its items) afresh.
    let grows = Need {
        least: 40.0,
        grows: true,
    };
    assert_eq!(need(&mut held, "check", one(), 240.0, grows), grows);
    // Another subject (the selection moved) is measured afresh.
    let other = || Some("command/lint".to_owned());
    assert_eq!(
        need(&mut held, "check", other(), 240.0, fixed(30.0)),
        fixed(30.0)
    );
    // Each instance has its own.
    assert_eq!(
        need(&mut held, "lint", other(), 240.0, fixed(40.0)),
        fixed(40.0)
    );
    assert_eq!(held.len(), 2);
}

#[test]
fn a_pending_slice_holds_nothing_and_lets_go_of_what_was_held() {
    let mut held = BTreeMap::new();
    let one = || Some("command/check".to_owned());
    assert_eq!(
        need(&mut held, "check", one(), 300.0, fixed(160.0)),
        fixed(160.0)
    );
    // Pending (the model changed and the slice is on its way): what it
    // draws now (a spinner) counts as it is, and the hold is dropped, so
    // the slice that comes is measured afresh.
    assert_eq!(
        need(&mut held, "check", None, 300.0, fixed(24.0)),
        fixed(24.0)
    );
    assert!(held.is_empty());
    assert_eq!(
        need(&mut held, "check", one(), 300.0, fixed(150.0)),
        fixed(150.0)
    );
    assert_eq!(
        held["check"],
        Held {
            subject: "command/check".into(),
            width: 300.0,
            need: fixed(150.0)
        }
    );
}
