use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, view_harness};
use crate::views::TextDoc;

/// Lyrics: each line as written, with a blank line between verses kept.
fn lyrics(ui: &mut Ui, cx: &ViewCx<'_>, text: &str) {
    for line in text.lines() {
        ui.label(egui::RichText::new(format!("~ {line}")).color(cx.theme.text));
    }
}

#[test]
fn the_built_in_formats_are_the_ones_the_catalog_takes_markdown_first() {
    let built_in: Vec<&str> = BUILTIN.iter().map(|format| format.id).collect();
    assert_eq!(built_in, panel_spec::catalog::TEXT_FORMATS);
    assert_eq!(of(None).id, "markdown");
    assert_eq!(of(Some("plain")).said, "Plain text");
    assert!(of(Some("screenplay")).mono && !of(Some("markdown")).mono);
    // One nobody added reads as the default.
    assert_eq!(of(Some("hieroglyphs")).id, "markdown");
    assert!(named("hieroglyphs").is_none());
    for id in built_in {
        assert!(ids().contains(&id));
    }
}

#[test]
fn a_host_adds_a_format_and_a_document_is_read_in_it() {
    register(TextFormat {
        id: "lyrics",
        said: "Lyrics",
        mono: false,
        draw: lyrics,
    });
    // Added again, it is there once, as last added.
    register(TextFormat {
        id: "lyrics",
        said: "Song lyrics",
        mono: false,
        draw: lyrics,
    });
    assert_eq!(
        named("lyrics").map(|format| format.said),
        Some("Song lyrics")
    );
    assert_eq!(ids().iter().filter(|id| **id == "lyrics").count(), 1);
    assert_eq!(ids()[..3], panel_spec::catalog::TEXT_FORMATS);
    // One put in place of a built-in one (here, by the very same) is
    // still listed once, where the built-in one was.
    register(BUILTIN[1]);
    assert_eq!(ids()[..3], panel_spec::catalog::TEXT_FORMATS);
    assert_eq!(ids().iter().filter(|id| **id == "plain").count(), 1);
    assert_eq!(named("plain").map(|format| format.said), Some("Plain text"));

    let item = crate::tests::item("song", "tide", json!({"words": "Low tide\nHigh tide"}));
    let slice = panel_spec::slice::ModelSlice::Item { item };
    let bench = ViewBench::new(slice).props(json!({"field": "words", "format": "lyrics"}));
    let harness = view_harness(TextDoc, bench, egui::vec2(420.0, 300.0));
    assert!(harness.query_by_label("~ Low tide").is_some());
    assert!(harness.query_by_label("~ High tide").is_some());
}
