use serde_json::json;

use super::*;

#[test]
fn sizes_parse_print_and_clamp() {
    let size = Size::parse("1280x720@2").unwrap();
    assert_eq!(size, Size::new(1280, 720, 2.0));
    assert_eq!(size.to_string(), "1280x720@2");
    assert_eq!(Size::new(1, 2, 1.5).to_string(), "1x2@1.5");
    assert_eq!(Size::parse("1280x720"), None);
    assert_eq!(Size::parse("1280@2"), None);
    assert_eq!(Size::parse("ax720@2"), None);
    assert_eq!(Size::parse("1x-1@2"), None);
    assert_eq!(Size::parse("1x1@z"), None);
    assert_eq!(Size::new(0, 9000, 0.0).clamped(), Size::new(1, 8192, 1.0));
    assert_eq!(Size::new(5, 5, f64::INFINITY).clamped().scale, 1.0);
}

#[test]
fn layouts_pack_rows() {
    let layout = Layout::new("file", Format::Rgba8, Size::new(10, 4, 1.0), 3);
    assert_eq!(
        (layout.stride, layout.slot_bytes, layout.file_bytes()),
        (40, 160, 480)
    );
}

#[test]
fn mimes_fall_into_classes() {
    assert_eq!(MimeClass::of("application/json"), MimeClass::Json);
    assert_eq!(
        MimeClass::of("application/vnd.pipeui.graph+json; v=1"),
        MimeClass::Json
    );
    assert_eq!(
        MimeClass::of(" text/plain ; charset=utf-8"),
        MimeClass::Text
    );
    assert_eq!(MimeClass::of("image/png"), MimeClass::Binary);
    for class in [MimeClass::Json, MimeClass::Text, MimeClass::Binary] {
        assert!(class.wire_form().contains('`'));
    }
}

#[test]
fn port_data_knows_its_class_and_size() {
    let json = PortData::Json(json!({"a": 1}));
    assert_eq!((json.class(), json.len()), (MimeClass::Json, 7));
    let text = PortData::Text("hé".to_owned());
    assert_eq!((text.class(), text.len()), (MimeClass::Text, 3));
    let bytes = PortData::Bytes(Vec::new());
    assert_eq!(bytes.class(), MimeClass::Binary);
    assert!(bytes.is_empty());
    assert!(!text.is_empty());
}

#[test]
fn the_default_timers_are_the_protocols() {
    let timing = Timing::default();
    assert_eq!(timing.hello, Duration::from_secs(2));
    assert_eq!(timing.stall, Duration::from_secs(5));
    assert_eq!(timing.resize, Duration::from_millis(50));
    assert_eq!(timing.emit, Duration::from_millis(10));
    assert_eq!(Hidden::default(), Hidden::Throttle);
}
