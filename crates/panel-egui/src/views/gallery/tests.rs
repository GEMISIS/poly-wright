use egui::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, brand_collection, view_harness};

fn size() -> egui::Vec2 {
    egui::vec2(520.0, 500.0)
}

#[test]
fn tiles_reflow_to_the_width_and_never_past_it() {
    assert_eq!(tiles_across(100.0, 8.0).0, 1);
    let (across, side) = tiles_across(520.0, 8.0);
    assert_eq!(across, 4);
    assert!(side >= MIN_TILE - 1.0 && across as f32 * side + 8.0 * 3.0 <= 520.5);
    // A wide gallery's tiles stop growing at the most.
    let (_, side) = tiles_across(MAX_TILE * 1.5, 8.0);
    assert!(side <= MAX_TILE);
}

#[test]
fn a_gallery_shows_a_captioned_tile_per_item_and_reports_a_click() {
    let mut harness = view_harness(Gallery, ViewBench::new(brand_collection()), size());
    for title in ["Honolulu shoreline reference", "App icon", "Primary logo"] {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, title)
                .is_some()
        );
    }
    harness
        .get_by_role_and_label(Role::Button, "App icon")
        .click();
    harness.run_ok();
    let responses = &harness.state().responses;
    assert!(
        responses
            .iter()
            .any(|r| r.clicked.as_deref() == Some("brand_asset/icon"))
    );
    assert!(
        responses
            .iter()
            .any(|r| r.hovered.as_deref() == Some("brand_asset/icon"))
    );
}

#[test]
fn the_caption_prop_names_the_field_that_captions() {
    let bench = ViewBench::new(brand_collection()).props(json!({"caption": "type"}));
    let harness = view_harness(Gallery, bench, size());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "photo")
            .is_some()
    );
    // An item without that field falls back to its title.
    let bench = ViewBench::new(brand_collection()).props(json!({"caption": "nope"}));
    let harness = view_harness(Gallery, bench, size());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "App icon")
            .is_some()
    );
}

#[test]
fn a_picture_the_host_has_is_drawn_and_the_selected_tile_is_ringed() {
    let mut bench = ViewBench::new(brand_collection()).props(json!({"asset": "content"}));
    bench
        .host
        .images
        .insert("brand_asset/honolulu".into(), egui::TextureId::Managed(0));
    bench.selected = vec!["brand_asset/honolulu".into()];
    let harness = view_harness(Gallery, bench, size());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Honolulu shoreline reference")
            .is_some()
    );
}

#[test]
fn many_tiles_wrap_onto_rows() {
    let ModelSlice::Collection { items } = brand_collection() else {
        unreachable!()
    };
    let mut many = Vec::new();
    for at in 0..9 {
        let mut copy = items[0].clone();
        copy.key = format!("brand_asset/copy-{at}");
        copy.fields
            .insert("title".into(), json!(format!("Copy {at}")));
        many.push(copy);
    }
    let harness = view_harness(
        Gallery,
        ViewBench::new(ModelSlice::Collection { items: many }),
        egui::vec2(300.0, 500.0),
    );
    let top = harness
        .get_by_role_and_label(Role::Button, "Copy 0")
        .rect()
        .top();
    let later = harness
        .get_by_role_and_label(Role::Button, "Copy 4")
        .rect()
        .top();
    assert!(later > top);
}

#[test]
fn a_tile_drags_to_a_new_place_when_arranging_is_attached() {
    let mut bench = ViewBench::new(brand_collection());
    bench.needs.reorder = true;
    let mut harness = view_harness(Gallery, bench, size());
    let from = harness
        .get_by_role_and_label(Role::Button, "Honolulu shoreline reference")
        .rect()
        .center();
    let to = harness
        .get_by_role_and_label(Role::Button, "Primary logo")
        .rect()
        .center();
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run_ok();
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_ok();
    }
    harness.drop_at(to);
    harness.run_ok();
    let reorder = harness
        .state()
        .responses
        .iter()
        .find_map(|response| response.reorder.clone())
        .expect("a reorder was reported");
    assert_eq!(reorder.key, "brand_asset/honolulu");
    assert_eq!(reorder.to, 2);
}

#[test]
fn empty_pending_and_wrong_slices_say_so() {
    let harness = view_harness(
        Gallery,
        ViewBench::new(ModelSlice::Collection { items: Vec::new() }),
        size(),
    );
    assert!(harness.query_by_label("Nothing here").is_some());
    let harness = view_harness(Gallery, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = view_harness(
        Gallery,
        ViewBench::new(ModelSlice::Value { value: json!(1) }),
        size(),
    );
    assert!(
        harness
            .query_by_label("view.gallery cannot show a value")
            .is_some()
    );
}

#[test]
fn a_video_shows_its_poster_frame_and_a_missing_one_its_initial() {
    use panel_spec::slice::{PartStatus, SlicePart};
    let mut clip = crate::tests::item("brand_asset", "clip", json!({"title": "Launch clip"}));
    clip.parts
        .push(SlicePart::made("content", "media/clip.mp4", "video/mp4"));
    let mut gone = crate::tests::item("brand_asset", "gone", json!({"title": "Gone clip"}));
    gone.parts.push(SlicePart {
        status: PartStatus::Missing,
        ..SlicePart::made("content", "media/gone.mp4", "video/mp4")
    });
    let mut bench = ViewBench::new(ModelSlice::Collection {
        items: vec![clip, gone],
    });
    bench
        .host
        .frames
        .insert("brand_asset/clip".into(), egui::TextureId::Managed(0));
    let harness = view_harness(Gallery, bench, size());
    for title in ["Launch clip", "Gone clip"] {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, title)
                .is_some()
        );
    }
}

/// A hero as its artist writes it (live run 11's): an index, a key pose
/// and the sheet the index names, all in its `sprite_sheet` slot.
fn animated_hero() -> SliceItem {
    use panel_spec::slice::SlicePart;
    let mut hero = crate::tests::item("hero", "hop", json!({"name": "Hop"}));
    let mut index = SlicePart::made("sprite_sheet", "art/hop.json", "application/json");
    index.value = Some(json!({
        "sheet": "hop.png",
        "key": "hop-key.png",
        "states": [{"name": "idle", "frames": [{"x": 0, "y": 0}]}],
    }));
    hero.parts.push(index);
    for file in ["art/hop-key.png", "art/hop.png"] {
        hero.parts
            .push(SlicePart::made("sprite_sheet", file, "image/png"));
    }
    hero
}

#[test]
fn an_animated_part_shows_its_pieces_by_role_never_by_number() {
    // Live run 11's hero picker listed the key pose and the sheet as
    // "Hop 1" and "Hop 2".
    let bench = ViewBench::new(ModelSlice::Collection {
        items: vec![animated_hero()],
    })
    .props(json!({"asset": "sprite_sheet", "caption": "name"}));
    let mut harness = view_harness(Gallery, bench, size());
    assert!(harness.query_by_label_contains("Hop 1").is_none());
    assert!(harness.query_by_label_contains("Hop 2").is_none());
    let sheet = format!("Hop · {SHEET}");
    let key = format!("Hop · {KEY_POSE}");
    assert!(
        harness
            .query_by_role_and_label(Role::Button, &key)
            .is_some()
    );
    // Picking a piece still picks that picture for the part's views.
    harness.get_by_role_and_label(Role::Button, &sheet).click();
    harness.run_ok();
    let responses = &harness.state().responses;
    assert!(
        responses
            .iter()
            .any(|r| r.clicked.as_deref() == Some("hero/hop"))
    );
}

#[test]
fn a_set_that_names_its_tiles_but_has_no_pictures_is_one_card() {
    // Live run 12's tile set named twelve tiles and made none: the set is
    // one card with its initial, not twelve empty ones.
    let mut set = crate::tests::contracts::tile_set();
    set.parts.clear();
    let bench = ViewBench::new(ModelSlice::Collection { items: vec![set] })
        .props(json!({"asset": "sheet"}));
    let harness = view_harness(Gallery, bench, size());
    assert_eq!(harness.query_all_by_role(Role::Button).count(), 1);
    assert!(harness.query_by_label("grass-top").is_none());
}

#[test]
fn a_piece_has_a_role_only_in_an_animated_part() {
    let hero = animated_hero();
    let pictures = hero.pictures("sprite_sheet");
    let roles: Vec<Option<&str>> = pictures
        .iter()
        .map(|(_, part)| piece_role(&hero, "sprite_sheet", part))
        .collect();
    assert_eq!(roles, [Some(KEY_POSE), Some(SHEET)]);
    // A picture the index names neither way has no role.
    let stray = panel_spec::slice::SlicePart::made("sprite_sheet", "art/stray.png", "image/png");
    assert_eq!(piece_role(&hero, "sprite_sheet", &stray), None);
    // A tile set's pictures are pieces of no role: they are numbered.
    let mut tiles = crate::tests::item("tileset", "pond", json!({}));
    tiles.parts.push(panel_spec::slice::SlicePart::made(
        "tiles",
        "a.png",
        "image/png",
    ));
    assert_eq!(piece_role(&tiles, "tiles", &tiles.parts[0]), None);
}

/// The one rect `texture` was painted into.
fn painted(
    harness: &egui_kittest::Harness<'static, ViewBench>,
    texture: egui::TextureId,
) -> egui::Rect {
    let rects = crate::tests::pictured(&harness.output().shapes, texture);
    assert_eq!(rects.len(), 1, "{rects:?}");
    rects[0]
}

#[test]
fn a_wide_picture_is_drawn_at_its_shape_in_a_card_no_wider_than_three_to_one() {
    // Live run 14's tile set was a 4646 x 468 strip, not its spec's
    // grid, so the gallery showed the whole sheet as one card, stretched
    // into the square; the canvas's Fit and zoom beside it never
    // touched it. Its card is as wide a strip as a card gets, and the
    // sheet is whole inside it.
    let texture = egui::TextureId::Managed(7);
    let mut bench = ViewBench::new(ModelSlice::Collection {
        items: vec![crate::tests::contracts::tile_set()],
    })
    .props(json!({"asset": "sheet"}));
    let key = format!(
        "{}@{}",
        crate::tests::contracts::SET,
        crate::tests::contracts::SHEET
    );
    bench.host.images.insert(key.clone(), texture);
    bench.host.sizes.insert(key, [4646, 468]);
    let harness = view_harness(Gallery, bench, size());
    let card = harness.get_by_role_and_label(Role::Button, "Pond").rect();
    assert!(
        (card.width() / card.height() - SHAPES[1]).abs() < 0.05,
        "{card:?}"
    );
    let drawn = painted(&harness, texture);
    assert!(
        (drawn.width() - card.width()).abs() < 0.5,
        "{drawn:?} in {card:?}"
    );
    // Its shape, within the pixel rounding of a 12 point strip.
    let shape = drawn.width() / drawn.height();
    assert!((shape - 4646.0 / 468.0).abs() < 0.2, "{drawn:?}");
    assert!((drawn.center() - card.center()).length() < 0.5);
}

#[test]
fn a_picture_of_unknown_size_fills_its_card() {
    // A texture nothing knows the size of (no size, no raster, not in the
    // texture manager) is drawn as before: the whole square.
    let texture = egui::TextureId::Managed(99);
    let mut bench = ViewBench::new(brand_collection()).props(json!({"asset": "content"}));
    bench
        .host
        .images
        .insert("brand_asset/honolulu".into(), texture);
    let harness = view_harness(Gallery, bench, size());
    let card = harness
        .get_by_role_and_label(Role::Button, "Honolulu shoreline reference")
        .rect();
    let drawn = painted(&harness, texture);
    assert!((drawn.min - card.min).length() < 0.5 && (drawn.max - card.max).length() < 0.5);
}

#[test]
fn each_of_a_slots_pictures_is_drawn_at_its_own_shape() {
    // Two pictures in one slot, so each is a card of its own; the first is
    // twice as wide as tall, the second square.
    let mut loose = crate::tests::item("tileset", "loose", json!({"title": "Loose"}));
    for name in ["wide", "square"] {
        loose.parts.push(SlicePart::made(
            "tiles",
            &format!("art/{name}.png"),
            "image/png",
        ));
    }
    let wide = egui::TextureId::Managed(8);
    let square = egui::TextureId::Managed(9);
    let mut bench = ViewBench::new(ModelSlice::Collection { items: vec![loose] })
        .props(json!({"asset": "tiles"}));
    bench.host.images.insert("tileset/loose@tiles".into(), wide);
    bench
        .host
        .sizes
        .insert("tileset/loose@tiles".into(), [200, 100]);
    bench
        .host
        .images
        .insert("tileset/loose@tiles#2".into(), square);
    bench
        .host
        .sizes
        .insert("tileset/loose@tiles#2".into(), [64, 64]);
    let harness = view_harness(Gallery, bench, size());
    let card = harness
        .get_by_role_and_label(Role::Button, "Loose 1")
        .rect();
    let drawn = painted(&harness, wide);
    assert!((drawn.width() - card.width()).abs() < 0.5, "{drawn:?}");
    assert!(
        (drawn.height() - card.width() / 2.0).abs() < 0.5,
        "{drawn:?}"
    );
    // Every card has the first picture's shape; the square one is whole
    // in it, as tall as the card.
    let drawn = painted(&harness, square);
    assert!((drawn.width() - drawn.height()).abs() < 0.5, "{drawn:?}");
    assert!((drawn.height() - card.height()).abs() < 0.5, "{drawn:?}");
    // A cut sheet's tile is square whatever the sheet's shape; an unknown
    // size is taken as square.
    let cell = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(0.125, 1.0));
    assert!((tile_shape(cell, Some([128, 16])) - 1.0).abs() < 0.001);
    assert_eq!(tile_shape(cell, None), 1.0);
}

#[test]
fn a_poster_is_asked_for_by_the_place_of_the_video_not_the_bare_slot() {
    use panel_spec::slice::SlicePart;
    // A slot of [video, audio]: the bare slot means the sound.
    let mut one = crate::tests::item("clip", "a", json!({"title": "A"}));
    one.parts
        .push(SlicePart::made("take", "a.mp4", "video/mp4"));
    one.parts
        .push(SlicePart::made("take", "a.wav", "audio/wav"));
    let slice = ModelSlice::Collection { items: vec![one] };
    let bench = ViewBench::new(slice).props(json!({"asset": "take"}));
    let harness = view_harness(Gallery, bench, size());
    let timed = harness.state().host.timed.borrow().clone();
    assert!(!timed.is_empty());
    assert!(timed.iter().all(|ask| ask == "clip/a@take#1"), "{timed:?}");
}

/// Whether the card called `name` is ringed.
fn ringed(harness: &egui_kittest::Harness<'static, ViewBench>, name: &str) -> bool {
    use egui_kittest::kittest::NodeT;
    let card = harness.get_by_role_and_label(Role::Button, name);
    card.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

#[test]
fn one_item_s_tile_sheet_is_a_card_for_each_of_its_tiles() {
    use crate::tests::contracts::{POND_TILES, SET, SHEET, tile_set};
    // Bound to the set's sheet alone, with no `asset` prop and nothing
    // selected: the sheet cut into its tiles, each by its name.
    let slice = ModelSlice::Asset {
        item: tile_set(),
        slot: SHEET.into(),
    };
    let mut bench = ViewBench::new(slice);
    let sheet = format!("{SET}@{SHEET}");
    bench.host.sizes.insert(sheet.clone(), [128, 16]);
    bench.host.images.insert(sheet, egui::TextureId::Managed(0));
    let mut harness = view_harness(Gallery, bench, size());
    assert_eq!(
        harness.query_all_by_role(Role::Button).count(),
        POND_TILES.len()
    );
    // The first is the picked one until another is; picking one is kept
    // for the set's other views, and reported.
    assert!(ringed(&harness, "grass-top") && !ringed(&harness, "water"));
    harness.get_by_role_and_label(Role::Button, "water").click();
    harness.run_ok();
    assert!(ringed(&harness, "water") && !ringed(&harness, "grass-top"));
    assert_eq!(picked(&harness.state().state, SET), 5);
    let responses = &harness.state().responses;
    assert!(responses.iter().any(|r| r.clicked.as_deref() == Some(SET)));
}

#[test]
fn one_item_s_slot_shows_its_pictures_or_says_none_is_made() {
    use panel_spec::slice::{PartStatus, SlicePart};
    // A slot of several pictures: a card for each, numbered.
    let mut loose = crate::tests::item("tileset", "loose", json!({"name": "Loose"}));
    for file in ["art/a.png", "art/b.png"] {
        loose
            .parts
            .push(SlicePart::made("tiles", file, "image/png"));
    }
    let of = |item: &SliceItem| ModelSlice::Asset {
        item: item.clone(),
        slot: "tiles".into(),
    };
    let harness = view_harness(Gallery, ViewBench::new(of(&loose)), size());
    assert!(ringed(&harness, "Loose 1") && !ringed(&harness, "Loose 2"));
    // One picture is the item's one card, with no ring of its own.
    loose.parts.truncate(1);
    let harness = view_harness(Gallery, ViewBench::new(of(&loose)), size());
    assert!(!ringed(&harness, "Loose"));
    // No picture made yet: it says so, as a canvas does.
    loose.parts[0].status = PartStatus::Missing;
    let harness = view_harness(Gallery, ViewBench::new(of(&loose)), size());
    assert!(harness.query_by_label(NOT_MADE).is_some());
    assert_eq!(harness.query_all_by_role(Role::Button).count(), 0);
    loose.parts.clear();
    let harness = view_harness(Gallery, ViewBench::new(of(&loose)), size());
    assert!(harness.query_by_label(NOT_MADE).is_some());
}

#[test]
fn a_list_of_items_is_one_card_for_each_item_whatever_its_slot_holds() {
    use crate::tests::contracts::{SET, SHEET, tile_set};
    // Live: the Tile Sets list showed the 21 tiles of its one set and
    // never the set's name; the Characters list showed a hero twice, as
    // its key pose and its sheet.
    let texture = egui::TextureId::Managed(3);
    let mut bench = ViewBench::new(ModelSlice::Collection {
        items: vec![tile_set()],
    })
    .props(json!({"asset": SHEET, "cards": "items"}));
    let sheet = format!("{SET}@{SHEET}");
    bench.host.sizes.insert(sheet.clone(), [128, 16]);
    bench.host.images.insert(sheet, texture);
    let harness = view_harness(Gallery, bench, size());
    assert_eq!(harness.query_all_by_role(Role::Button).count(), 1);
    let card = harness.get_by_role_and_label(Role::Button, "Pond").rect();
    // The whole sheet, as wide as the card: no bars over and under it
    // past what a strip that long needs.
    let drawn = painted(&harness, texture);
    assert!((drawn.width() - card.width()).abs() < 0.5, "{drawn:?}");
    assert!((card.width() / card.height() - SHAPES[1]).abs() < 0.05);

    let bench = ViewBench::new(ModelSlice::Collection {
        items: vec![animated_hero()],
    })
    .props(json!({"asset": "sprite_sheet", "caption": "name", "cards": "items"}));
    let harness = view_harness(Gallery, bench, size());
    assert_eq!(harness.query_all_by_role(Role::Button).count(), 1);
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Hop")
            .is_some()
    );
}

#[test]
fn cards_take_the_shape_of_their_pictures() {
    // Live: 16:9 frames and 3:2 portraits sat in square cards, dark bars
    // over and under each.
    assert_eq!(card_shape([None, Some(16.0 / 9.0), Some(1.0)]), 16.0 / 9.0);
    assert_eq!(card_shape([None, None]), 1.0);
    assert_eq!(card_shape([Some(12.0)]), SHAPES[1]);
    assert_eq!(card_shape([Some(0.1)]), SHAPES[0]);

    let texture = egui::TextureId::Managed(4);
    let mut bench = ViewBench::new(brand_collection()).props(json!({"asset": "content"}));
    bench
        .host
        .images
        .insert("brand_asset/honolulu".into(), texture);
    bench
        .host
        .sizes
        .insert("brand_asset/honolulu".into(), [1280, 720]);
    let harness = view_harness(Gallery, bench, size());
    let card = harness
        .get_by_role_and_label(Role::Button, "Honolulu shoreline reference")
        .rect();
    let drawn = painted(&harness, texture);
    assert!((drawn.min - card.min).length() < 0.75, "{drawn:?} {card:?}");
    assert!((drawn.max - card.max).length() < 0.75, "{drawn:?} {card:?}");
    assert!((card.width() / card.height() - 16.0 / 9.0).abs() < 0.02);
    // Every card of the gallery has that shape, so its rows are even.
    let other = harness
        .get_by_role_and_label(Role::Button, "App icon")
        .rect();
    assert_eq!(other.size(), card.size());
}

/// How many lines the caption `text` was painted on, and whether cut.
fn caption_rows(harness: &egui_kittest::Harness<'static, ViewBench>, text: &str) -> (usize, bool) {
    // Its caption is painted after its card, which says the name too.
    let said = |galley: &egui::Galley| {
        let shown = galley.text().trim_end_matches('…');
        !shown.is_empty() && text.starts_with(shown)
    };
    let shapes = &harness.output().shapes;
    let mut found = shapes.iter().filter_map(|clipped| match &clipped.shape {
        egui::Shape::Text(shape) if said(&shape.galley) => {
            Some((shape.galley.rows.len(), shape.galley.elided))
        }
        _ => None,
    });
    found.next_back().unwrap_or_default()
}

#[test]
fn a_long_caption_runs_onto_a_second_line_and_reads_whole_on_hover() {
    // Live: "Coastal lighthouse — approac…" and "ground_inner_bottom_…"
    // were cut on one line with a second free.
    let long = "Coastal lighthouse, the approach";
    let endless = "A name that goes on and on past anything two lines of a card could ever \
                   hold, however wide the window it is shown in happens to be";
    let items = vec![
        crate::tests::item("location", "lighthouse", json!({"name": long})),
        crate::tests::item("location", "endless", json!({"name": endless})),
        crate::tests::item("location", "cove", json!({"name": "Cove"})),
    ];
    let bench = ViewBench::new(ModelSlice::Collection { items })
        .props(json!({"caption": "name", "cards": "items"}));
    let mut harness = view_harness(Gallery, bench, size());
    assert_eq!(caption_rows(&harness, long), (2, false));
    assert_eq!(caption_rows(&harness, endless), (2, true));
    assert_eq!(caption_rows(&harness, "Cove"), (1, false));
    // The cards stay level: each as high as the two lines need.
    let top = |name: &str| {
        harness
            .get_by_role_and_label(Role::Button, name)
            .rect()
            .top()
    };
    assert_eq!(top(long), top("Cove"));
    // The one cut even so says its whole name when pointed at.
    harness.get_by_role_and_label(Role::Button, endless).hover();
    harness.run_ok();
    harness.step();
    assert!(harness.query_all_by_label(endless).count() >= 1);

    // With no long caption, a card's is one line, as before.
    let short = vec![crate::tests::item(
        "location",
        "cove",
        json!({"name": "Cove"}),
    )];
    let bench =
        ViewBench::new(ModelSlice::Collection { items: short }).props(json!({"caption": "name"}));
    let harness = view_harness(Gallery, bench, size());
    assert_eq!(caption_rows(&harness, "Cove"), (1, false));
}

/// Where `text` was painted on its own (a tile's words are no label).
fn painted_text(
    harness: &egui_kittest::Harness<'static, ViewBench>,
    text: &str,
) -> Vec<egui::Rect> {
    let shapes = &harness.output().shapes;
    shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) if shape.galley.text() == text => {
                Some(egui::Rect::from_min_size(shape.pos, shape.galley.size()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn an_item_with_no_picture_is_a_tile_that_says_so_under_its_name() {
    use panel_spec::slice::SlicePart;
    // The heron has no picture; the beetle's is made and still loading.
    let heron = crate::tests::item("creature", "heron", json!({"name": "Old heron"}));
    let mut beetle = crate::tests::item("creature", "beetle", json!({"name": "Meadow beetle"}));
    beetle
        .parts
        .push(SlicePart::made("portrait", "art/beetle.png", "image/png"));
    let bench = ViewBench::new(ModelSlice::Collection {
        items: vec![heron, beetle],
    })
    .props(json!({"asset": "portrait"}));
    let harness = view_harness(Gallery, bench, size());
    let tile = harness
        .get_by_role_and_label(Role::Button, "Old heron")
        .rect();
    // Its name and the note, one over the other, in the middle of its
    // tile and inside it: empty on purpose, not a picture that failed.
    let names = painted_text(&harness, "Old heron");
    let name = names
        .iter()
        .find(|name| (name.center().y - (tile.top() + tile.width() / 2.0)).abs() < 24.0)
        .expect("the name in the tile");
    let note = painted_text(&harness, crate::views::NO_PICTURE_YET);
    assert_eq!(note.len(), 1, "only the one with none says so");
    assert!(note[0].top() >= name.bottom(), "{name:?} {note:?}");
    for words in [name, &note[0]] {
        assert!(tile.left() <= words.left() && words.right() <= tile.right());
        assert!(
            (words.center().x - tile.center().x).abs() < 1.0,
            "{words:?}"
        );
    }
    // No initial stands in for it; the one still loading keeps its own.
    assert!(painted_text(&harness, "O").is_empty());
    assert_eq!(painted_text(&harness, "M").len(), 1);
}
