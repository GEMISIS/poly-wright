use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::ModelSlice;
use serde_json::json;

use super::*;
use crate::tests::{Inputs, ViewBench, view_harness};
use crate::view::{FieldEdit, ViewNeeds};
use crate::views::form::FieldGrid;

type Harness = egui_kittest::Harness<'static, ViewBench>;

fn size() -> egui::Vec2 {
    egui::vec2(420.0, 700.0)
}

/// A launch: a day, a time, a color, a page, and a list of milestones with
/// one of each in its rows.
fn schema() -> Value {
    json!({"type": "object", "properties": {
        "name": {"type": "string"},
        "day": {"type": "string", "format": "date"},
        "at": {"type": "string", "format": "date-time"},
        "accent": {"type": "string", "format": "color"},
        "page": {"type": "string", "format": "uri"},
        "milestones": {"type": "array", "items": {"type": "object", "properties": {
            "due": {"type": "string", "format": "date"},
            "tint": {"type": "string", "format": "color"},
            "notes": {"type": "string", "format": "uri"}
        }}}
    }})
}

/// A launch holding `fields`, with its form editable when `edits`.
fn launch(fields: Value, edits: bool) -> ViewBench {
    let item = crate::tests::item("launch", "spring", fields);
    let mut bench = ViewBench::new(ModelSlice::Item { item });
    bench.needs = ViewNeeds {
        edits,
        ..ViewNeeds::default()
    };
    bench.host.schemas.insert("launch".into(), schema());
    bench
}

fn form(fields: Value, edits: bool) -> Harness {
    view_harness(FieldGrid, launch(fields, edits), size())
}

fn edits(harness: &Harness) -> Vec<FieldEdit> {
    harness
        .state()
        .responses
        .iter()
        .flat_map(|response| response.edits.clone())
        .collect()
}

fn paints(harness: &Harness, text: &str) -> bool {
    harness.output().shapes.iter().any(
        |clipped| matches!(&clipped.shape, egui::Shape::Text(shape) if shape.galley.text() == text),
    )
}

/// Type `more` after what the input holding `value` holds, and settle it.
fn type_into(harness: &mut Harness, value: &str, more: &str) {
    harness.get_text_input(value).focus();
    harness.run_ok();
    harness.get_text_input(value).type_text(more);
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
}

#[test]
fn an_empty_value_says_how_it_is_written_or_what_its_kind_says() {
    let harness = form(json!({"name": "Spring"}), true);
    for example in [DATE_HINT, MOMENT_HINT, COLOR_HINT, URL_HINT] {
        assert!(paints(&harness, example), "{example}");
    }
    // What its kind says to put in it comes first.
    let mut bench = launch(json!({"name": "Spring"}), true);
    let mut hinted = schema();
    hinted["x-pieces"] = json!({"day": {"hint": "The day it goes out"}});
    bench.host.schemas.insert("launch".into(), hinted);
    let harness = view_harness(FieldGrid, bench, size());
    assert!(paints(&harness, "The day it goes out"));
    assert!(!paints(&harness, DATE_HINT));
}

#[test]
fn a_date_typed_commits_when_it_is_one_and_is_held_with_what_is_wrong_when_not() {
    let mut harness = form(json!({"day": "2026-11-2"}), true);
    // What is stored and is no date stays in its box, with what is wrong.
    assert!(harness.text_input("2026-11-2").is_some());
    let wrong = "\"2026-11-2\" is not a date. Write it as year-month-day, like 2026-11-24.";
    assert!(harness.query_by_label(wrong).is_some());
    type_into(&mut harness, "2026-11-2", "4");
    let made = edits(&harness);
    assert_eq!(made.len(), 1);
    assert_eq!(
        (made[0].path.as_str(), &made[0].value),
        ("/day", &json!("2026-11-24"))
    );
    assert!(harness.query_by_label_contains("is not a date").is_none());

    // Typed wrong, nothing is sent: the field says so and keeps it.
    let mut harness = form(json!({"at": "2026-11-24T14:30"}), true);
    type_into(&mut harness, "2026-11-24T14:30", "x");
    assert!(edits(&harness).is_empty());
    assert!(harness.text_input("2026-11-24T14:30x").is_some());
    let held = "\"2026-11-24T14:30x\" is not a date and time. Write it like 2026-11-24T14:30. \
                It isn't saved until that's fixed.";
    assert!(harness.query_by_label(held).is_some());
}

#[test]
fn a_color_is_typed_as_hex_or_picked_from_its_swatch() {
    let mut harness = form(json!({"accent": "#3366c"}), true);
    assert!(harness.query_by_label_contains("is not a color").is_some());
    type_into(&mut harness, "#3366c", "c");
    let made = edits(&harness);
    assert_eq!(made.len(), 1);
    assert_eq!(
        (made[0].path.as_str(), &made[0].value),
        ("/accent", &json!("#3366cc"))
    );

    // The swatch opens a palette; a color pressed in it is committed at
    // once, and its hex value is in the box.
    let mut harness = form(json!({"accent": "#3366cc"}), true);
    let well = harness.get_by_label("Accent: pick a color");
    assert_eq!(well.accesskit_node().role(), Role::ColorWell);
    well.click();
    harness.run_ok();
    assert_eq!(palette().len(), PALETTE_HUES * (PALETTE_SHADES.len() + 1));
    let offered = crate::values::hex(palette()[PALETTE_HUES + 4]);
    harness.get_by_label(&offered).click();
    harness.run_ok();
    let made = edits(&harness);
    assert_eq!(made.len(), 1, "{made:?}");
    assert_eq!(made[0].value, json!(offered));
    assert!(harness.text_input(&offered).is_some());
    // The palette starts with black and ends its greys with white.
    assert_eq!(palette()[0], [0, 0, 0]);
    assert_eq!(palette()[PALETTE_HUES - 1], [255, 255, 255]);
}

#[test]
fn a_web_address_has_a_link_under_it_once_it_opens() {
    let mut harness = form(json!({"page": "example.org/launch"}), true);
    assert!(harness.query_by_label_contains(OPEN).is_none());
    assert!(
        harness
            .query_by_label_contains("is not a web address")
            .is_some()
    );
    let harness_two = form(json!({"page": "https://example.org/launch"}), true);
    let link = harness_two.get_by_label("Open example.org/launch");
    assert_eq!(link.accesskit_node().role(), Role::Link);
    // Typed, it commits as text does.
    type_into(&mut harness, "example.org/launch", "/");
    assert!(edits(&harness).is_empty());
    let mut harness = form(json!({"page": "https://example.org"}), true);
    type_into(&mut harness, "https://example.org", "/a");
    assert_eq!(edits(&harness)[0].value, json!("https://example.org/a"));
}

#[test]
fn read_only_a_date_reads_in_words_a_color_by_its_swatch_and_an_address_as_a_link() {
    let harness = form(
        json!({
            "name": "Spring",
            "day": "2026-11-24",
            "at": "2026-11-24T14:30Z",
            "accent": "#36c",
            "page": "https://example.org/launch/"
        }),
        false,
    );
    assert!(harness.query_by_label("24 Nov 2026").is_some());
    assert!(harness.query_by_label("24 Nov 2026, 14:30 UTC").is_some());
    assert!(harness.query_by_label("#3366cc").is_some());
    let link = harness.get_by_label("example.org/launch");
    assert_eq!(link.accesskit_node().role(), Role::Link);
    // The swatch is painted in the color.
    let blue = egui::Color32::from_rgb(0x33, 0x66, 0xcc);
    let swatch = harness
        .output()
        .shapes
        .iter()
        .any(|clipped| matches!(&clipped.shape, egui::Shape::Rect(rect) if rect.fill == blue));
    assert!(swatch);
}

#[test]
fn a_stored_value_that_is_none_is_shown_as_it_is_with_what_is_wrong() {
    let harness = form(
        json!({"day": "next week", "accent": "teal", "page": "example.org"}),
        false,
    );
    for (kept, wrong) in [
        (
            "next week",
            "\"next week\" is not a date. Write it as year-month-day, like 2026-11-24.",
        ),
        (
            "teal",
            "\"teal\" is not a color. Write it as #rrggbb, like #3366cc.",
        ),
        (
            "example.org",
            "\"example.org\" is not a web address. Start it with https://, http:// or mailto:.",
        ),
    ] {
        assert!(harness.query_by_label(kept).is_some(), "{kept}");
        assert!(harness.query_by_label(wrong).is_some(), "{wrong}");
    }
}

#[test]
fn in_a_row_each_is_typed_in_its_cell() {
    let rows = json!([
        {"due": "2026-11-24", "tint": "#3366cc", "notes": "https://example.org"},
        {"due": "soon", "tint": "teal", "notes": "example.org"}
    ]);
    let mut harness = form(json!({"milestones": rows}), true);
    // A cell is called by its column and row, whatever it holds.
    for name in ["Due 1", "Tint 1", "Notes 1", "Due 2", "Tint 2", "Notes 2"] {
        assert!(harness.query_by_label(name).is_some(), "{name}");
    }
    type_into(&mut harness, "soon", "er");
    let made = edits(&harness);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].value[1]["due"], json!("sooner"));
    assert_eq!(made[0].value[0]["tint"], json!("#3366cc"));
}

#[test]
fn a_swatch_is_a_square_of_its_color() {
    let harness = crate::tests::ui_harness((), size(), |ui, ()| {
        let response = swatch(ui, [10, 20, 30], SWATCH);
        assert_eq!(response.rect.size(), egui::vec2(SWATCH, SWATCH));
    });
    let dark = egui::Color32::from_rgb(10, 20, 30);
    assert!(
        harness
            .output()
            .shapes
            .iter()
            .any(|clipped| matches!(&clipped.shape, egui::Shape::Rect(rect) if rect.fill == dark))
    );
}
