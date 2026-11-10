use egui_kittest::kittest::Queryable;
use panel_spec::{ErrorCode, PanelError, Where};
use serde_json::json;

use super::*;
use crate::tests::ui_harness;

#[test]
fn the_hint_names_what_to_select() {
    assert_eq!(
        select_hint("asset", Some("brand_asset")),
        "Select a brand asset"
    );
    assert_eq!(select_hint("level-tile", None), "Select a level tile");
    assert_eq!(select_hint("game.Sprite", None), "Select a game sprite");
    assert_eq!(select_hint("foe", Some("enemy")), "Select an enemy");
    assert_eq!(select_hint("enemy_type", None), "Select an enemy type");
}

#[test]
fn the_article_follows_the_first_sound() {
    for (noun, said) in [
        ("enemy", "an enemy"),
        ("item", "an item"),
        ("Asset", "an Asset"),
        ("outline", "an outline"),
        ("upgrade", "an upgrade"),
        ("unit", "a unit"),
        ("user", "a user"),
        ("one-shot", "a one-shot"),
        ("euro coin", "a euro coin"),
        ("sprite", "a sprite"),
        ("", "a "),
        ("uninstalled app", "an uninstalled app"),
        ("unused tile", "an unused tile"),
        ("useless thing", "a useless thing"),
        ("unicorn", "a unicorn"),
        ("ui element", "a ui element"),
        ("url", "a url"),
        ("api key", "an api key"),
        ("id", "an id"),
        ("html page", "an html page"),
        ("svg", "an svg"),
        ("npc", "an npc"),
        ("rpg level", "an rpg level"),
        ("hour", "an hour"),
        ("honest answer", "an honest answer"),
        ("heir", "an heir"),
        ("hero", "a hero"),
        ("hp bar", "an hp bar"),
        ("level", "a level"),
    ] {
        assert_eq!(with_article(noun), said);
    }
}

#[test]
fn every_slice_says_what_it_is_when_a_view_cannot_show_it() {
    let slices = [
        (
            ModelSlice::Empty {
                hint: String::new(),
            },
            "nothing",
        ),
        (ModelSlice::Pending, "a pending result"),
        (
            ModelSlice::Item {
                item: crate::tests::item("k", "a", json!({})),
            },
            "one item",
        ),
        (
            ModelSlice::Asset {
                item: crate::tests::item("k", "a", json!({})),
                slot: "s".into(),
            },
            "one item's file",
        ),
        (
            ModelSlice::Collection { items: Vec::new() },
            "a list of items",
        ),
        (
            ModelSlice::Field {
                item: "k/a".into(),
                path: "/x".into(),
                value: json!(1),
            },
            "one field",
        ),
        (
            ModelSlice::Log {
                entries: Vec::new(),
            },
            "log entries",
        ),
        (ModelSlice::Value { value: json!(1) }, "a value"),
    ];
    for (slice, what) in slices {
        let harness = ui_harness(slice, egui::vec2(400.0, 100.0), |ui, slice| {
            unsupported(ui, &Theme::default(), "view.x", slice);
        });
        assert!(
            harness
                .query_by_label(&format!("view.x cannot show {what}"))
                .is_some(),
            "{what}"
        );
    }
}

#[test]
fn empty_and_pending_slices_are_drawn_and_others_are_left_to_the_view() {
    for (slice, drew, text) in [
        (
            ModelSlice::Empty {
                hint: "Select one".into(),
            },
            true,
            Some("Select one"),
        ),
        (
            ModelSlice::Empty {
                hint: String::new(),
            },
            true,
            Some("Fallback"),
        ),
        (ModelSlice::Pending, true, Some(PENDING)),
        (ModelSlice::Value { value: json!(1) }, false, None),
    ] {
        let mut harness = ui_harness(
            (slice, false),
            egui::vec2(400.0, 100.0),
            |ui, (slice, did)| {
                *did = stateful(ui, &Theme::default(), slice, "Fallback");
            },
        );
        assert_eq!(harness.state().1, drew);
        if let Some(text) = text {
            assert!(harness.query_by_label(text).is_some(), "{text}");
        }
        harness.run_ok();
    }
}

#[test]
fn an_error_shows_its_code_message_expected_got_and_suggestions() {
    let error = PanelError::new(ErrorCode::UnknownComponent, "there is no view.tabel")
        .at(Where::new().panel("p"))
        .expected("a component")
        .actual("view.tabel")
        .suggest(["view.table"]);
    let harness = ui_harness(error, egui::vec2(500.0, 200.0), |ui, error| {
        self::error(ui, &Theme::default(), error);
    });
    assert!(
        harness
            .query_by_label("UnknownComponent: there is no view.tabel")
            .is_some()
    );
    assert!(harness.query_by_label("Expected a component").is_some());
    assert!(harness.query_by_label("Got view.tabel").is_some());
    assert!(harness.query_by_label("Try: view.table").is_some());
    // A bare one has only its message.
    let bare = PanelError::new(ErrorCode::SchemaViolation, "bad");
    let harness = ui_harness(bare, egui::vec2(500.0, 200.0), |ui, error| {
        self::error(ui, &Theme::default(), error);
    });
    assert!(harness.query_by_label("SchemaViolation: bad").is_some());
    assert!(harness.query_by_label_contains("Try:").is_none());
}
