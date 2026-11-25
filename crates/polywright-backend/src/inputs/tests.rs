//! Tests for typed input values, and for sending listed files to the
//! region their input binds.

use std::collections::BTreeMap;

use super::*;
use crate::AttachmentContent;

fn attachment(name: &str, region: Option<&str>) -> TaskAttachment {
    TaskAttachment {
        name: name.to_string(),
        content: AttachmentContent::Path(name.to_string()),
        mime: "image/png".to_string(),
        sha256: None,
        region: region.map(str::to_string),
        caption: None,
    }
}

#[test]
fn a_number_equals_another_bit_for_bit() {
    assert_eq!(InputValue::float(0.5), InputValue::Float(Real(0.5)));
    assert_ne!(InputValue::float(0.5), InputValue::float(0.25));
    // Not a number is still itself, so a request holding one compares.
    assert_eq!(Real(f64::NAN), Real(f64::NAN));
    assert_ne!(Real(0.0), Real(-0.0));
}

#[test]
fn a_value_names_the_attachments_it_carries_at_any_depth() {
    let whole = InputValue::File("hero.png".to_string());
    assert_eq!(whole.attachments(), ["hero.png"]);
    assert!(whole.listed_attachments().is_empty());
    let listed = InputValue::files(&["a.png", "b.png"]);
    assert_eq!(
        listed,
        InputValue::List(vec![
            InputValue::File("a.png".to_string()),
            InputValue::File("b.png".to_string()),
        ])
    );
    assert_eq!(listed.attachments(), ["a.png", "b.png"]);
    assert_eq!(listed.listed_attachments(), ["a.png", "b.png"]);
    let record = InputValue::record(&[
        ("pose", InputValue::File("pose.png".to_string())),
        ("note", InputValue::text("arms up")),
        ("index", InputValue::Int(2)),
    ]);
    assert_eq!(
        record,
        InputValue::Record(BTreeMap::from([
            ("index".to_string(), InputValue::Int(2)),
            ("note".to_string(), InputValue::Text("arms up".to_string())),
            ("pose".to_string(), InputValue::File("pose.png".to_string())),
        ]))
    );
    assert_eq!(
        InputValue::List(vec![record]).listed_attachments(),
        ["pose.png"]
    );
    for plain in [
        InputValue::text("words"),
        InputValue::Bool(true),
        InputValue::Choice("ink".to_string()),
        InputValue::Path("art/key.png".to_string()),
    ] {
        assert!(plain.attachments().is_empty(), "{plain:?}");
    }
}

#[test]
fn a_listed_file_is_sent_to_the_region_its_input_binds() {
    let inputs = [
        TaskInput::new("references", InputValue::files(&["a.png", "b.png"])),
        TaskInput::new("key_pose", InputValue::File("key.png".to_string())),
        TaskInput::new("loose", InputValue::files(&["c.png"])),
    ];
    assert_eq!(inputs[1].name, "key_pose");
    let regions = BTreeMap::from([
        ("references".to_string(), "refs".to_string()),
        ("key_pose".to_string(), "pose".to_string()),
    ]);
    let mut attachments = [
        attachment("a.png", None),
        attachment("b.png", Some("elsewhere")),
        attachment("key.png", None),
        attachment("c.png", None),
        attachment("unnamed.png", None),
    ];
    place_listed_files(&inputs, &regions, &mut attachments);
    let placed: Vec<Option<&str>> = attachments
        .iter()
        .map(|attachment| attachment.region.as_deref())
        .collect();
    assert_eq!(
        placed,
        [
            // Listed, and it named no region: its input's.
            Some("refs"),
            // It named its own.
            Some("elsewhere"),
            // An input's whole value: Leviath places it.
            None,
            // Its input binds no region.
            None,
            // No input names it.
            None,
        ]
    );
}
