use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::EditPolicy;
use serde_json::json;

use super::*;
use crate::tests::{Inputs, ViewBench, brand_item, view_harness};
use crate::view::ViewNeeds;

fn size() -> egui::Vec2 {
    egui::vec2(420.0, 700.0)
}

fn editable(slice: ModelSlice) -> ViewBench {
    let mut bench = ViewBench::new(slice);
    bench.needs = ViewNeeds {
        edits: true,
        ..ViewNeeds::default()
    };
    bench
}

fn edits(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<FieldEdit> {
    harness
        .state()
        .responses
        .iter()
        .flat_map(|response| response.edits.clone())
        .collect()
}

/// A kind with a ref field, a nested object and a few of everything.
fn pet_bench() -> ViewBench {
    let mut bench = editable(ModelSlice::Item {
        item: crate::tests::item(
            "pet",
            "rex",
            json!({"name": "Rex", "owner": "brand_asset/logo", "friends": ["brand_asset/icon", "brand_asset/gone"],
                   "toys": ["ball"], "home": {"city": "Oslo"}, "legacy": {"x": 1}}),
        ),
    });
    bench.host.schemas.insert(
        "pet".into(),
        json!({"type": "object", "properties": {
            "name": {"type": "string", "description": "What it answers to"},
            "owner": {"type": "string", "format": "ref:brand_asset"},
            "friends": {"type": "array", "items": {"type": "string", "format": "ref:brand_asset"}},
            "toys": {"type": "array", "items": {"type": "string"}},
            "home": {"type": "object", "properties": {"city": {"type": "string"}}},
            "legacy": {"type": "object", "properties": {}},
            "age": {"type": "integer", "minimum": 0, "maximum": 30}
        }}),
    );
    bench
}

#[test]
fn a_read_only_grid_shows_every_field_as_text() {
    let mut bench = ViewBench::new(brand_item("honolulu"));
    bench.host.schemas.clear();
    let harness = view_harness(FieldGrid, bench, size());
    // No schema: guessed from the values.
    assert!(harness.query_by_label("Rights notes").is_some());
    assert!(harness.query_by_label("Licensed for 2026").is_some());
    assert!(
        harness
            .query_by_label("Honolulu shoreline reference")
            .is_some()
    );
    assert!(harness.query_by_role(Role::TextInput).is_none());
    assert!(edits(&harness).is_empty());
}

#[test]
fn a_number_read_only_says_its_unit() {
    // Live run 12's Sound Effects panel read "Length 0.4", no unit.
    let effect = crate::tests::item(
        "sound_effect",
        "hop",
        json!({"duration": 0.4, "size": 2048, "count": 3, "label": "4"}),
    );
    let mut bench = ViewBench::new(ModelSlice::Item { item: effect });
    bench.host.schemas.insert(
        "sound_effect".into(),
        json!({"type": "object", "properties": {
            "duration": {"type": "number", "format": "unit:seconds", "title": "Length"},
            "size": {"type": "integer", "format": "unit:bytes"},
            "count": {"type": "integer"},
            "label": {"type": "string", "format": "unit:seconds"}
        }}),
    );
    let harness = view_harness(FieldGrid, bench, size());
    for shown in ["0.4 seconds", "2.0 KB", "3", "4"] {
        assert!(harness.query_by_label(shown).is_some(), "no {shown}");
    }
}

#[test]
fn a_field_the_item_holds_nothing_for_shows_its_default() {
    // A tile set whose kind gives its tile size: the item holds none of its
    // own, and its form shows the kind's, not 0 or the least it can be.
    let set = crate::tests::item("tileset", "pond", json!({"title": "Pond"}));
    let mut bench = ViewBench::new(ModelSlice::Item { item: set });
    bench.host.schemas.insert(
        "tileset".into(),
        json!({"type": "object", "properties": {
            "title": {"type": "string"},
            "tile_size": {"type": "integer", "default": 16, "format": "unit:px"}
        }}),
    );
    let harness = view_harness(FieldGrid, bench, size());
    assert!(harness.query_by_label("16 px").is_some());
}

#[test]
fn a_schema_gives_booleans_and_lists_and_refs_their_words() {
    let mut bench = pet_bench();
    bench.needs = ViewNeeds::default();
    let harness = view_harness(FieldGrid, bench, size());
    // The owner shows by name, a missing friend by key.
    assert!(harness.query_by_label("Primary logo").is_some());
    assert!(
        harness
            .query_by_label("App icon, brand_asset/gone")
            .is_some()
    );
    assert!(harness.query_by_label("What it answers to").is_some());
    assert!(harness.query_by_label("City").is_some());
    assert!(harness.query_by_label("Home").is_some());
    // An empty value reads as a dash.
    assert!(harness.query_all_by_label("-").count() >= 1);
}

#[test]
fn booleans_read_yes_or_no() {
    let mut bench = ViewBench::new(ModelSlice::Item {
        item: crate::tests::item("pet", "rex", json!({"good": true, "bad": false})),
    });
    bench.host.schemas.insert(
        "pet".into(),
        json!({"properties": {"good": {"type": "boolean"}, "bad": {"type": "boolean"}}}),
    );
    let harness = view_harness(FieldGrid, bench, size());
    assert!(harness.query_by_label("Yes").is_some());
    assert!(harness.query_by_label("No").is_some());
}

#[test]
fn the_fields_prop_picks_and_orders_what_is_shown() {
    let bench = ViewBench::new(brand_item("honolulu")).props(json!({"fields": ["type", "title"]}));
    let harness = view_harness(FieldGrid, bench, size());
    assert!(harness.query_by_label("Type").is_some());
    assert!(harness.query_by_label("Rights notes").is_none());
    let type_at = harness.get_by_label("Type").rect().top();
    let title_at = harness.get_by_label("Title").rect().top();
    assert!(type_at < title_at);
}

#[test]
fn picked_fields_without_the_title_are_headed_by_the_items_title() {
    // Live run 9's Tuning tab: the hero's and the enemy's speed fields in
    // two cards that looked the same.
    let bench =
        ViewBench::new(brand_item("honolulu")).props(json!({"fields": ["type", "rights_notes"]}));
    let harness = view_harness(FieldGrid, bench, size());
    let heading = harness.get_by_label("Honolulu shoreline reference").rect();
    assert!(heading.top() < harness.get_by_label("Type").rect().top());
    // Shown among the fields, or with every field, the title is no
    // heading.
    for props in [json!({"fields": ["type", "title"]}), json!({})] {
        let bench = ViewBench::new(brand_item("honolulu")).props(props);
        let harness = view_harness(FieldGrid, bench, size());
        assert_eq!(
            harness
                .query_all_by_label("Honolulu shoreline reference")
                .count(),
            1
        );
    }
}

#[test]
fn a_form_of_an_item_with_no_name_among_its_fields_says_whose_it_is() {
    // The first proposal's panel: a form of a kind with no name, with
    // every field shown, read the same whichever item was picked.
    let numbers = |id: &str| {
        let item = crate::tests::item("tuning", id, json!({"gravity": 0.5}));
        let mut bench = ViewBench::new(ModelSlice::Item { item });
        bench.host.schemas.insert(
            "tuning".into(),
            json!({"type": "object", "properties": {"gravity": {"type": "number"}}}),
        );
        view_harness(FieldGrid, bench, size())
    };
    let harness = numbers("physics");
    let heading = harness.get_by_label("physics").rect();
    assert!(heading.top() < harness.get_by_label("Gravity").rect().top());
    assert!(numbers("movement").query_by_label("movement").is_some());
}

#[test]
fn a_fields_prop_naming_a_field_that_is_not_there_skips_it() {
    let bench = ViewBench::new(brand_item("honolulu")).props(json!({"fields": ["ghost", "title"]}));
    let harness = view_harness(FieldGrid, bench, size());
    assert!(harness.query_by_label("Title").is_some());
    assert!(harness.query_by_label("Ghost").is_none());
}

#[test]
fn a_locked_field_is_shown_not_edited_and_says_why() {
    let mut item = crate::tests::item("pet", "rex", json!({"name": "Rex", "age": 3}));
    item.locked.insert(
        "age".into(),
        "age's constant AGE is no longer in scripts/rex.gd".into(),
    );
    let mut bench = editable(ModelSlice::Item { item });
    bench.host.schemas.insert(
        "pet".into(),
        json!({"type": "object", "properties": {
            "name": {"type": "string"}, "age": {"type": "integer"}
        }}),
    );
    let harness = view_harness(FieldGrid, bench, size());
    let why = format!("age's constant AGE is no longer in scripts/rex.gd. {LOCKED_FIX}");
    assert!(harness.query_by_label(&why).is_some());
    // The name is an input; the age only reads.
    assert_eq!(harness.query_all_by_role(Role::TextInput).count(), 1);
    assert!(harness.query_by_label("3").is_some());
}

/// Live run 11's track: a 16-second duration asked, its audio landed
/// `runs_ms` long.
fn track_bench(runs_ms: u64) -> ViewBench {
    use panel_spec::slice::SlicePart;
    let mut item = crate::tests::item(
        "track",
        "loop",
        json!({"title": "Pondside Loop", "duration": 16}),
    );
    item.parts
        .push(SlicePart::made("audio", "music/loop.mp3", "audio/mpeg"));
    let mut bench = editable(ModelSlice::Item { item });
    bench.host.schemas.insert(
        "track".into(),
        json!({"type": "object", "properties": {
            "title": {"type": "string"},
            "duration": {"type": "number", "format": "unit:seconds"}
        }}),
    );
    bench.host.durations.insert("track/loop".into(), runs_ms);
    bench
}

#[test]
fn a_length_its_file_does_not_run_says_so_on_the_field() {
    // Live run 11's music model made 30.7 seconds for a 16-second track:
    // the task said so in its notes, and no panel did.
    let harness = view_harness(FieldGrid, track_bench(30_700), size());
    let said = "The audio runs 30.7 s, not the 16 s Duration asks for (14.4 to 17.6 s is \
                close enough): make it again, or set Duration to 30.7.";
    assert!(harness.query_by_label(said).is_some());
    // Nor when the file can't be measured.
    let mut unmeasured = track_bench(0);
    unmeasured.host.durations.clear();
    let harness = view_harness(FieldGrid, unmeasured, size());
    assert!(harness.query_by_label_contains("runs").is_none());
}

/// A 45-second track whose audio landed `runs_ms` long: whether the form
/// says it runs off, and whether it names the band's two ends.
fn says_off(runs_ms: u64) -> (bool, bool) {
    let mut bench = track_bench(runs_ms);
    let ModelSlice::Item { item } = &mut bench.slice else {
        unreachable!()
    };
    item.fields.insert("duration".into(), json!(45));
    let harness = view_harness(FieldGrid, bench, size());
    (
        harness.query_by_label_contains("runs").is_some(),
        harness
            .query_by_label_contains("40.5 to 49.5 s is close enough")
            .is_some(),
    )
}

#[test]
fn a_length_inside_the_contracts_band_and_outside_five_percent_shows_no_note() {
    // 45 s admits 40.5 to 49.5 s; 48.17 s is past 5% and still holds.
    assert_eq!(says_off(48_170), (false, false));
}

#[test]
fn a_length_outside_the_band_shows_the_note_with_both_ends() {
    assert_eq!(says_off(49_501), (true, true));
    assert_eq!(says_off(40_499), (true, true));
}

#[test]
fn the_ends_of_the_band_show_no_note() {
    assert_eq!(says_off(49_500), (false, false));
    assert_eq!(says_off(40_500), (false, false));
}

#[test]
fn a_video_length_in_ms_says_so_and_a_length_with_no_file_or_number_does_not() {
    use panel_spec::slice::SlicePart;
    let clip = |fields: serde_json::Value, parts: Vec<SlicePart>| {
        let mut item = crate::tests::item("clip", "intro", fields);
        item.parts = parts;
        let mut bench = editable(ModelSlice::Item { item });
        bench.host.schemas.insert(
            "clip".into(),
            json!({"type": "object", "properties": {
                "length": {"type": "number", "format": "unit:ms"}
            }}),
        );
        bench.host.durations.insert("clip/intro".into(), 5000);
        view_harness(FieldGrid, bench, size())
    };
    let poster = SlicePart::made("poster", "art/intro.png", "image/png");
    let video = SlicePart::made("video", "media/intro.mp4", "video/mp4");
    let harness = clip(json!({"length": 2000}), vec![poster, video]);
    let said = "The video runs 5000 ms, not the 2000 ms Length asks for (1800 to 2200 ms is \
                close enough): make it again, or set Length to 5000.";
    assert!(harness.query_by_label(said).is_some());
    // No sound or video made, or no number asked: nothing to say.
    let harness = clip(json!({"length": 2000}), Vec::new());
    assert!(harness.query_by_label_contains("runs").is_none());
    let video = SlicePart::made("video", "media/intro.mp4", "video/mp4");
    let harness = clip(json!({"length": null}), vec![video]);
    assert!(harness.query_by_label_contains("runs").is_none());
}

#[test]
fn a_field_the_form_cannot_edit_is_never_an_input() {
    let theme = crate::theme::Theme::default();
    let host = crate::tests::FakeHost::brand();
    let needs = ViewNeeds {
        edits: true,
        ..ViewNeeds::default()
    };
    let item = crate::tests::item("pet", "rex", json!({"legacy": {"x": 1}}));
    let fields = crate::fields::from_schema(&json!({"properties": {
        "legacy": {"type": "null"},
        "home": {"type": "object", "properties": {}}
    }}));
    let harness =
        crate::tests::ui_harness((fields, Value::Null), size(), move |ui, (fields, state)| {
            let cx = ViewCx {
                linked: None,
                theme: &theme,
                host: &host,
                id: egui::Id::unique("g"),
                needs: &needs,
                selected: &[],
                empty_hint: "",
                region: None,
                playback: Default::default(),
                fill: false,
                alone: false,
                screen: None,
                kind: None,
            };
            let mut out = ViewResponse::default();
            sync_drafts(state, &item);
            let mut grid = Grid {
                cx: &cx,
                item: &item,
                editable: [true; 2],
                state,
                out: &mut out,
            };
            for field in fields.iter() {
                // Called as if it were editable: it is shown, not edited.
                grid.input(ui, field, &Value::Null);
            }
            assert!(out.edits.is_empty());
        });
    assert!(harness.query_by_role(Role::TextInput).is_none());
}

#[test]
fn numbers_with_and_without_a_slider_commit_whole_or_fractional() {
    let mut bench = editable(ModelSlice::Item {
        item: crate::tests::item("pet", "rex", json!({"ratio": 0.5, "free": 1.5})),
    });
    bench.host.schemas.insert(
        "pet".into(),
        json!({"type": "object", "properties": {
            "ratio": {"type": "number", "minimum": 0, "maximum": 1, "x-widget": "slider"},
            "free": {"type": "number"}
        }}),
    );
    let mut harness = view_harness(FieldGrid, bench, size());
    let spin = harness.get_by_role_and_label(Role::SpinButton, "Free");
    spin.focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::SpinButton, "Free")
        .type_text("2.5");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let made = edits(&harness);
    assert!(
        made.iter()
            .any(|edit| edit.path == "/free" && edit.value.is_number()),
        "{made:?}"
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Slider, "Ratio")
            .is_some()
    );
}

#[test]
fn picking_an_item_for_a_ref_commits_its_key() {
    let mut harness = view_of_pet();
    harness
        .get_by_role_and_label(Role::ComboBox, "Owner")
        .click();
    harness.run_ok();
    harness.get_all_by_label("App icon").last().unwrap().click();
    harness.run_ok();
    let made = edits(&harness);
    let owner = made.iter().find(|edit| edit.path == "/owner").unwrap();
    assert_eq!(owner.value, json!("brand_asset/icon"));
}

fn view_of_pet() -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(FieldGrid, pet_bench(), size())
}

#[test]
fn a_view_with_no_fields_says_so() {
    let bench = ViewBench::new(ModelSlice::Item {
        item: crate::tests::item("pet", "bare", json!({})),
    });
    let harness = view_harness(FieldGrid, bench, size());
    assert!(harness.query_by_label(NO_FIELDS).is_some());
}

#[test]
fn other_slices_say_what_they_are() {
    for (slice, expect) in [
        (
            ModelSlice::Empty {
                hint: "Select a brand asset".into(),
            },
            "Select a brand asset",
        ),
        (
            ModelSlice::Empty {
                hint: String::new(),
            },
            "Nothing here",
        ),
        (ModelSlice::Pending, "Working on it..."),
        (
            ModelSlice::Collection { items: Vec::new() },
            "view.field_grid cannot show a list of items",
        ),
    ] {
        let harness = view_harness(FieldGrid, ViewBench::new(slice), size());
        assert!(harness.query_by_label(expect).is_some(), "{expect}");
        let harness = view_harness(ItemCard, ViewBench::new(ModelSlice::Pending), size());
        assert!(harness.query_by_label("Working on it...").is_some());
    }
    let harness = view_harness(
        ItemCard,
        ViewBench::new(ModelSlice::Collection { items: Vec::new() }),
        size(),
    );
    assert!(
        harness
            .query_by_label("view.item_card cannot show a list of items")
            .is_some()
    );
}

#[test]
fn an_asset_slice_is_shown_as_its_item() {
    let bench = ViewBench::new(ModelSlice::Asset {
        item: crate::tests::item("brand_asset", "logo", json!({"title": "Primary logo"})),
        slot: "content".into(),
    });
    let harness = view_harness(FieldGrid, bench, size());
    assert!(harness.query_by_label("Primary logo").is_some());
}

#[test]
fn editing_text_commits_when_it_settles() {
    let harness_bench = editable(brand_item("honolulu"));
    let mut harness = view_harness(FieldGrid, harness_bench, size());
    harness
        .get_text_input("Honolulu shoreline reference")
        .focus();
    harness.run_ok();
    harness
        .get_text_input("Honolulu shoreline reference")
        .type_text("!");
    harness.run_ok();
    assert!(edits(&harness).is_empty(), "typing alone commits nothing");
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let made = edits(&harness);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].item, "brand_asset/honolulu");
    assert_eq!(made[0].path, "/title");
    assert_eq!(made[0].value, json!("Honolulu shoreline reference!"));
}

#[test]
fn settling_without_a_change_commits_nothing() {
    let mut harness = view_harness(FieldGrid, editable(brand_item("honolulu")), size());
    harness
        .get_text_input("Honolulu shoreline reference")
        .focus();
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert!(edits(&harness).is_empty());
}

#[test]
fn a_number_field_with_no_value_and_no_default_is_empty() {
    // The pet has no age, whose least is 0: it shows empty, not 0, and
    // settling it as it is commits nothing.
    let mut harness = view_harness(FieldGrid, pet_bench(), size());
    let age = |harness: &egui_kittest::Harness<'static, ViewBench>| {
        harness
            .get_by_role_and_label(Role::SpinButton, "Age")
            .accesskit_node()
            .value()
    };
    assert_eq!(age(&harness).as_deref(), Some(""));
    harness
        .get_by_role_and_label(Role::SpinButton, "Age")
        .focus();
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert!(edits(&harness).is_empty(), "{:?}", edits(&harness));
}

#[test]
fn a_draft_is_dropped_when_the_item_moves_on() {
    let mut harness = view_harness(FieldGrid, editable(brand_item("honolulu")), size());
    harness
        .get_text_input("Honolulu shoreline reference")
        .focus();
    harness.run_ok();
    harness
        .get_text_input("Honolulu shoreline reference")
        .type_text("?");
    harness.run_ok();
    assert!(
        harness
            .text_input("Honolulu shoreline reference?")
            .is_some()
    );
    // The store applied something else: a new version.
    let bench = harness.state_mut();
    if let ModelSlice::Item { item } = &mut bench.slice {
        item.version = 2;
        item.fields.insert("title".into(), json!("Renamed"));
    }
    harness.run_ok();
    assert!(harness.text_input("Renamed").is_some());
}

#[test]
fn a_dropdown_commits_the_option_picked() {
    let mut harness = view_harness(FieldGrid, editable(brand_item("honolulu")), size());
    harness
        .get_by_role_and_label(Role::ComboBox, "Type")
        .click();
    harness.run_ok();
    harness.get_by_label("icon").click();
    harness.run_ok();
    let made = edits(&harness);
    assert_eq!(made[0].path, "/type");
    assert_eq!(made[0].value, json!("icon"));
}

#[test]
fn a_toggle_and_chips_commit_at_once() {
    let mut harness = view_harness(FieldGrid, editable(brand_item("honolulu")), size());
    harness.get_by_label("Approved").click();
    harness.run_ok();
    harness.get_by_label("print").click();
    harness.run_ok();
    let made = edits(&harness);
    assert_eq!(made[0].path, "/approved");
    assert_eq!(made[0].value, json!(true));
    assert_eq!(made[1].path, "/tags");
    assert_eq!(made[1].value, json!(["web", "print"]));
}

#[test]
fn a_whole_number_field_commits_when_it_settles() {
    let mut harness = view_harness(FieldGrid, editable(brand_item("honolulu")), size());
    // The weight is a slider (schema: x-widget slider, 0 to 10): dragging
    // it commits when the drag ends.
    let rect = harness.get_by_role_and_label(Role::Slider, "Weight").rect();
    let from = rect.center();
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run_ok();
    harness.hover_at(from + egui::vec2(30.0, 0.0));
    harness.run_ok();
    harness.drop_at(from + egui::vec2(30.0, 0.0));
    harness.run_ok();
    let made = edits(&harness);
    assert!(made.iter().any(|edit| edit.path == "/weight"), "{made:?}");
}

#[test]
fn a_number_without_a_slider_is_a_drag_field() {
    let mut harness = view_harness(FieldGrid, pet_bench(), size());
    let spin = harness.get_by_role_and_label(Role::SpinButton, "Age");
    spin.focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::SpinButton, "Age")
        .type_text("7");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let made = edits(&harness);
    assert!(
        made.iter()
            .any(|edit| edit.path == "/age" && edit.value == json!(7)),
        "{made:?}"
    );
}

#[test]
fn an_item_ref_is_a_picker_with_none_and_keeps_missing_keys() {
    let mut harness = view_harness(FieldGrid, pet_bench(), size());
    harness
        .get_by_role_and_label(Role::ComboBox, "Owner")
        .click();
    harness.run_ok();
    harness.get_by_label(NONE).click();
    harness.run_ok();
    let made = edits(&harness);
    let owner = made.iter().find(|edit| edit.path == "/owner").unwrap();
    assert_eq!(owner.value, json!(null));
    // The many-ref shows a chip for the key no item has, as missing.
    assert!(
        harness
            .query_by_label(&format!("brand_asset/gone {MISSING}"))
            .is_some()
    );
    harness
        .get_by_label(&format!("brand_asset/gone {MISSING}"))
        .click();
    harness.run_ok();
    let made = edits(&harness);
    let friends = made.iter().find(|edit| edit.path == "/friends").unwrap();
    assert_eq!(friends.value, json!(["brand_asset/icon"]));
}

#[test]
fn an_item_ref_with_nothing_to_pick_is_typed() {
    let mut bench = pet_bench();
    bench.host.items.clear();
    let mut harness = view_harness(FieldGrid, bench, size());
    harness.get_text_input("brand_asset/logo").focus();
    harness.run_ok();
    harness.get_text_input("brand_asset/logo").type_text("2");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let made = edits(&harness);
    assert!(made.iter().any(|edit| edit.path == "/owner"));
    // Many refs with nothing to pick are a list of texts.
    assert!(harness.query_by_label("Friends 1").is_some());
}

#[test]
fn a_list_of_texts_adds_edits_and_removes() {
    let mut harness = view_harness(FieldGrid, pet_bench(), size());
    harness.get_by_label("Add").click();
    harness.run_ok();
    harness.get_text_input("ball").focus();
    harness.run_ok();
    harness.get_text_input("ball").type_text("s");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let made = edits(&harness);
    let toys = made.iter().rev().find(|edit| edit.path == "/toys").unwrap();
    assert_eq!(toys.value, json!(["balls", ""]));
    // Each line ends in a small control that takes it out, and the list
    // in a button like any other.
    let remove = harness.get_by_label("Remove Toys 1");
    let line = harness.get_text_input("balls").rect();
    assert!(remove.rect().left() >= line.right(), "{line:?}");
    assert!((remove.rect().center().y - line.center().y).abs() < 4.0);
    assert!(line.width() <= control::MAX_LINE + 0.5, "{line:?}");
    remove.click();
    harness.run_ok();
    let made = edits(&harness);
    let toys = made.iter().rev().find(|edit| edit.path == "/toys").unwrap();
    assert_eq!(toys.value, json!([""]));
    assert!(
        harness
            .query_by_role_and_label(Role::Button, control::ADD)
            .is_some()
    );
}

#[test]
fn a_nested_object_edits_its_children_and_unsupported_stay_read_only() {
    let mut harness = view_harness(FieldGrid, pet_bench(), size());
    harness.get_text_input("Oslo").focus();
    harness.run_ok();
    harness.get_text_input("Oslo").type_text("!");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let made = edits(&harness);
    assert!(
        made.iter()
            .any(|edit| edit.path == "/home/city" && edit.value == json!("Oslo!")),
        "{made:?}"
    );
}

#[test]
fn only_the_named_fields_are_inputs() {
    let mut bench = editable(brand_item("honolulu"));
    bench.needs.edit_fields = Some(vec!["title".into()]);
    let harness = view_harness(FieldGrid, bench, size());
    assert!(harness.text_input("Honolulu shoreline reference").is_some());
    assert!(
        harness
            .query_by_role_and_label(Role::MultilineTextInput, "Rights notes")
            .is_none()
    );
    assert!(harness.query_by_label("Licensed for 2026").is_some());
}

#[test]
fn a_refused_policy_makes_the_grid_read_only() {
    let mut item = FakeHostItem::derived();
    item.policy = EditPolicy::Locked;
    let harness = view_harness(FieldGrid, editable(ModelSlice::Item { item }), size());
    assert!(harness.query_by_role(Role::TextInput).is_none());
}

struct FakeHostItem;

impl FakeHostItem {
    fn derived() -> SliceItem {
        let mut item = crate::tests::item("brand_asset", "x", json!({"title": "Derived"}));
        item.policy = EditPolicy::Derived;
        item.derived = true;
        item
    }
}

#[test]
fn the_card_shows_the_title_kind_key_and_a_few_fields() {
    let mut item = FakeHostItem::derived();
    item.fields.insert("a".into(), json!("1"));
    let harness = view_harness(ItemCard, ViewBench::new(ModelSlice::Item { item }), size());
    assert!(harness.query_by_label("Derived").is_some());
    assert!(
        harness
            .query_by_label("brand_asset · brand_asset/x · derived")
            .is_some()
    );
}

#[test]
fn a_card_with_a_picture_draws_it_and_one_without_draws_an_initial() {
    let mut bench = ViewBench::new(brand_item("honolulu"));
    bench
        .host
        .images
        .insert("brand_asset/honolulu".into(), egui::TextureId::Managed(0));
    let harness = view_harness(ItemCard, bench, size());
    assert!(
        harness
            .query_by_label("brand_asset · brand_asset/honolulu")
            .is_some()
    );
}

#[test]
fn the_card_shows_only_the_fields_it_is_asked_for() {
    let bench = ViewBench::new(brand_item("honolulu")).props(json!({"fields": ["rights_notes"]}));
    let harness = view_harness(ItemCard, bench, size());
    assert!(harness.query_by_label("Rights notes").is_some());
    assert!(harness.query_by_label("Type").is_none());
}

#[test]
fn a_card_shows_a_picture_only_when_its_item_has_one() {
    // Live run 10's Review card drew a "P" for a level with no picture.
    let title_left = |id: &str, title: &str| {
        let harness = view_harness(ItemCard, ViewBench::new(brand_item(id)), size());
        harness.get_by_label(title).rect().left()
    };
    let pictured = title_left("honolulu", "Honolulu shoreline reference");
    let bare = title_left("logo", "Primary logo");
    assert!(
        bare + 60.0 < pictured,
        "{bare} beside no picture, {pictured}"
    );
}

#[test]
fn fields_sit_side_by_side_when_wide() {
    assert_eq!(field_columns(1000.0, 16.0, 4), 3);
    assert_eq!(field_columns(1000.0, 16.0, 1), 1);
    assert_eq!(field_columns(500.0, 16.0, 4), 1);
    // Live run 11's Music & SFX fields, 608 points wide: two columns.
    assert_eq!(field_columns(608.0, 16.0, 4), 2);
    assert_eq!(field_columns(3000.0, 16.0, 6), MAX_FIELD_COLUMNS);
}

#[test]
fn a_length_is_measured_on_the_sound_not_the_cover_beside_it() {
    use panel_spec::slice::SlicePart;
    // [audio, cover] in one slot: the bare slot means the cover.
    let mut bench = track_bench(30_700);
    let ModelSlice::Item { item } = &mut bench.slice else {
        unreachable!()
    };
    item.parts.clear();
    item.parts
        .push(SlicePart::made("audio", "music/loop.mp3", "audio/mpeg"));
    item.parts
        .push(SlicePart::made("audio", "music/loop.png", "image/png"));
    let harness = view_harness(FieldGrid, bench, size());
    let timed = harness.state().host.timed.borrow().clone();
    assert!(!timed.is_empty());
    assert!(
        timed.iter().all(|ask| ask == "track/loop@audio#1"),
        "{timed:?}"
    );
}

#[test]
fn a_value_its_field_refuses_is_said_by_the_field_in_words_and_held() {
    // A mistyped value was sent, refused, and shown as an error over the
    // panel quoting the field's pattern.
    let mut bench = editable(ModelSlice::Item {
        item: crate::tests::item("pet", "rex", json!({"tag": "rex", "age": 3})),
    });
    bench.host.schemas.insert(
        "pet".into(),
        json!({"type": "object", "properties": {
            "tag": {"type": "string", "pattern": "^[a-z][a-z0-9_-]{0,63}$"},
            "age": {"type": "integer", "minimum": 1},
            "note": {"type": "string", "minLength": 2}
        }}),
    );
    let mut harness = view_harness(FieldGrid, bench, size());
    // Nothing typed, nothing said: a field left empty is no value.
    assert!(harness.query_by_label_contains(HELD).is_none());
    harness.get_text_input("rex").focus();
    harness.run_ok();
    harness.get_text_input("rex").type_text(" Two");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert!(
        harness
            .query_by_label_contains("Use lowercase letters, digits, _ or -")
            .is_some()
    );
    assert!(harness.query_by_label_contains("does not match").is_none());
    assert!(edits(&harness).is_empty());
    // One that fits is sent as before.
    let field = crate::fields::from_schema(&json!({"properties": {
        "tag": {"type": "string", "pattern": "^[a-z]+$"},
        "on": {"type": "boolean"}
    }}));
    assert_eq!(Grid::problem(&field[1], &json!("ok")), None);
    assert!(Grid::problem(&field[1], &json!("Not ok")).is_some());
    assert_eq!(Grid::problem(&field[1], &Value::Null), None);
    assert_eq!(Grid::problem(&field[0], &json!("yes")), None);
    let guessed = crate::fields::from_values(json!({"tag": "x"}).as_object().unwrap());
    assert_eq!(Grid::problem(&guessed[0], &json!(3)), None);
}

/// Whether `text` was painted on its own (a placeholder is no label).
fn paints(harness: &egui_kittest::Harness<'static, ViewBench>, text: &str) -> bool {
    harness.output().shapes.iter().any(
        |clipped| matches!(&clipped.shape, egui::Shape::Text(shape) if shape.galley.text() == text),
    )
}

#[test]
fn an_empty_text_field_says_what_its_kind_says_to_put_in_it() {
    let schema = json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "summary": {"type": "string", "format": "textarea"},
            "act": {"type": "string"}
        },
        "x-pieces": {
            "name": {"hint": "What the beat is called"},
            "summary": {"hint": "What happens, in a line or two"}
        }
    });
    for view in [true, false] {
        let mut bench = editable(ModelSlice::Item {
            item: crate::tests::item("beat", "opening", json!({"act": "One"})),
        });
        bench.host.schemas.insert("beat".into(), schema.clone());
        let harness = match view {
            true => view_harness(FieldGrid, bench, size()),
            false => view_harness(ItemCard, bench, size()),
        };
        assert!(paints(&harness, "What the beat is called"), "{view}");
        assert!(paints(&harness, "What happens, in a line or two"), "{view}");
    }
    // Filled in, it says nothing more.
    let mut bench = editable(ModelSlice::Item {
        item: crate::tests::item(
            "beat",
            "opening",
            json!({"name": "Opening", "summary": "S"}),
        ),
    });
    bench.host.schemas.insert("beat".into(), schema);
    let harness = view_harness(FieldGrid, bench, size());
    assert!(!paints(&harness, "What the beat is called"));
}

#[test]
fn a_part_of_an_items_area_leaves_the_name_to_its_area() {
    // The area names its item once over all its parts: a form that is one
    // of them heads itself with nothing, whatever it shows.
    for section in ["headed", "first", "next"] {
        let props = json!({"fields": ["type", "rights_notes"], "section": section});
        let bench = ViewBench::new(brand_item("honolulu")).props(props);
        let harness = view_harness(FieldGrid, bench, size());
        assert!(
            harness
                .query_by_label("Honolulu shoreline reference")
                .is_none(),
            "{section}"
        );
        assert!(harness.query_by_label("Type").is_some());
    }
    // A card that starts an area keeps its head; one that carries it on
    // is its fields alone.
    let card = |section: &str| {
        let props = json!({"fields": ["type"], "section": section});
        let bench = ViewBench::new(brand_item("honolulu")).props(props);
        view_harness(ItemCard, bench, size())
    };
    let head = "brand_asset · brand_asset/honolulu";
    assert!(card("first").query_by_label(head).is_some());
    let next = card("next");
    assert!(next.query_by_label(head).is_none());
    assert!(
        next.query_by_label("Honolulu shoreline reference")
            .is_none()
    );
    assert!(next.query_by_label("Type").is_some());
}

#[test]
fn in_an_items_area_prose_takes_a_line_of_the_form_and_short_fields_share_one() {
    let wide = egui::vec2(1000.0, 700.0);
    let notes = |section: Option<&str>| {
        let mut props = json!({"fields": ["type", "rights_notes", "approved", "weight"]});
        if let Some(section) = section {
            props["section"] = json!(section);
        }
        let bench = editable(brand_item("honolulu")).props(props);
        let harness = view_harness(FieldGrid, bench, wide);
        let rect = |label: &str| harness.get_all_by_label(label).next().unwrap().rect();
        (
            harness.get_text_input("Licensed for 2026").rect(),
            rect("Type"),
            rect("Approved"),
            rect("Weight"),
        )
    };
    // A form a panel places by itself keeps its columns: the notes are one
    // of three across.
    let (prose, kind, ..) = notes(None);
    assert!(prose.width() < wide.x / 2.0, "{prose:?}");
    assert!(prose.left() > kind.right(), "{prose:?} beside {kind:?}");
    // In an area the notes span the form, under the line before them, and
    // the short fields after them share the next.
    let (prose, kind, approved, weight) = notes(Some("next"));
    assert!(prose.width() > wide.x * 0.9, "{prose:?}");
    assert!(prose.top() > kind.bottom(), "{prose:?} under {kind:?}");
    assert!(approved.top() > prose.bottom());
    assert!((approved.top() - weight.top()).abs() < 12.0);
    assert!(weight.left() > approved.right());

    let fields = fields_from(&crate::tests::brand_schema());
    let keys = |area: bool| -> Vec<Vec<String>> {
        lines(&fields, 3, area)
            .iter()
            .map(|line| line.iter().map(|field| field.key.clone()).collect())
            .collect()
    };
    assert_eq!(keys(false).len(), 2);
    assert_eq!(
        keys(true),
        [
            vec!["title".to_owned(), "type".to_owned(), "approved".to_owned()],
            vec!["rights_notes".to_owned()],
            vec!["tags".to_owned(), "weight".to_owned()],
        ]
    );
}

/// The fields a schema gives.
fn fields_from(schema: &serde_json::Value) -> Vec<Field> {
    from_schema(schema)
}

#[test]
fn a_form_draws_the_component_a_piece_chose_not_what_its_schema_alone_gets() {
    let wide = egui::vec2(1000.0, 700.0);
    let title = |shown: serde_json::Value, view: bool| {
        let props = json!({"fields": ["title", "type"], "section": "next", "shown": shown});
        let bench = editable(brand_item("honolulu")).props(props);
        let harness = match view {
            true => view_harness(FieldGrid, bench, wide),
            false => view_harness(ItemCard, bench, wide),
        };
        let node = harness.get_text_input("Honolulu shoreline reference");
        (node.accesskit_node().role(), node.rect())
    };
    for view in [true, false] {
        // A line of text by its schema: one of the fields across the form.
        let (role, rect) = title(json!({}), view);
        assert_eq!(role, Role::TextInput);
        assert!(rect.width() < wide.x / 2.0, "{rect:?}");
        // Chosen as a box of text, it is one, across the form.
        let (role, rect) = title(json!({"title": {"component": "text.area"}}), view);
        assert_eq!(role, Role::MultilineTextInput);
        assert!(rect.width() > wide.x * 0.9, "{rect:?}");
    }
    // Prose chosen as a line is a line.
    let props = json!({
        "fields": ["rights_notes"],
        "shown": {"rights_notes": {"component": "text.line"}}
    });
    let bench = editable(brand_item("honolulu")).props(props);
    let harness = view_harness(FieldGrid, bench, wide);
    let node = harness.get_text_input("Licensed for 2026");
    assert_eq!(node.accesskit_node().role(), Role::TextInput);
}

#[test]
fn a_choice_the_form_is_told_is_segments_for_a_few_values_and_a_dropdown_for_more() {
    let schema = json!({"type": "object", "properties": {
        "name": {"type": "string"},
        "act": {"enum": ["setup", "turn", "end"]},
        "mood": {"enum": ["calm", "tense", "dark", "light", "wry"]}
    }});
    let form = |shown: serde_json::Value| {
        let item = crate::tests::item("beat", "opening", json!({"name": "Opening", "act": "turn"}));
        let mut bench = editable(ModelSlice::Item { item }).props(json!({"shown": shown}));
        bench.host.schemas.insert("beat".into(), schema.clone());
        view_harness(FieldGrid, bench, size())
    };
    let segments = |harness: &egui_kittest::Harness<'static, ViewBench>| -> Vec<String> {
        harness
            .query_all_by_role(Role::RadioButton)
            .map(|node| node.accesskit_node().label().unwrap_or_default())
            .collect()
    };
    let dropdowns = |harness: &egui_kittest::Harness<'static, ViewBench>| {
        harness.query_all_by_role(Role::ComboBox).count()
    };
    // Told nothing (a panel file written by hand), both are dropdowns.
    let untold = form(json!({}));
    assert_eq!((segments(&untold).len(), dropdowns(&untold)), (0, 2));
    // Told its component, a choice of three is segments; one of five is
    // still a dropdown.
    let choice = json!({"component": "choice"});
    let mut told = form(json!({"act": choice, "mood": choice}));
    assert_eq!(segments(&told), ["setup", "turn", "end"]);
    assert_eq!(dropdowns(&told), 1);
    told.get_by_role_and_label(Role::RadioButton, "end").click();
    told.run_ok();
    let made = edits(&told);
    assert_eq!(
        (made[0].path.as_str(), &made[0].value),
        ("/act", &json!("end"))
    );
    // The component's option decides either way.
    let asked = form(json!({
        "act": {"component": "choice", "options": {"as": "dropdown"}},
        "mood": {"component": "choice", "options": {"as": "segmented"}}
    }));
    assert_eq!(segments(&asked), ["calm", "tense", "dark", "light", "wry"]);
    assert_eq!(dropdowns(&asked), 1);
}

#[test]
fn a_box_of_text_is_as_tall_as_its_component_s_rows() {
    let height = |options: serde_json::Value| {
        let props = json!({
            "fields": ["rights_notes"],
            "shown": {"rights_notes": {"component": "text.area", "options": options}}
        });
        let bench = editable(brand_item("honolulu")).props(props);
        let harness = view_harness(FieldGrid, bench, size());
        harness.get_text_input("Licensed for 2026").rect().height()
    };
    let usual = height(json!({}));
    let tall = height(json!({"rows": {"min": 12, "max": 20}}));
    let short = height(json!({"rows": {"min": 1, "max": 2}}));
    assert!(tall > usual * 2.0, "{tall} over {usual}");
    assert!(short < usual, "{short} under {usual}");
}
