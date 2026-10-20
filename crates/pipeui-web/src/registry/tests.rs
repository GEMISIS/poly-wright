use std::path::Path;

use pipeui_core::payload::{Payload, StreamEnd};
use serde_json::json;

use super::*;
use crate::page::{Port, file_ref};
use crate::tests::builtin_page;

fn video() -> WebPage {
    let mut page = builtin_page(Path::new("/p"), "v:a", "video");
    page.ports = Ports {
        accepts: vec![
            Port::new(
                "src",
                &["video/*", "application/vnd.pipeui.file-ref+json"],
                PortMode::Value,
            ),
            Port::new("seek", &["application/json"], PortMode::Event),
            Port::new("log", &["text/plain"], PortMode::Stream),
        ],
        emits: Vec::new(),
    };
    page.seeds = vec![("src".to_owned(), file_ref("a.mp4"))];
    page
}

#[test]
fn values_are_kept_for_the_replay_and_events_are_not() {
    let mut registry = Registry::new();
    let page = video();
    registry.sync(&[&page]);
    assert_eq!(
        registry.latest("v:a"),
        [("src".to_owned(), Signal::Value(file_ref("a.mp4")))]
    );
    let seek = Signal::Event(Payload::json(&json!(3)));
    assert_eq!(registry.offer("v:a", "seek", &seek), Ok(false));
    let newer = Signal::Value(file_ref("b.mp4"));
    assert_eq!(registry.offer("v:a", "src", &newer), Ok(false));
    assert_eq!(
        registry.offer("v:a", "log", &Signal::End(StreamEnd::default())),
        Ok(false)
    );
    assert_eq!(registry.latest("v:a"), [("src".to_owned(), newer.clone())]);
    registry.set_ready("v:a", true);
    assert!(registry.get("v:a").expect("entry").is_ready());
    assert_eq!(registry.offer("v:a", "seek", &seek), Ok(true));
    // The seed doesn't replace a newer value when the page syncs again.
    registry.sync(&[&page]);
    assert_eq!(registry.latest("v:a"), [("src".to_owned(), newer)]);
    assert_eq!((registry.next_seq(), registry.next_seq()), (1, 2));
}

#[test]
fn only_declared_ports_and_fitting_types_are_offered() {
    let mut registry = Registry::new();
    registry.sync(&[&video()]);
    let text = Signal::Value(Payload::text("x"));
    assert_eq!(
        registry.offer("v:b", "src", &text),
        Err("there is no web view \"v:b\"".to_owned())
    );
    assert_eq!(
        registry.offer("v:a", "rate", &text),
        Err("v:a accepts no port \"rate\"".to_owned())
    );
    assert_eq!(
        registry.offer("v:a", "src", &text),
        Err("v:a.src doesn't take text/plain".to_owned())
    );
    registry.set_ready("v:b", true);
    assert!(registry.latest("v:b").is_empty());
}

#[test]
fn entries_follow_the_pages() {
    let mut registry = Registry::new();
    let page = video();
    registry.sync(&[&page]);
    let mut fewer = page.clone();
    fewer.ports.accepts.retain(|port| port.name != "src");
    fewer.seeds.clear();
    registry.sync(&[&fewer]);
    assert!(
        registry.latest("v:a").is_empty(),
        "src is no longer accepted"
    );
    assert_eq!(
        registry.get("v:a").map(|entry| &entry.ports),
        Some(&fewer.ports)
    );
    registry.sync(&[]);
    assert_eq!(registry.get("v:a"), None);
}
