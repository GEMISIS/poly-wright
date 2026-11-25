use std::sync::Arc;

use egui::{Rect, pos2, vec2};
use panel_spec::raster::Raster;
use panel_spec::slice::{ModelSlice, PartStatus, SlicePart};
use serde_json::json;

use super::*;
use crate::tests::{FakeHost, item, ui_harness};
use crate::theme::Theme;
use crate::view::ViewNeeds;

#[test]
fn every_media_view_is_in_the_catalog() {
    let catalog = panel_spec::Catalog::builtin();
    let all = views();
    assert_eq!(all.len(), 11);
    for view in all {
        assert!(catalog.component(view.id()).is_some(), "{}", view.id());
    }
}

#[test]
fn the_file_a_slice_shows_is_its_asset_or_the_first_part_of_the_type() {
    let mut one = item("k", "a", json!({}));
    one.parts
        .push(SlicePart::made("sound", "a.wav", "audio/wav"));
    one.parts
        .push(SlicePart::made("content", "art/a.png", "image/png"));
    let asset = ModelSlice::Asset {
        item: one.clone(),
        slot: "content".into(),
    };
    assert_eq!(file_of(&asset, "image/").unwrap().1.slot, "content");
    // A slot of many files shows its picture, not the index before it.
    let mut sprite = item("k", "s", json!({}));
    sprite
        .parts
        .push(SlicePart::made("sprite", "s.json", "application/json"));
    sprite
        .parts
        .push(SlicePart::made("sprite", "s.png", "image/png"));
    let sheet = ModelSlice::Asset {
        item: sprite,
        slot: "sprite".into(),
    };
    assert_eq!(file_name(file_of(&sheet, "image/").unwrap().1), "s.png");
    let gone = ModelSlice::Asset {
        item: one.clone(),
        slot: "nope".into(),
    };
    assert!(file_of(&gone, "image/").is_none());
    let whole = ModelSlice::Item { item: one.clone() };
    assert_eq!(file_of(&whole, "audio/").unwrap().1.slot, "sound");
    assert!(file_of(&whole, "video/").is_none());
    // A part with no type fits anything.
    let mut loose = item("k", "b", json!({}));
    loose.parts.push(SlicePart {
        slot: "file".into(),
        ..SlicePart::default()
    });
    let loose = ModelSlice::Item { item: loose };
    let part = file_of(&loose, "video/").unwrap().1;
    assert!(!is_made(part));
    assert_eq!(file_name(part), "file");
    assert_eq!(file_name(&one.parts[1]), "a.png");
    assert!(file_of(&ModelSlice::Pending, "image/").is_none());
    let mut pending = SlicePart::made("c", "c.png", "image/png");
    pending.status = PartStatus::Pending;
    assert!(is_made(&pending));
}

#[test]
fn shapes_fit_inside_a_rect() {
    let room = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0));
    assert_eq!(contained(4.0, room).size(), vec2(200.0, 50.0));
    assert_eq!(contained(1.0, room).size(), vec2(100.0, 100.0));
    assert_eq!(aspect(vec2(0.0, 0.0)), 1.0);
}

#[test]
fn a_pictures_size_is_the_hosts_word_then_its_pixels_then_its_texture() {
    let mut host = FakeHost::default();
    host.sizes.insert("k/a".into(), [10, 20]);
    host.rasters
        .insert("k/b".into(), Arc::new(Raster::new(3, 4)));
    let theme = Theme::default();
    let needs = ViewNeeds::default();
    let _harness = ui_harness((), vec2(200.0, 200.0), move |ui, _| {
        let cx = ViewCx {
            linked: None,
            theme: &theme,
            host: &host,
            id: egui::Id::unique("m"),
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
        assert_eq!(picture_size(ui, &cx, "k/a", "s", None), Some([10, 20]));
        assert_eq!(picture_size(ui, &cx, "k/b", "s", None), Some([3, 4]));
        assert_eq!(picture_size(ui, &cx, "k/c", "s", None), None);
        let font = picture_size(ui, &cx, "k/c", "s", Some(egui::TextureId::Managed(0)));
        assert!(font.is_some());
        assert_eq!(
            picture_size(ui, &cx, "k/c", "s", Some(egui::TextureId::User(99))),
            None
        );
        badge(ui, &theme, "Hello", theme.info);
    });
}

#[test]
fn a_slot_with_no_file_yet_says_not_made_in_every_media_view() {
    use crate::tests::{ViewBench, view_harness};
    use egui_kittest::kittest::Queryable;
    // A sound effect whose audio part was never made: no part in the slot.
    let unmade = |slot: &str| ModelSlice::Asset {
        item: item("sound-effect", "hit", json!({"title": "Hit"})),
        slot: slot.into(),
    };
    let views: Vec<(Box<dyn ViewComponent>, &str)> = vec![
        (Box::new(Audio), "audio"),
        (Box::new(Video), "movie"),
        (Box::new(Model3d), "mesh"),
        (Box::new(ImageCanvas), "picture"),
        (Box::new(SpriteSheet), "sprite"),
        (Box::new(Animation), "sprite"),
    ];
    for (view, slot) in views {
        let id = view.id();
        let harness = view_harness(
            Boxed(view),
            ViewBench::new(unmade(slot)),
            vec2(500.0, 500.0),
        );
        assert!(
            harness.query_all_by_label(NOT_MADE).next().is_some(),
            "{id} says it isn't made"
        );
        assert!(
            harness
                .query_all_by_label_contains("cannot show")
                .next()
                .is_none(),
            "{id} doesn't refuse it"
        );
    }
    // The part it stands in for is of the slot, and not made.
    let unmade = unmade("audio");
    let (_, part) = slot_file(&unmade, "audio/").unwrap();
    assert_eq!((part.slot.as_str(), is_made(&part)), ("audio", false));
    assert!(slot_file(&ModelSlice::Pending, "audio/").is_none());
}

/// A boxed view, drawn as itself.
struct Boxed(Box<dyn ViewComponent>);

impl ViewComponent for Boxed {
    fn id(&self) -> &'static str {
        self.0.id()
    }

    fn render(
        &self,
        ui: &mut egui::Ui,
        cx: &crate::view::ViewCx<'_>,
        slice: &ModelSlice,
        props: &crate::view::Props<'_>,
        state: &mut crate::view::ComponentState,
    ) -> crate::view::ViewResponse {
        self.0.render(ui, cx, slice, props, state)
    }
}
