use panel_spec::Origin;
use serde_json::{Map, json};

use super::*;

#[test]
fn props_read_text_lists_and_numbers() {
    let mut map = Map::new();
    map.insert("a".into(), json!("text"));
    map.insert("list".into(), json!(["x", 3, "y"]));
    map.insert("n".into(), json!(2.5));
    let props = Props::new(&map);
    assert_eq!(props.str("a"), Some("text"));
    assert_eq!(props.str("n"), None);
    assert_eq!(props.strings("list"), ["x", "y"]);
    assert!(props.strings("a").is_empty());
    assert!(props.strings("missing").is_empty());
    assert_eq!(props.f64("n"), Some(2.5));
    assert_eq!(props.f64("a"), None);
}

#[test]
fn a_response_is_idle_until_the_user_does_something() {
    assert!(ViewResponse::default().is_idle());
    let clicked = ViewResponse {
        clicked: Some("k/a".into()),
        ..ViewResponse::default()
    };
    assert!(!clicked.is_idle());
}

#[test]
fn mutations_come_from_the_panel_by_id() {
    assert_eq!(panel_origin("brand"), Origin::Panel { id: "brand".into() });
}
