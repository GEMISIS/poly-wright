//! Pictures, web surfaces and host extensions.

use egui_kittest::kittest::Queryable;
use pipeui_core::engine::Update;
use pipeui_core::payload::{Payload, Signal};
use pipeui_core::wellknown::FILE_REF;
use serde_json::json;

use super::*;
use crate::host::{ImageKey, ImageRequest, ImageSource, Picture, surface_note, unknown_note};
use crate::media::{LOADING, NO_PICTURE, contained, cropped};

fn red(ctx: &egui::Context, cache: &mut ImageCache, key: ImageKey, size: [usize; 2]) {
    cache.insert(
        ctx,
        key,
        egui::ColorImage::new(size, vec![egui::Color32::RED; size[0] * size[1]]),
    );
}

#[test]
fn images_load_through_the_host_and_report_hits() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "image", "id": "a", "src": "a.png", "alt": "Contained", "height": 100},
        {"kind": "image", "id": "b", "src": "b.png", "alt": "Covered", "fit": "cover", "height": 100},
        {"kind": "image", "id": "c", "src": "c.png", "alt": "Filled", "fit": "fill"},
        {"kind": "image", "id": "bytes", "alt": "Bytes"},
        {"kind": "image", "id": "file", "alt": "File"},
        {"kind": "image", "id": "gone", "src": "gone.png", "alt": "Gone"}
    ]}));
    assert_eq!(harness.get_all_by_label(NO_PICTURE).count(), 2);
    let png = typed("image/png", "not really a png");
    apply(
        &mut harness,
        vec![
            value("bytes", "value", Payload::text("ignored")),
            value("bytes", "src", png.clone()),
            value("file", "src", typed(FILE_REF, r#"{"path": "pics/f.png"}"#)),
        ],
    );
    assert_eq!(harness.get_all_by_label(LOADING).count(), 6);
    let wanted = harness.state_mut().host.images.take_wanted();
    let keys: Vec<ImageKey> = wanted.iter().map(|wanted| wanted.key.clone()).collect();
    assert!(keys.contains(&ImageKey::Hash(png.hash())));
    assert!(keys.contains(&ImageKey::Path("pics/f.png".into())));
    // A host reads a picture asked for by path from its file.
    assert_eq!(
        ImageKey::Path("pics/f.png".into()).path(),
        Some("pics/f.png")
    );
    assert_eq!(ImageKey::Hash(png.hash()).path(), None);
    assert!(
        wanted
            .iter()
            .any(|wanted| wanted.bytes.as_ref() == Some(&png))
    );
    let ctx = harness.ctx.clone();
    {
        let images = &mut harness.state_mut().host.images;
        red(&ctx, images, ImageKey::Path("a.png".into()), [40, 10]);
        red(&ctx, images, ImageKey::Path("b.png".into()), [40, 10]);
        red(&ctx, images, ImageKey::Path("c.png".into()), [10, 40]);
        images.fail(ImageKey::Path("gone.png".into()), Picture::Missing);
    }
    harness.run_ok();
    harness.get_by_label("Missing: gone.png");
    let rect = harness.get_by_label("Contained").rect();
    click_at(
        &mut harness,
        rect.min + egui::vec2(rect.width() / 2.0, rect.height() / 4.0),
    );
    assert_eq!(
        take(&mut harness),
        [ev(
            "a",
            "click",
            pointer("click", Some(json!({"x": 0.5, "y": 0.25})))
        )]
    );
    harness.get_by_label("Covered");
    harness.get_by_label("Filled");
    harness
        .state_mut()
        .host
        .images
        .forget(&ImageKey::Path("a.png".into()));
    harness.run_ok();
    assert_eq!(harness.state_mut().host.images.take_wanted().len(), 1);
}

#[test]
fn picture_geometry() {
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 50.0));
    assert_eq!(contained(4.0, rect).size(), egui::vec2(100.0, 25.0));
    assert_eq!(contained(1.0, rect).size(), egui::vec2(50.0, 50.0));
    assert_eq!(
        cropped(4.0, 2.0),
        egui::Rect::from_min_max(egui::pos2(0.25, 0.0), egui::pos2(0.75, 1.0))
    );
    assert_eq!(
        cropped(1.0, 2.0),
        egui::Rect::from_min_max(egui::pos2(0.0, 0.25), egui::pos2(1.0, 0.75))
    );
    assert_eq!(Picture::Loading.ready(), None);
    let request = ImageRequest {
        node: None,
        source: ImageSource::Path("x"),
        pixels: false,
    };
    let mut cache = ImageCache::new();
    assert_eq!(cache.get(&request), Picture::Loading);
    assert_eq!(cache.get(&request), Picture::Loading);
    assert_eq!(cache.take_wanted().len(), 1);
}

fn signal(node: &str, port: &str, signal: Signal) -> Update {
    Update::Port {
        node: node.to_owned(),
        port: port.to_owned(),
        signal,
    }
}

#[test]
fn web_surfaces_are_placed_and_fed() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "video", "id": "v", "src": "demo.mp4", "height": 200},
        {"kind": "audio", "id": "a"},
        {"kind": "model3d"},
        {"kind": "webview", "id": "w", "fill": true}
    ]}));
    harness.get_by_label("video: demo.mp4");
    harness.get_by_label("audio: nothing to play yet");
    harness.get_by_label(&surface_note("model3d"));
    let surfaces = harness.state().host.surfaces.clone();
    assert_eq!(surfaces["v"].height(), 200.0);
    assert_eq!(surfaces["a"].height(), crate::media::SURFACE_HEIGHT);
    assert!(surfaces["w"].height() >= 120.0);
    assert!(surfaces.contains_key("/ui/children/2"));
    let play = Payload::json(&json!(true));
    harness.state_mut().host.surface_events.insert(
        "v".into(),
        vec![("time".into(), Payload::json(&json!(1.5)))],
    );
    apply(
        &mut harness,
        vec![
            signal("v", "play", Signal::Event(play.clone())),
            value("v", "muted", Payload::json(&json!(true))),
        ],
    );
    assert_eq!(take(&mut harness), [ev("v", "time", json!(1.5))]);
    assert_eq!(
        harness.state().host.surface_inbox["v"],
        [("play".to_owned(), Signal::Event(play))]
    );
}

/// The live run's Audio preview showed only "audio (web surface)": a
/// sound can't play off screen, but its placeholder names the file it
/// would play and how long it runs, from its source's file ref.
#[test]
fn a_sound_s_placeholder_names_its_file_and_length() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "audio", "id": "a"},
        {"kind": "video", "id": "v"}
    ]}));
    let file = |path: &str, extra: serde_json::Value| {
        let mut file = json!({"path": path, "mime": "audio/ogg", "size": 3});
        if let (Some(file), Some(extra)) = (file.as_object_mut(), extra.as_object()) {
            file.extend(extra.clone());
        }
        Payload::json_as(pipeui_core::Mime::parse(FILE_REF).unwrap(), &file)
    };
    apply(
        &mut harness,
        vec![
            value(
                "a",
                "src",
                file("audio/emberwood-theme.ogg", json!({"duration_ms": 90_400})),
            ),
            value("v", "src", file("", json!({}))),
        ],
    );
    harness.get_by_label("audio: emberwood-theme.ogg, 1:31");
    harness.get_by_label("video: nothing to play yet");
    apply(
        &mut harness,
        vec![value("v", "src", file("clips/intro.mp4", json!({})))],
    );
    harness.get_by_label("video: intro.mp4");
}

#[test]
fn a_surface_inbox_is_capped_while_off_screen() {
    let mut harness = harness(json!({"kind": "tabs", "labels": ["A", "B"], "children": [
        {"kind": "text", "text": "Front"},
        {"kind": "video", "id": "v"}
    ]}));
    let many: Vec<Update> = (0..INBOX_CAP + 5)
        .map(|at| signal("v", "seek", Signal::Event(Payload::json(&json!(at)))))
        .collect();
    apply(&mut harness, many);
    harness.get_by_label("B").click();
    harness.run_ok();
    let inbox = &harness.state().host.surface_inbox["v"];
    assert_eq!(inbox.len(), INBOX_CAP);
    assert_eq!(inbox[0].1, Signal::Event(Payload::json(&json!(5))));
}

#[test]
fn unknown_kinds_go_to_the_host() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "diagram", "id": "d"}
    ]}));
    harness.get_by_label(&unknown_note("diagram"));
    assert!(take(&mut harness).is_empty());
}

#[test]
fn a_missing_picture_names_the_file_its_port_named_or_says_none_was_made() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "image", "id": "named", "alt": "Named"},
        {"kind": "image", "id": "unmade", "alt": "Unmade"}
    ]}));
    apply(
        &mut harness,
        vec![
            value(
                "named",
                "src",
                typed(FILE_REF, r#"{"path": "art/frame.png"}"#),
            ),
            value("unmade", "src", typed(FILE_REF, r#"{"path": ""}"#)),
        ],
    );
    {
        let images = &mut harness.state_mut().host.images;
        images.fail(ImageKey::Path("art/frame.png".into()), Picture::Missing);
        images.fail(ImageKey::Path(String::new()), Picture::Missing);
    }
    harness.run_ok();
    harness.get_by_label("Missing: art/frame.png");
    harness.get_by_label(NO_PICTURE);
}
