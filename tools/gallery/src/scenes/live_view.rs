//! pipeui's `live_view` element as a panel shows it: a game's live frame
//! (a deterministic picture standing in for the app's), a view whose app
//! hasn't connected yet, and a real fake app's frame, through a hub view
//! and the window's own frame host.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use eframe::egui::{self, Margin, Ui};
use pipeui_egui::{CpuImage, Frame, FrameHost, FrameImage, NoFrames};
use pipeui_surface::fake::{FakeApp, Script};
use pipeui_surface::{
    Event, Hub, HubConfig, LiveView, Seams, Size, SurfaceRegistry, View, ViewConfig,
};
use polywright_ui::{LiveFrames, live_view_preview};
use polywright_ui::theme::{Tone, space};
use polywright_ui::widgets::{Header, page_header, tag};
use serde_json::{Value, json};

use super::{Kind, Scene};

/// The live view scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "live-view-live",
            kind: Kind::Ui(live),
        },
        Scene {
            name: "live-view-waiting",
            kind: Kind::Ui(waiting),
        },
        Scene {
            name: "live-view-fakeapp",
            kind: Kind::Ui(fake_app),
        },
    ]
}

/// The generated frame's size.
const SIZE: [usize; 2] = [640, 360];

/// One deterministic frame: dusk over hills, with a sun.
struct Generated(Vec<u8>);

impl Generated {
    fn new() -> Self {
        let [width, height] = SIZE;
        let mut rgba = Vec::with_capacity(width * height * 4);
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| {
            [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
        };
        for y in 0..height {
            for x in 0..width {
                let (fx, fy) = (x as f32 / width as f32, y as f32 / height as f32);
                let mut colour = mix([24.0, 32.0, 84.0], [246.0, 150.0, 92.0], fy * 1.4);
                let (sx, sy) = ((fx - 0.68) * 16.0 / 9.0, fy - 0.52);
                let sun = (sx * sx + sy * sy).sqrt();
                if sun < 0.11 {
                    colour = mix([255.0, 236.0, 170.0], [255.0, 200.0, 120.0], sun / 0.11);
                }
                let far = 0.62 + 0.06 * (fx * 9.0).sin() + 0.03 * (fx * 23.0 + 1.0).sin();
                let near = 0.74 + 0.05 * (fx * 5.0 + 2.0).sin() + 0.02 * (fx * 31.0).sin();
                if fy > far {
                    colour = mix([70.0, 52.0, 96.0], [44.0, 34.0, 70.0], (fy - far) * 4.0);
                }
                if fy > near {
                    colour = mix([28.0, 22.0, 44.0], [14.0, 12.0, 24.0], (fy - near) * 3.0);
                }
                let grid = fy > 0.86 && ((x % 40) == 0 || (y % 12) == 0);
                if grid {
                    colour = mix(colour, [120.0, 92.0, 200.0], 0.5);
                }
                rgba.extend(colour.map(|c| c as u8));
                rgba.push(255);
            }
        }
        Self(rgba)
    }
}

impl FrameHost for Generated {
    fn frame(&mut self, _surface: &str) -> Option<Frame<'_>> {
        Some(Frame {
            size: SIZE,
            version: 1,
            dropped: 0,
            image: FrameImage::Cpu(CpuImage {
                rgba: &self.0,
                stride: SIZE[0] * 4,
                base: 0,
                damage: &[],
            }),
        })
    }
}

/// A descriptor for the game's run, in `status`.
fn descriptor(status: &str) -> Value {
    json!({
        "surface": "s_5k2v7q3h8m4n1x6c9b0z2r7t4w", "panel": "game-preview", "producer": "game",
        "profile": "file", "width": SIZE[0], "height": SIZE[1], "scale": 2.0, "format": "bgra8",
        "generation": 1, "status": status, "title": "Hill Climb · level 3"
    })
}

/// The page around the view.
fn page(ui: &mut Ui, subtitle: &str, src: &Value, frames: &mut dyn FrameHost) {
    let element = json!({
        "kind": "live_view", "height": 460,
        "placeholder": "Press Run to start the game"
    });
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S8 as i8, 0))
        .show(ui, |ui| {
            let mut actions = |ui: &mut Ui| {
                tag(ui, "live_view", Tone::Neutral);
            };
            page_header(
                ui,
                Header {
                    title: "Game preview",
                    subtitle: Some(subtitle),
                    actions: Some(&mut actions),
                    ..Default::default()
                },
            );
            ui.add_space(space::S20);
            live_view_preview(ui, &element, src, frames);
        });
}

fn live(ui: &mut Ui) {
    let mut frames = Generated::new();
    let subtitle = "The game runs in its own process and draws here. Click it to play.";
    page(ui, subtitle, &descriptor("live"), &mut frames);
}

fn waiting(ui: &mut Ui) {
    let subtitle = "Starting the game. It shows here once it connects.";
    page(ui, subtitle, &descriptor("waiting"), &mut NoFrames);
}

/// A fake app drawing into a hub view, and the frames the window keeps.
struct Running {
    /// The view.
    view: Arc<View>,
    /// The UI's side of it.
    live: Arc<LiveView>,
    /// The window's frame host, over the registry.
    frames: LiveFrames,
    /// The app, kept running.
    _app: FakeApp,
}

/// The fake app, started on first use, with its first frame in.
fn running() -> &'static Mutex<Running> {
    static RUNNING: OnceLock<Mutex<Running>> = OnceLock::new();
    RUNNING.get_or_init(|| {
        let size = Size::new(SIZE[0] as u32, SIZE[1] as u32, 1.0);
        let hub = Hub::new(HubConfig::default(), Seams::default());
        let view = Arc::new(hub.open(ViewConfig::new(size), Vec::new()).expect("a view"));
        let live = Arc::new(LiveView::new(Arc::clone(&view), Box::new(|_| {})));
        let registry = Arc::new(SurfaceRegistry::new(Arc::new(|| {})));
        registry.insert(Arc::clone(&live));
        let app = FakeApp::launch(view.env(), Script::default());
        loop {
            match view.wait_event(Duration::from_secs(20)) {
                Some(Event::FrameReady(ready)) => {
                    live.frame_ready(ready);
                    break;
                }
                Some(_) => {}
                None => panic!("the fake app sent no frame"),
            }
        }
        let mut frames = LiveFrames::default();
        frames.set_registry(Some(registry));
        Mutex::new(Running {
            view,
            live,
            frames,
            _app: app,
        })
    })
}

fn fake_app(ui: &mut Ui) {
    let mut running = running().lock().expect("the fake app");
    let Running {
        view, live, frames, ..
    } = &mut *running;
    for event in view.poll_events() {
        if let Event::FrameReady(ready) = event {
            live.frame_ready(ready);
        }
    }
    let mut src = descriptor("live");
    src["surface"] = live.surface().into();
    src["title"] = "pipeui-fakeapp".into();
    frames.begin(ui.ctx(), &BTreeSet::new());
    let subtitle = "A fake app on its own thread, drawing into the shared frames file.";
    page(ui, subtitle, &src, frames);
    frames.finish();
}
