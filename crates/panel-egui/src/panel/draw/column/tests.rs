//! Tests for an item's area drawn as one column.

use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use panel_spec::arrange::{ArrangeAgent, ArrangeKind, ArrangeModel, Arrangement, compile};
use panel_spec::piece::{DataType, Piece, PieceSource};
use panel_spec::slice::{ModelSlice, PartStatus, SlicePart};
use panel_spec::{Catalog, presets::PresetLayers};
use serde_json::{Value, json};

use super::*;
use crate::registry::Registry;
use crate::tests::{Bench, FakeHost, Inputs, item, panel_harness, view_of};

/// The brand assets as an arrangement sees them: a title, a type, a
/// picture an agent makes, and notes.
fn model() -> ArrangeModel {
    let field = |name: &str, data: DataType| Piece::new(name, data, PieceSource::Field);
    let picture = DataType::File {
        accepts: vec!["image/*".to_owned()],
        many: false,
        contract: None,
        spec: serde_json::Map::new(),
    };
    let types = ["logo", "photo", "icon"].map(str::to_owned).to_vec();
    ArrangeModel {
        kinds: vec![ArrangeKind {
            id: "brand_asset".to_owned(),
            name: "Brand asset".to_owned(),
            pieces: vec![
                field("title", DataType::ShortText),
                field("type", DataType::Choice { values: types }),
                Piece::new("content", picture, PieceSource::Part),
                field("rights_notes", DataType::LongText),
            ],
            ..ArrangeKind::default()
        }],
        agents: vec![ArrangeAgent {
            id: "brand-asset-maker".to_owned(),
            name: "Brand Asset Maker".to_owned(),
            makes: vec![("brand_asset".to_owned(), "content".to_owned())],
            ..ArrangeAgent::default()
        }],
        commands: Vec::new(),
    }
}

/// A panel of the arrangement whose areas are `areas`, laid out as
/// `layout`, compiled against the brand assets.
fn arranged(layout: &str, areas: Value) -> PanelView {
    let arrangement: Arrangement = serde_json::from_value(json!({
        "id": "assets", "title": "Assets", "layout": layout, "areas": areas
    }))
    .unwrap();
    let spec = compile(&arrangement, &model()).unwrap();
    PanelView::new(
        spec,
        Arc::new(Catalog::builtin()),
        PresetLayers::builtin_ref(),
        Arc::new(Registry::builtin()),
        None,
    )
}

/// The assets' list beside the picked one's area, showing `show`.
fn beside_list(show: Value) -> PanelView {
    arranged(
        "columns",
        json!([{"list": "brand_asset", "as": "table"}, {"item": "brand_asset", "show": show}]),
    )
}

/// The usual window.
fn size() -> egui::Vec2 {
    egui::vec2(1100.0, 760.0)
}

/// How many labels say `text`.
fn said(harness: &Harness<'static, Bench>, text: &str) -> usize {
    harness.query_all_by_label(text).count()
}

/// A two-part area written by hand, its first part `first` (its component
/// and what follows it), over a form of the asset's tags.
fn by_hand(first: &str) -> String {
    format!(
        "panel_id: p\ntitle: P\nlayout: {{ split: {{ direction: vertical, ratio: 0.5, a: one, b: \
         two }} }}\nselections:\n  asset: {{ kind: brand_asset, default: first }}\ncomponents:\n  \
         - slot: one\n{first}  - slot: two\n    component: view.field_grid\n    bind: {{ item: \
         $asset }}\n    props: {{ fields: [tags], section: next }}\n"
    )
}

#[test]
fn nothing_picked_is_said_once_in_the_middle_of_the_card() {
    let mut host = FakeHost::brand();
    host.items.retain(|_, item| item.kind != "brand_asset");
    let show = json!(["type", "content", "rights_notes"]);
    let harness = panel_harness(beside_list(show), host, size());
    // Three parts, one line: no part says it again, and none offers its
    // button.
    assert_eq!(said(&harness, "Select a brand asset"), 1);
    assert!(harness.query_by_label("Generate picture").is_none());
    assert!(harness.query_by_label("Content").is_none());
    let line = harness.get_by_label("Select a brand asset").rect();
    assert!(
        (line.center().y - size().y / 2.0).abs() < 30.0,
        "the line is at {line:?} in a window {:?}",
        size()
    );
}

#[test]
fn an_area_still_working_says_so_once() {
    let mut host = FakeHost::brand();
    host.pending = true;
    // Two parts of an item the host is still reading.
    let part = "    component: view.field_grid\n    bind: { item: $asset }\n    props: { fields: \
                [type], section: first }\n";
    let waiting = by_hand(part).replace("$asset", "brand_asset/honolulu");
    let harness = panel_harness(view_of(&waiting, None), host, size());
    assert_eq!(said(&harness, states::PENDING), 1);
    // Nothing picked, alone on the panel: one line at the card's own
    // height, with no room to centre in.
    let mut host = FakeHost::brand();
    host.items.retain(|_, item| item.kind != "brand_asset");
    let show = json!(["type", "content", "rights_notes"]);
    let alone = arranged("columns", json!([{"item": "brand_asset", "show": show}]));
    let harness = panel_harness(alone, host, size());
    assert_eq!(said(&harness, "Select a brand asset"), 1);
    let line = harness.get_by_label("Select a brand asset").rect();
    assert!(line.top() < 80.0, "{line:?}");
}

#[test]
fn parts_bound_to_nothing_say_so_once_in_the_panels_words() {
    // Neither part is bound: each has nothing, and no hint of its own.
    let unbound = "panel_id: p\ntitle: P\nlayout: { split: { direction: vertical, ratio: 0.5, a: \
                   one, b: two } }\ncomponents:\n  - slot: one\n    component: view.field_grid\n    \
                   props: { section: first }\n  - slot: two\n    component: view.field_grid\n    \
                   props: { section: next }\n";
    let harness = panel_harness(view_of(unbound, None), FakeHost::brand(), size());
    assert_eq!(said(&harness, "Nothing to show yet"), 1);
}

#[test]
fn the_item_is_named_once_over_its_area() {
    let title = "Honolulu shoreline reference";
    // No part shows the title: it stands over the column, once.
    for view in [
        arranged(
            "columns",
            json!([{"item": "brand_asset", "show": ["type", "content", "rights_notes"]}, "live"]),
        ),
        arranged(
            "tabs",
            json!([{"item": "brand_asset", "show": ["type", "content", "rights_notes"]}, "live"]),
        ),
    ] {
        let harness = panel_harness(view, FakeHost::brand(), size());
        assert_eq!(said(&harness, title), 1);
        let name = harness.get_by_label(title).rect();
        // Over every part, and each surface under what it is called.
        let kind = harness.get_by_label("Type").rect();
        assert!(name.bottom() <= kind.top(), "{name:?} {kind:?}");
        assert_eq!(said(&harness, "Content"), 1);
        let caption = harness.get_by_label("Content").rect();
        let zoom = harness.get_by_label("Zoom in").rect();
        assert!(caption.bottom() < zoom.top(), "{caption:?} {zoom:?}");
        assert!(harness.text_input("Licensed for 2026").is_some());
    }
    // A form that shows the title names the item: nothing stands over it.
    let named = arranged(
        "columns",
        json!([{"item": "brand_asset", "show": ["title", "content", "type"]}, "live"]),
    );
    let harness = panel_harness(named, FakeHost::brand(), size());
    assert_eq!(said(&harness, title), 0);
    assert!(harness.text_input(title).is_some());
}

#[test]
fn a_headed_area_is_named_by_the_field_it_is_told_else_by_its_title() {
    let form = |title: &str| {
        by_hand(&format!(
            "    component: view.field_grid\n    bind: {{ item: $asset }}\n    props: {{ fields: \
             [type], section: headed{title} }}\n"
        ))
    };
    let told = panel_harness(
        view_of(&form(", section_title: rights_notes"), None),
        FakeHost::brand(),
        size(),
    );
    assert_eq!(said(&told, "Licensed for 2026"), 1);
    assert_eq!(said(&told, "Honolulu shoreline reference"), 0);
    // A field with nothing in it, or none told: the item's title.
    for title in [", section_title: approved", ""] {
        let harness = panel_harness(view_of(&form(title), None), FakeHost::brand(), size());
        assert_eq!(said(&harness, "Honolulu shoreline reference"), 1, "{title}");
    }
    // A picture that starts the area is under its item's name too.
    let picture = by_hand(
        "    component: view.image_canvas\n    bind: { item: $asset, asset: content }\n    props: \
         { section: headed, section_label: Content }\n",
    );
    let harness = panel_harness(view_of(&picture, None), FakeHost::brand(), size());
    assert_eq!(said(&harness, "Honolulu shoreline reference"), 1);
    let name = harness.get_by_label("Honolulu shoreline reference").rect();
    assert!(name.bottom() <= harness.get_by_label("Content").rect().top());
    // One field's value comes with its item's key: named by its id.
    let diagram = by_hand(
        "    component: view.diagram\n    bind: { field: [$asset, /rights_notes] }\n    props: { \
         section: headed }\n",
    );
    let harness = panel_harness(view_of(&diagram, None), FakeHost::brand(), size());
    assert_eq!(said(&harness, "honolulu"), 1);
    // What shows no item names none.
    let log = by_hand(
        "    component: view.log\n    bind: { log: { limit: 5 } }\n    props: { section: headed \
         }\n",
    );
    let harness = panel_harness(view_of(&log, None), FakeHost::brand(), size());
    assert_eq!(said(&harness, "Honolulu shoreline reference"), 0);
    assert_eq!(said(&harness, "honolulu"), 0);
    assert!(harness.query_by_label("web").is_some());
}

#[test]
fn only_the_parts_of_one_area_are_one_column() {
    let raised = crate::theme::Theme::default().raised;
    let cards = |harness: &Harness<'static, Bench>| {
        let shapes = &harness.output().shapes;
        let card = |clipped: &egui::epaint::ClippedShape| match &clipped.shape {
            egui::Shape::Rect(rect) => rect.fill == raised,
            _ => false,
        };
        shapes.iter().filter(|clipped| card(clipped)).count()
    };
    let part = |section: &str| {
        format!(
            "    component: view.field_grid\n    bind: {{ item: $asset }}\n    props: {{ fields: \
             [type]{section} }}\n"
        )
    };
    // Two parts of one area: one card.
    let one = panel_harness(
        view_of(&by_hand(&part(", section: first")), None),
        FakeHost::brand(),
        size(),
    );
    assert_eq!(cards(&one), 1);
    // A part that starts nothing, one that is no part, and a second start:
    // each component on its own card, as ever.
    for first in [part(", section: next"), part("")] {
        let harness = panel_harness(view_of(&by_hand(&first), None), FakeHost::brand(), size());
        assert_eq!(cards(&harness), 2, "{first}");
    }
    let two_starts = by_hand(&part(", section: first")).replace("section: next", "section: first");
    let harness = panel_harness(view_of(&two_starts, None), FakeHost::brand(), size());
    assert_eq!(cards(&harness), 2);
    // A slot that holds two components is no part of a column.
    let crowded = format!(
        "{}  - slot: one\n    component: view.field_grid\n    bind: {{ item: $asset }}\n    props: \
         {{ fields: [approved], section: next }}\n",
        by_hand(&part(", section: first"))
    );
    let harness = panel_harness(view_of(&crowded, None), FakeHost::brand(), size());
    assert_eq!(cards(&harness), 3);
}

#[test]
fn a_file_not_made_says_so_with_its_makers_button_right_under() {
    let show = json!(["title", "content", "rights_notes"]);
    let mut view = beside_list(show.clone());
    assert!(view.seed_selection("brand_asset", vec!["brand_asset/logo".to_owned()]));
    let mut harness = panel_harness(view, FakeHost::brand(), size());
    // The logo has no picture: a line under its caption, nothing to zoom,
    // and the button that makes it.
    assert_eq!(said(&harness, "No picture yet"), 1);
    assert!(harness.query_by_label("Zoom in").is_none());
    let caption = harness.get_by_label("Content").rect();
    let line = harness.get_by_label("No picture yet").rect();
    let make = harness.get_by_label("Generate picture").rect();
    assert!(caption.bottom() <= line.top(), "{caption:?} {line:?}");
    let under = make.top() - line.bottom();
    assert!((0.0..24.0).contains(&under), "the button is {under} under");
    harness.get_by_label("Generate picture").click();
    harness.run_ok();
    let asked = harness.state_mut().taken().invokes;
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].slot.as_deref(), Some("content"));
    assert_eq!(asked[0].items, ["brand_asset/logo"]);
    // On hover the button says who does it.
    harness.get_by_label("Generate picture").hover();
    harness.run_ok();
    assert_eq!(said(&harness, "Brand Asset Maker"), 1);

    // One with its picture is shown, with its controls.
    let harness = panel_harness(beside_list(show), FakeHost::brand(), size());
    assert_eq!(said(&harness, "No picture yet"), 0);
    assert!(harness.query_by_label("Zoom in").is_some());
    assert!(harness.query_by_label("Generate picture").is_some());
}

#[test]
fn a_part_that_isnt_made_is_called_by_what_its_view_shows() {
    for (view, line) in [
        ("view.image_canvas", "No picture yet"),
        ("view.animation", "No sprite sheet yet"),
        ("view.gallery", "No picture yet"),
        ("view.audio", "No sound yet"),
        ("view.video", "No video yet"),
        ("view.model3d", "No 3D model yet"),
        ("view.tile_grid", "No map yet"),
        ("view.file", "No file yet"),
    ] {
        assert_eq!(vacant_line(Some(view)), line);
    }
    assert_eq!(vacant_line(None), "No file yet");

    let part = |slot: &str, status| SlicePart {
        slot: slot.to_owned(),
        status,
        ..SlicePart::default()
    };
    let asset = |parts: Vec<SlicePart>| {
        let mut item = item("brand_asset", "logo", json!({}));
        item.parts = parts;
        ModelSlice::Asset {
            item,
            slot: "content".to_owned(),
        }
    };
    assert!(is_vacant(&asset(Vec::new())));
    assert!(is_vacant(&asset(vec![part(
        "content",
        PartStatus::Missing
    )])));
    assert!(is_vacant(&asset(vec![part("other", PartStatus::Made)])));
    assert!(!is_vacant(&asset(vec![part("content", PartStatus::Made)])));
    assert!(!is_vacant(&asset(vec![part(
        "content",
        PartStatus::Pending
    )])));
    // An item, or a list, is no file.
    let item = item("brand_asset", "logo", json!({}));
    assert!(!is_vacant(&ModelSlice::Item { item }));
    assert!(!is_vacant(&ModelSlice::Pending));
}

#[test]
fn a_long_area_scrolls_in_its_pane_and_the_list_stays() {
    let short = egui::vec2(1100.0, 420.0);
    let show = json!(["title", "content", "rights_notes", "type"]);
    let mut harness = panel_harness(beside_list(show.clone()), FakeHost::brand(), short);
    // The panel is no taller than its window: the area scrolls, not it.
    let drawn = harness.state().view.drawn_height();
    assert!(drawn <= short.y + 1.0, "the panel is {drawn} tall");
    assert!(crate::cutoff::cut_off(&harness.ctx).is_empty());
    let list = harness.get_by_label("New brand asset").rect();
    let notes = harness.get_text_input("Licensed for 2026").rect();
    assert!(
        notes.top() > short.y - 60.0,
        "the notes start below the fold"
    );
    // The wheel over the area brings its end up; the list beside it stays.
    harness.hover_at(egui::pos2(short.x * 0.7, short.y / 2.0));
    for _ in 0..12 {
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -200.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        harness.step();
    }
    harness.run_ok();
    let moved = harness.get_text_input("Licensed for 2026").rect();
    assert!(moved.bottom() < short.y, "{moved:?}");
    assert_eq!(harness.get_by_label("New brand asset").rect(), list);

    // A short area takes its pane's height all the same: its card ends
    // where the list's does.
    let harness = panel_harness(beside_list(json!(["type"])), FakeHost::brand(), size());
    let raised = crate::theme::Theme::default().raised;
    let bottoms: Vec<f32> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) if rect.fill == raised => Some(rect.rect.bottom()),
            _ => None,
        })
        .collect();
    // The list's card first, the area's last.
    let (list, area) = (bottoms[0], bottoms[bottoms.len() - 1]);
    assert!((list - area).abs() < 1.0, "{bottoms:?}");
    assert!(area > size().y - 40.0, "{bottoms:?}");

    // While there is more the bar has room of its own beside the parts:
    // in a window that shows all of it, the fields run that much further.
    let tall = egui::vec2(short.x, 1400.0);
    let fits = panel_harness(beside_list(show), FakeHost::brand(), tall);
    let whole = fits.get_text_input("Licensed for 2026").rect();
    let room = whole.right() - notes.right();
    assert!((room - BAR_ROOM).abs() < 0.5, "the bar has {room}");
}

#[test]
fn the_one_picture_of_an_area_takes_the_room_the_rest_leaves() {
    // Live: a frame's picture kept a 250 point well over the empty lower
    // third of its panel.
    assert_eq!(filled(Some(700.0), Some(300.0)), Some(400.0));
    assert_eq!(filled(Some(400.0), Some(300.0)), None);
    assert_eq!(filled(None, Some(300.0)), None);
    assert_eq!(filled(Some(700.0), None), None);

    let show = json!(["type", "content", "rights_notes"]);
    let harness = panel_harness(beside_list(show.clone()), FakeHost::brand(), size());
    let caption = harness.get_by_label("Content").rect();
    let zoom = harness.get_by_label("Zoom in").rect();
    let well = zoom.top() - caption.bottom();
    assert!((200.0..700.0).contains(&well), "a well of {well}");
    // What follows it ends at the pane's foot, with nothing to scroll to.
    let notes = harness.get_text_input("Licensed for 2026").rect();
    assert!(notes.bottom() > size().y - 60.0, "{notes:?}");
    assert!(notes.bottom() < size().y, "{notes:?}");

    // In a pane too short to leave it room, it keeps its own height and
    // the area scrolls.
    let short = egui::vec2(1100.0, 360.0);
    let harness = panel_harness(beside_list(show), FakeHost::brand(), short);
    let caption = harness.get_by_label("Content").rect();
    let zoom = harness.get_by_label("Zoom in").rect();
    let well = zoom.top() - caption.bottom();
    assert!((179.0..=481.0).contains(&well), "{well}");
}

#[test]
fn a_file_shown_two_ways_says_once_that_it_isnt_made() {
    // An animated picture is its sheet over its playback: with no file
    // yet, one line, not one for each.
    let two = |item: &str| {
        format!(
            "panel_id: p\ntitle: P\nlayout: {{ split: {{ direction: vertical, ratio: 0.5, a: \
             one, b: {{ split: {{ direction: vertical, ratio: 0.5, a: two, b: three }} }} }} \
             }}\ncomponents:\n  - slot: one\n    component: view.field_grid\n    bind: {{ item: \
             {item} }}\n    props: {{ fields: [type], section: first }}\n  - slot: two\n    \
             component: view.image_canvas\n    bind: {{ item: {item}, asset: content }}\n    \
             props: {{ section: next, section_label: Sprite }}\n  - slot: three\n    component: \
             view.animation\n    bind: {{ item: {item}, asset: content }}\n    props: {{ \
             section: next }}\n"
        )
    };
    let empty = panel_harness(
        view_of(&two("brand_asset/logo"), None),
        FakeHost::brand(),
        size(),
    );
    assert_eq!(said(&empty, "Sprite"), 1);
    assert_eq!(said(&empty, "No sprite sheet yet"), 1);
    assert_eq!(said(&empty, "No picture yet"), 0);
    // Made, both are drawn, and neither takes the other's room.
    let made = panel_harness(
        view_of(&two("brand_asset/honolulu"), None),
        FakeHost::brand(),
        size(),
    );
    assert_eq!(said(&made, "No sprite sheet yet"), 0);
    assert_eq!(said(&made, "No picture yet"), 0);
    assert_eq!(said(&made, "Sprite"), 1);
}
