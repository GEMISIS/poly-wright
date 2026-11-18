use egui::{Role, vec2};
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{PartStatus, SlicePart};
use serde_json::json;

use super::*;
use crate::tests::{FakeHost, ViewBench, item, view_harness};

fn file(kind: &str, path: &str, mime: &str, status: PartStatus) -> ModelSlice {
    let mut one = item(kind, "a", json!({"title": "A"}));
    let mut part = SlicePart::made("content", path, mime);
    part.status = status;
    one.parts.push(part);
    ModelSlice::Asset {
        item: one,
        slot: "content".into(),
    }
}

fn with_frames(slice: ModelSlice, frames: &[&str]) -> ViewBench {
    let mut bench = ViewBench::new(slice);
    let mut host = FakeHost::default();
    for source in frames {
        host.frames
            .insert((*source).into(), egui::TextureId::Managed(0));
    }
    bench.host = host;
    bench
}

fn surface_of(harness: &egui_kittest::Harness<'static, ViewBench>) -> Option<SurfacePlacement> {
    harness
        .state()
        .responses
        .iter()
        .find_map(|r| r.surface.clone())
}

fn draw(
    view: impl ViewComponent + 'static,
    bench: ViewBench,
) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(view, bench, vec2(480.0, 700.0))
}

#[test]
fn a_video_shows_its_frame_leaves_room_for_a_player_and_has_a_timeline() {
    let video = || file("clip", "film/a.mp4", "video/mp4", PartStatus::Made);
    let mut bench = with_frames(video(), &["clip/a"]);
    bench.host.durations.insert("clip/a".into(), 4000);
    let harness = draw(Video, bench);
    let placed = surface_of(&harness).expect("a surface");
    assert_eq!(placed.kind, SurfaceKind::Video);
    assert_eq!(placed.slot.as_deref(), Some("content"));
    assert!(harness.query_by_label("Timeline, 0:04.0").is_some());
    // No frame yet: its name.
    let harness = draw(Video, with_frames(video(), &[]));
    assert!(harness.query_by_label("a.mp4").is_some());
    let harness = draw(
        Video,
        ViewBench::new(file("clip", "film/a.mp4", "video/mp4", PartStatus::Missing)),
    );
    assert!(harness.query_by_label("Not made yet").is_some());
    assert!(surface_of(&harness).is_none());
    let harness = draw(Video, ViewBench::new(ModelSlice::Pending));
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = draw(
        Video,
        ViewBench::new(ModelSlice::Collection { items: vec![] }),
    );
    assert!(
        harness
            .query_by_label("view.video cannot show a list of items")
            .is_some()
    );
}

#[test]
fn a_model_shows_a_thumbnail_and_leaves_room_for_a_viewer() {
    let model = || file("mesh", "m/a.glb", "model/gltf-binary", PartStatus::Made);
    let harness = draw(Model3d, with_frames(model(), &["mesh/a"]));
    assert_eq!(surface_of(&harness).unwrap().kind, SurfaceKind::Model);
    let mut poster = ViewBench::new(model());
    poster
        .host
        .images
        .insert("mesh/a".into(), egui::TextureId::Managed(0));
    let harness = draw(Model3d, poster);
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "3D model a.glb")
            .is_some()
    );
    let harness = draw(Model3d, ViewBench::new(model()));
    assert!(
        harness
            .query_all_by_label("3D model a.glb")
            .next()
            .is_some()
    );
    let harness = draw(
        Model3d,
        ViewBench::new(file(
            "mesh",
            "m/a.glb",
            "model/gltf-binary",
            PartStatus::Missing,
        )),
    );
    assert!(harness.query_by_label("Not made yet").is_some());
    let harness = draw(Model3d, ViewBench::new(ModelSlice::Pending));
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = draw(
        Model3d,
        ViewBench::new(ModelSlice::Collection { items: vec![] }),
    );
    assert!(
        harness
            .query_by_label("view.model3d cannot show a list of items")
            .is_some()
    );
}

#[test]
fn a_preview_shows_the_latest_frame_of_its_command_or_item() {
    let mut bench = with_frames(ModelSlice::Pending, &["command/run-game"])
        .props(json!({"command": "command/run-game"}));
    bench.needs.navigate = true;
    let mut harness = draw(PreviewFrame, bench);
    let placed = surface_of(&harness).unwrap();
    assert_eq!(placed.kind, SurfaceKind::Preview);
    assert_eq!(placed.source, "command/run-game");
    let rect = harness
        .get_by_role_and_label(Role::Image, "Live preview")
        .rect();
    crate::tests::media_panels::drag(&mut harness, rect.center(), rect.center() + vec2(20.0, 0.0));
    assert!(harness.state().responses.iter().any(|r| r.pan.is_some()));
    // Not running: a note, and the room is still left.
    let bound = ViewBench::new(ModelSlice::Item {
        item: item("game", "g", json!({})),
    });
    let harness = draw(PreviewFrame, bound);
    assert!(
        harness
            .query_all_by_label("Not running: start it to see it here")
            .next()
            .is_some()
    );
    assert_eq!(surface_of(&harness).unwrap().source, "game/g");
}

#[test]
fn a_web_view_leaves_its_room_for_the_host() {
    let harness = draw(
        Web,
        ViewBench::new(ModelSlice::Pending).props(json!({"entry": "web/index.html"})),
    );
    let placed = surface_of(&harness).unwrap();
    assert_eq!(placed.kind, SurfaceKind::Web);
    assert_eq!(placed.source, "web/index.html");
    assert!(harness.query_by_label("Web view: web/index.html").is_some());
    // In a short room it keeps its own height.
    let harness = view_harness(Web, ViewBench::new(ModelSlice::Pending), vec2(300.0, 120.0));
    assert_eq!(surface_of(&harness).unwrap().rect.height(), SURFACE_HEIGHT);
}

#[test]
fn a_video_beside_a_cover_is_asked_for_by_its_own_place() {
    let mut one = item("clip", "a", json!({}));
    for (path, mime) in [("a.png", "image/png"), ("a.mp4", "video/mp4")] {
        one.parts.push(SlicePart::made("content", path, mime));
    }
    let slice = ModelSlice::Asset {
        item: one,
        slot: "content".into(),
    };
    let mut bench = with_frames(slice, &["clip/a"]);
    bench.host.durations.insert("clip/a".into(), 4000);
    let harness = draw(Video, bench);
    let timed = harness.state().host.timed.borrow().clone();
    assert!(!timed.is_empty());
    assert!(
        timed.iter().all(|ask| ask == "clip/a@content#2"),
        "{timed:?}"
    );
    assert_eq!(
        surface_of(&harness).and_then(|placed| placed.slot),
        Some("content#2".to_owned())
    );
}

#[test]
fn a_video_that_can_not_be_shown_says_so_and_offers_no_player_or_strip() {
    let mut bench = with_frames(
        file("clip", "film/a.mp4", "video/mp4", PartStatus::Made),
        &[],
    );
    bench.host.frames_failed.insert("clip/a".into());
    bench.host.durations.insert("clip/a".into(), 4000);
    let harness = draw(Video, bench);
    assert!(harness.query_by_label(CANT_SHOW).is_some());
    assert!(surface_of(&harness).is_none());
    assert!(harness.query_by_label("Timeline, 0:04.0").is_none());
}

#[test]
fn a_video_fills_its_room_under_the_strip_or_keeps_its_shape() {
    // Elsewhere: 16 by 9, at most the surface height.
    assert_eq!(video_height(320.0, 900.0, false, 32.0), 180.0);
    assert_eq!(video_height(1200.0, 900.0, false, 32.0), SURFACE_HEIGHT);
    // Filling a room with an end: what the strip leaves, at least the
    // least well; a room with no end is the shape's.
    assert_eq!(video_height(320.0, 400.0, true, 32.0), 368.0);
    assert_eq!(video_height(320.0, 100.0, true, 32.0), MIN_FILLED);
    assert_eq!(video_height(320.0, f32::INFINITY, true, 32.0), 180.0);
}

#[test]
fn a_video_that_fills_its_room_puts_the_player_on_the_frame_not_the_well() {
    let mut bench = with_frames(
        file("clip", "film/a.mp4", "video/mp4", PartStatus::Made),
        &["clip/a"],
    );
    bench.fill = true;
    let harness = view_harness(Video, bench, vec2(480.0, 400.0));
    let placed = surface_of(&harness).expect("a surface");
    let shape = placed.rect.width() / placed.rect.height();
    assert!((shape - WIDESCREEN).abs() < 0.01, "{shape}");
}
