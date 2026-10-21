use std::sync::Arc;

use pipeui_core::driver::DriverEvent;
use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;

use super::*;

#[test]
fn a_sink_asks_unless_its_mode_says_change() {
    assert_eq!(SinkMode::of(Some("change")), SinkMode::Change);
    assert_eq!(SinkMode::of(Some("ask")), SinkMode::Ask);
    assert_eq!(SinkMode::of(Some("anything")), SinkMode::Ask);
    assert_eq!(SinkMode::of(None), SinkMode::Ask);
    assert_eq!(SinkMode::default(), SinkMode::Ask);
    let text = Payload::new(Mime::parse("text/plain").unwrap(), Arc::from(&b"hi"[..]));
    let event = DriverEvent::Agent {
        panel: "mock".to_owned(),
        node: "tell".to_owned(),
        message: text,
    };
    assert_eq!(delivered_mode(&event), SinkMode::Ask);
}

#[test]
fn a_change_request_is_framed_apart_from_a_question() {
    assert_eq!(
        sink_text(
            SinkMode::Ask,
            "App Preview",
            "app-preview",
            "tell",
            "Why grey?"
        ),
        "[panel \"App Preview\" · tell] Why grey?"
    );
    assert_eq!(
        sink_text(
            SinkMode::Change,
            "App Preview",
            "app-preview",
            "apply",
            "title: Calc"
        ),
        "[change request from panel \"App Preview\" (app-preview) · apply] title: Calc"
    );
}
