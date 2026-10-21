//! The live_view element: status overlays, frames from a fake frame host,
//! the dimmed last frame, `state`, `snapshot`, and values of the wrong
//! shape. Input, focus, size and visibility are in `live_input_tests`.

use std::collections::BTreeMap;

use egui::{Color32, ColorImage, Context, KeyboardShortcut, TextureHandle, TextureId, Ui};
use egui_kittest::kittest::Queryable;
use pipeui_core::diag::Diagnostic;
use pipeui_core::engine::{ElementEvent, Update};
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{SURFACE, SurfaceInput};
use serde_json::{Value, json};

use super::*;
use crate::controls::Controls;
use crate::frame::{CpuImage, FrameHost, NoFrames};
use crate::host::{Extension, ImageRequest, Picture, Surface};
use crate::live_view::{NO_APP, UNTITLED};

/// A frame the fake host holds.
pub(crate) struct FakeFrame {
    /// Width, height.
    pub size: [usize; 2],
    /// Bumped per frame.
    pub version: u64,
    /// Dropped so far.
    pub dropped: u64,
    /// Tight RGBA.
    pub rgba: Vec<u8>,
    /// A GPU texture instead of pixels.
    pub gpu: Option<TextureId>,
}

impl FakeFrame {
    /// A CPU frame of `size` filled with `colour`.
    pub fn filled(size: [usize; 2], colour: [u8; 4]) -> Self {
        Self {
            size,
            version: 1,
            dropped: 0,
            rgba: colour.repeat(size[0] * size[1]),
            gpu: None,
        }
    }
}

/// A frame host with scripted frames that records what reached it.
#[derive(Default)]
pub(crate) struct Fake {
    /// Frames by surface.
    pub frames: BTreeMap<String, FakeFrame>,
    /// Whether input goes on the fast path.
    pub fast: bool,
    /// What went on the fast path.
    pub delivered: Vec<SurfaceInput>,
    /// The views it came from.
    pub from: Vec<String>,
    /// The host's own reserved shortcuts.
    pub reserved: Vec<KeyboardShortcut>,
    /// What a GPU readback gives.
    pub readback: Option<ColorImage>,
}

impl FrameHost for Fake {
    fn frame(&mut self, surface: &str) -> Option<Frame<'_>> {
        let frame = self.frames.get(surface)?;
        let image = match frame.gpu {
            Some(id) => FrameImage::Texture(id),
            None => FrameImage::Cpu(CpuImage {
                rgba: &frame.rgba,
                stride: frame.size[0] * 4,
                base: 0,
                damage: &[],
            }),
        };
        Some(Frame {
            size: frame.size,
            version: frame.version,
            dropped: frame.dropped,
            image,
        })
    }

    fn input(&mut self, view: &str, _surface: &str, event: &SurfaceInput) -> bool {
        if self.fast {
            self.delivered.push(event.clone());
            self.from.push(view.to_owned());
        }
        self.fast
    }

    fn readback(&mut self, _surface: &str) -> Option<ColorImage> {
        self.readback.clone()
    }

    fn reserved(&self) -> &[KeyboardShortcut] {
        &self.reserved
    }
}

/// A standalone host with the fake frame host.
#[derive(Default)]
pub(crate) struct AppHost {
    /// Everything else.
    pub inner: StandaloneHost,
    /// The frames.
    pub fake: Fake,
}

impl RenderHost for AppHost {
    fn controls(&self) -> &dyn Controls {
        self.inner.controls()
    }
    fn theme(&self) -> &Theme {
        self.inner.theme()
    }
    fn surface(&mut self, ui: &mut Ui, surface: Surface<'_>) -> Vec<(String, Payload)> {
        self.inner.surface(ui, surface)
    }
    fn image(&mut self, ctx: &Context, request: &ImageRequest<'_>) -> Picture {
        self.inner.image(ctx, request)
    }
    fn approvals(&mut self, ui: &mut Ui) {
        self.inner.approvals(ui);
    }
    fn ask_fix(&mut self, node: &str, issue: &Diagnostic) {
        self.inner.ask_fix(node, issue);
    }
    fn extension(&mut self, ui: &mut Ui, extension: Extension<'_>) -> Vec<(String, Payload)> {
        self.inner.extension(ui, extension)
    }
    fn frames(&mut self) -> Option<&mut dyn FrameHost> {
        Some(&mut self.fake)
    }
}

/// An app view panel under test.
pub(crate) struct AppBench {
    pub view: PanelView,
    pub host: AppHost,
    pub events: Vec<ElementEvent>,
    /// Textures the test made, kept alive.
    pub textures: Vec<TextureHandle>,
    /// The keys and text left in the input after the panel drew.
    pub leftover: Vec<egui::Event>,
    /// A popup's rect over the panel, when there is one.
    pub cover: Option<egui::Rect>,
}

/// A harness of 800×600 drawing `ui` with a fake frame host, 60 steps
/// a second.
pub(crate) fn app_harness(ui: Value) -> Harness<'static, AppBench> {
    let bench = AppBench {
        view: PanelView::new(&compiled(ui)),
        host: AppHost::default(),
        events: Vec::new(),
        textures: Vec::new(),
        leftover: Vec::new(),
        cover: None,
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(800.0, 600.0))
        .with_max_steps(64)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, bench: &mut AppBench| {
                let events = bench.view.show(ui, &mut bench.host);
                bench.events.extend(events);
                let typed = |event: &&egui::Event| {
                    matches!(event, egui::Event::Key { .. } | egui::Event::Text(_))
                };
                let left: Vec<egui::Event> =
                    ui.input(|input| input.events.iter().filter(typed).cloned().collect());
                bench.leftover.extend(left);
                if let Some(cover) = bench.cover {
                    egui::Area::new(egui::Id::unique("cover"))
                        .fixed_pos(cover.min)
                        .show(ui.ctx(), |ui| ui.allocate_space(cover.size()));
                }
            },
            bench,
        );
    harness.run_ok();
    harness
}

/// The view element most tests draw: `view`, 222 tall, so its box is
/// 798×198 under the 22-point strip.
pub(crate) fn element(extra: Value) -> Value {
    let mut element = json!({"kind": "live_view", "id": "view", "height": 222});
    for (key, value) in extra.as_object().into_iter().flatten() {
        element[key] = value.clone();
    }
    element
}

/// A descriptor of `status` for surface `s1`, a 200×100 frame, with
/// `extra` fields.
pub(crate) fn descriptor(status: &str, extra: Value) -> Payload {
    let mut value = json!({
        "surface": "s1", "panel": "p", "producer": "game", "profile": "file",
        "width": 200, "height": 100, "scale": 1.0, "format": "rgba8",
        "generation": 1, "status": status, "title": "Game"
    });
    for (key, field) in extra.as_object().into_iter().flatten() {
        value[key] = field.clone();
    }
    Payload::json_as(decode::mime(SURFACE), &value)
}

/// Put `payload` on the view's `src` and settle.
pub(crate) fn src(harness: &mut Harness<'static, AppBench>, payload: Payload) {
    harness
        .state_mut()
        .view
        .apply(vec![value("view", "src", payload)]);
    harness.run_ok();
}

/// Every event so far as `(port, value)`, emptied; `snapshot`'s bytes as
/// their length.
pub(crate) fn drain(harness: &mut Harness<'static, AppBench>) -> Vec<(String, Value)> {
    std::mem::take(&mut harness.state_mut().events)
        .into_iter()
        .map(|event| {
            let value = match event.signal.as_json() {
                Ok(value) => value,
                Err(_) => json!(event.signal.len()),
            };
            (event.port, value)
        })
        .collect()
}

/// The events on `port` so far, the rest kept.
pub(crate) fn on(harness: &mut Harness<'static, AppBench>, port: &str) -> Vec<Value> {
    let events = std::mem::take(&mut harness.state_mut().events);
    let (wanted, rest): (Vec<_>, Vec<_>) = events.into_iter().partition(|event| event.port == port);
    harness.state_mut().events = rest;
    wanted
        .into_iter()
        .map(|event| event.signal.as_json().unwrap_or(Value::Null))
        .collect()
}

/// Give surface `s1` a frame.
pub(crate) fn show(harness: &mut Harness<'static, AppBench>, frame: FakeFrame) {
    harness
        .state_mut()
        .host
        .fake
        .frames
        .insert("s1".into(), frame);
    harness.run_ok();
}

/// The colour every textured mesh drawn with `texture` was tinted.
fn tints(harness: &Harness<'static, AppBench>, texture: TextureId) -> Vec<Color32> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id == texture => {
                mesh.vertices.first().map(|vertex| vertex.color)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_status_shows_until_the_first_frame() {
    let mut harness = app_harness(element(json!({"placeholder": "Press Run"})));
    harness.get_by_label(&format!("{UNTITLED}: Not running"));
    harness.get_by_label("Press Run");
    src(&mut harness, descriptor("waiting", json!({})));
    harness.get_by_label("Game: Waiting");
    harness.get_by_label("Waiting for the program to connect");
    harness.get_by_label("Press Run");
    src(&mut harness, descriptor("live", json!({})));
    harness.get_by_label("Game: Live");
    harness.get_by_label("Waiting for the first frame");
    src(&mut harness, descriptor("stalled", json!({"title": null})));
    harness.get_by_label("game: Stalled");
    harness.get_by_label("The program stopped sending frames");
    let failed = json!({"error": {"code": "timeout", "message": "The app never connected"}});
    src(&mut harness, descriptor("ended", failed));
    harness.get_by_label("Game: Ended");
    harness.get_by_label("The program has ended");
    harness.get_by_label("The app never connected");
    src(
        &mut harness,
        descriptor("ended", json!({"title": "", "producer": ""})),
    );
    harness.get_by_label(&format!("{UNTITLED}: Ended"));
    let bare = app_harness(element(json!({})));
    bare.get_by_label(NO_APP);
}

#[test]
fn frames_show_in_place_of_the_status_and_dim_once_ended() {
    let mut harness = app_harness(element(json!({"placeholder": "Press Run"})));
    src(&mut harness, descriptor("live", json!({})));
    show(
        &mut harness,
        FakeFrame::filled([200, 100], [10, 200, 30, 255]),
    );
    harness.get_by_label("Game: Live");
    assert!(harness.query_by_label("Press Run").is_none());
    assert!(
        harness
            .query_by_label("Waiting for the first frame")
            .is_none()
    );
    let texture = |harness: &Harness<'static, AppBench>| {
        harness
            .output()
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Mesh(mesh) if matches!(mesh.texture_id, TextureId::Managed(id) if id > 0) => {
                    Some(mesh.texture_id)
                }
                _ => None,
            })
            .unwrap()
    };
    let drawn = texture(&harness);
    assert_eq!(tints(&harness, drawn), [Color32::WHITE]);
    // Stalled keeps the frame; a reconnect waits on it.
    src(&mut harness, descriptor("stalled", json!({})));
    assert_eq!(tints(&harness, drawn), [Color32::WHITE]);
    src(&mut harness, descriptor("ended", json!({})));
    harness.get_by_label("The program has ended");
    assert!(harness.query_by_label("Press Run").is_none());
    assert_eq!(tints(&harness, drawn), [crate::live_view::overlay::DIMMED]);
    // A new run keeps the old frame until its own arrives.
    src(
        &mut harness,
        descriptor("waiting", json!({"surface": "s2"})),
    );
    assert_eq!(tints(&harness, drawn), [Color32::WHITE]);
}

#[test]
fn gpu_frames_draw_the_hosts_texture() {
    let mut harness = app_harness(element(json!({"fit": "pixel"})));
    let handle = harness.ctx.load_texture(
        "gpu",
        ColorImage::filled([4, 4], Color32::BLUE),
        egui::TextureOptions::NEAREST,
    );
    let id = handle.id();
    harness.state_mut().textures.push(handle);
    src(&mut harness, descriptor("live", json!({})));
    let frame = FakeFrame {
        gpu: Some(id),
        ..FakeFrame::filled([200, 100], [0; 4])
    };
    show(&mut harness, frame);
    assert_eq!(tints(&harness, id), [Color32::WHITE]);
}

#[test]
fn values_of_the_wrong_shape_show_an_error_strip() {
    let mut harness = app_harness(element(json!({})));
    let partial = Payload::json_as(decode::mime(SURFACE), &json!({"surface": "s1"}));
    src(&mut harness, partial);
    harness.get_by_label_contains("This view's src isn't a live view");
    harness.get_by_label(&format!("{UNTITLED}: Not running"));
    src(&mut harness, typed(SURFACE, "not json"));
    harness.get_by_label_contains("isn't a live view");
    // A frame whose pixels don't fit its size.
    src(&mut harness, descriptor("live", json!({})));
    let mut frame = FakeFrame::filled([200, 100], [1, 2, 3, 255]);
    frame.rgba.truncate(10);
    show(&mut harness, frame);
    harness.get_by_label_contains("don't fit 200×100");
}

#[test]
fn state_reports_status_rate_and_dropped_frames() {
    let mut harness = app_harness(element(json!({})));
    src(&mut harness, descriptor("live", json!({"dropped": 3})));
    let state = on(&mut harness, "state");
    assert_eq!(
        state,
        [
            json!({"status": "live", "fps": 0.0, "dropped": 3, "profile": "file", "width": 200, "height": 100})
        ]
    );
    let mut frame = FakeFrame::filled([200, 100], [0, 0, 0, 255]);
    frame.dropped = 5;
    show(&mut harness, frame);
    assert_eq!(on(&mut harness, "state")[0]["dropped"], 5);
    // A new frame every step for over a second, at 60 steps a second.
    for version in 2..80 {
        harness
            .state_mut()
            .host
            .fake
            .frames
            .get_mut("s1")
            .unwrap()
            .version = version;
        harness.step();
    }
    let rates: Vec<f64> = on(&mut harness, "state")
        .iter()
        .filter_map(|state| state["fps"].as_f64())
        .collect();
    assert!(
        rates.iter().any(|fps| (55.0..=65.0).contains(fps)),
        "{rates:?}"
    );
    src(&mut harness, descriptor("ended", json!({})));
    assert_eq!(on(&mut harness, "state")[0]["fps"], 0.0);
    src(&mut harness, descriptor("ended", json!({})));
    assert_eq!(on(&mut harness, "state"), Vec::<Value>::new());
}

/// Step until `port` has emitted, at most a second of real time.
fn wait_for(harness: &mut Harness<'static, AppBench>, port: &str) -> Vec<ElementEvent> {
    for _ in 0..200 {
        harness.step();
        let events = &harness.state().events;
        if events.iter().any(|event| event.port == port) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let events = std::mem::take(&mut harness.state_mut().events);
    events
        .into_iter()
        .filter(|event| event.port == port)
        .collect()
}

/// A capture event for the view.
fn capture() -> Update {
    Update::Port {
        node: "view".into(),
        port: "capture".into(),
        signal: pipeui_core::payload::Signal::Event(Payload::json(&json!(true))),
    }
}

/// The pixels of a PNG.
fn decoded(png: &Payload) -> (u32, u32, Vec<u8>) {
    let image = image::load_from_memory(&png.data).unwrap().to_rgba8();
    (image.width(), image.height(), image.into_raw())
}

#[test]
fn capture_snapshots_the_frame_as_png() {
    let mut harness = app_harness(element(json!({})));
    src(&mut harness, descriptor("live", json!({})));
    // Nothing to capture yet: it waits for a frame.
    harness.state_mut().view.apply(vec![capture()]);
    harness.run_steps(3);
    assert!(on(&mut harness, "snapshot").is_empty());
    show(&mut harness, FakeFrame::filled([3, 2], [10, 20, 30, 255]));
    let snapshot = wait_for(&mut harness, "snapshot");
    assert_eq!(snapshot.len(), 1);
    assert_eq!(snapshot[0].signal.mime.essence(), "image/png");
    assert_eq!(
        decoded(&snapshot[0].signal),
        (3, 2, [10, 20, 30, 255].repeat(6))
    );
    // A GPU frame is read back through the host.
    let frame = FakeFrame {
        gpu: Some(TextureId::User(9)),
        ..FakeFrame::filled([2, 1], [0; 4])
    };
    show(&mut harness, frame);
    harness.state_mut().view.apply(vec![capture()]);
    harness.run_steps(3);
    assert!(on(&mut harness, "snapshot").is_empty());
    harness.state_mut().host.fake.readback =
        Some(ColorImage::filled([2, 1], Color32::from_rgb(200, 100, 50)));
    let snapshot = wait_for(&mut harness, "snapshot");
    assert_eq!(
        decoded(&snapshot[0].signal),
        (2, 1, [200, 100, 50, 255].repeat(2))
    );
}

#[test]
fn hosts_without_frames_show_status_only() {
    let mut host = StandaloneHost::default();
    assert!(host.frames().is_none());
    host.frames = Some(Box::new(NoFrames));
    let frames = host.frames().unwrap();
    assert!(frames.frame("s1").is_none());
    let focus = SurfaceInput::Focus { focused: true };
    assert!(!frames.input("view", "s1", &focus));
    assert!(frames.readback("s1").is_none());
    assert!(frames.reserved().is_empty());
    let view = PanelView::new(&compiled(element(json!({}))));
    let mut harness = bench(view, host);
    apply(
        &mut harness,
        vec![value("view", "src", descriptor("live", json!({})))],
    );
    harness.get_by_label("Waiting for the first frame");
    // A capture with no frames to take gives up.
    harness.state_mut().view.apply(vec![capture()]);
    harness.run_ok();
    assert!(
        take(&mut harness)
            .iter()
            .all(|(_, port, _)| port != "snapshot")
    );
}
