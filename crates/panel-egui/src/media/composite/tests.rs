use std::sync::{Arc, Mutex};

use panel_spec::Actor;
use panel_spec::slice::{LayerInfo, WorkingInfo};
use serde_json::json;

use super::*;
use crate::tests::{FakeHost, item, ui_harness};
use crate::theme::Theme;
use crate::view::ViewNeeds;

#[test]
fn sizes_shrink_to_fit_keeping_their_shape() {
    assert_eq!(fitted_size([100, 50], 200), [100, 50]);
    assert_eq!(fitted_size([400, 100], 200), [200, 50]);
    assert_eq!(fitted_size([1, 1000], 10), [1, 10]);
    assert_eq!(fitted_size([400, 100], 0), [400, 100]);
    let mut big = Raster::new(4, 2);
    big.pixels[3] = [255, 0, 0, 255];
    assert_eq!(shrink(&big, 8), big);
    let small = shrink(&big, 2);
    assert_eq!([small.width, small.height], [2, 1]);
    assert_eq!(small.pixels[1], [0, 0, 0, 0]);
}

fn layer(id: &str, kind: LayerKind, visible: bool, payload: serde_json::Value) -> LayerInfo {
    LayerInfo {
        id: id.into(),
        kind,
        actor: Actor::User,
        visible,
        payload,
    }
}

/// What `picture` gives for `part`, drawn twice.
fn pictures(host: FakeHost, part: SlicePart) -> Vec<Option<TextureId>> {
    let mut one = item("k", "a", json!({}));
    one.parts.push(part);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let out = Arc::clone(&seen);
    let theme = Theme::default();
    let needs = ViewNeeds::default();
    let mut harness = ui_harness((), egui::vec2(100.0, 100.0), move |ui, _| {
        let cx = ViewCx {
            linked: None,
            theme: &theme,
            host: &host,
            id: egui::Id::unique("c"),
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
        out.lock()
            .unwrap()
            .push(picture(ui, &cx, &one, &one.parts[0]));
    });
    harness.run_ok();
    seen.lock().unwrap().clone()
}

#[test]
fn without_layers_or_pixels_the_hosts_texture_shows() {
    let mut host = FakeHost::default();
    host.images.insert("k/a".into(), TextureId::User(7));
    let plain = SlicePart::made("content", "a.png", "image/png");
    assert!(
        pictures(host, plain.clone())
            .iter()
            .all(|t| *t == Some(TextureId::User(7)))
    );
    // Hidden layers only: still the file.
    let mut host = FakeHost::default();
    host.images.insert("k/a".into(), TextureId::User(7));
    host.rasters
        .insert("k/a".into(), Arc::new(Raster::new(2, 2)));
    let mut hidden = plain.clone();
    hidden.working = Some(WorkingInfo {
        layers: vec![layer("u", LayerKind::Strokes, false, json!({}))],
        ..WorkingInfo::default()
    });
    assert!(
        pictures(host, hidden.clone())
            .iter()
            .all(|t| *t == Some(TextureId::User(7)))
    );
    // Layers but no pixels from the host: the host's texture, as it is.
    let mut host = FakeHost::default();
    host.images.insert("k/a".into(), TextureId::User(7));
    let mut shown = hidden;
    shown.working.as_mut().unwrap().layers[0].visible = true;
    assert!(
        pictures(host, shown)
            .iter()
            .all(|t| *t == Some(TextureId::User(7)))
    );
}

#[test]
fn visible_layers_over_the_hosts_pixels_make_one_cached_composite() {
    let mut host = FakeHost::default();
    host.images.insert("k/a".into(), TextureId::User(7));
    host.rasters
        .insert("k/a".into(), Arc::new(Raster::new(4, 4)));
    host.layer_rasters
        .insert("picture".into(), Arc::new(Raster::new(1, 1)));
    let mut part = SlicePart::made("content", "a.png", "image/png");
    part.working = Some(WorkingInfo {
        layers: vec![
            layer(
                "u",
                LayerKind::Strokes,
                true,
                json!({"ops": [{"op": "set", "points": [[0, 0]], "color": "#ff0000"}]}),
            ),
            layer("picture", LayerKind::Image, true, json!({"x": 1, "y": 1})),
            layer("missing", LayerKind::Image, true, json!({})),
        ],
        ..WorkingInfo::default()
    });
    let seen = pictures(host, part);
    let first = seen[0].expect("a composite texture");
    assert_ne!(first, TextureId::User(7));
    assert!(
        seen.iter().all(|t| *t == Some(first)),
        "made once: {seen:?}"
    );
}

#[test]
fn a_composite_is_made_again_only_from_other_pixels_or_layers() {
    let base = Arc::new(Raster::new(2, 2));
    let pixels = Arc::new(Raster::new(1, 1));
    let made = |base: &Arc<Raster>, visible: bool, decoded: Vec<(&str, &Arc<Raster>)>| Made {
        at: ("k/a".into(), "content".into()),
        base: Arc::clone(base),
        layers: vec![layer("l", LayerKind::Image, visible, json!({}))],
        decoded: decoded
            .into_iter()
            .map(|(id, raster)| (id.to_owned(), Arc::clone(raster)))
            .collect(),
    };
    let kept = made(&base, true, vec![("l", &pixels)]);
    assert!(kept.same(&made(&base, true, vec![("l", &pixels)])));
    // Equal pixels elsewhere in memory are other pixels: kept ones are
    // held, so their memory is never another's.
    let twin = Arc::new(Raster::new(2, 2));
    assert!(!kept.same(&made(&twin, true, vec![("l", &pixels)])));
    assert!(!kept.same(&made(&base, false, vec![("l", &pixels)])));
    let other = Arc::new(Raster::new(1, 1));
    assert!(!kept.same(&made(&base, true, vec![("l", &other)])));
    assert!(!kept.same(&made(&base, true, vec![("m", &pixels)])));
    assert!(!kept.same(&made(&base, true, Vec::new())));
    let mut moved = made(&base, true, vec![("l", &pixels)]);
    moved.at.1 = "other".into();
    assert!(!kept.same(&moved));
}
