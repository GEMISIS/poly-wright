//! A live app view end to end in the project window: a real hub view and
//! a scripted fake app over the real transport, its frames drawn by the
//! panel's `live_view` and a click reaching the app once, on the fast path.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::kittest::Queryable;
use pipeui_core::driver::DriverEvent;
use pipeui_core::engine::Update;
use pipeui_core::payload::{Payload, Signal};
use pipeui_core::wellknown::SURFACE;
use pipeui_egui::FrameHost;
use pipeui_surface::fake::{FakeApp, Script, decode_seq, expected_pixel};
use pipeui_surface::proto::{HostMsg, PointerKind};
use pipeui_surface::{
    Canvas, Event as ViewEvent, Hub, HubConfig, LiveView, PortData, Ports, Seams, Size,
    SurfaceRegistry, View, ViewConfig,
};
use polywright_core::worker::{PipeCommand, PipeSurfaces};
use polywright_core::{Command, Event};
use polywright_testkit::{TempProject, tracing_guard};
use serde_json::{Value, json};

use super::{Rig, Setup};
use crate::model::pipe::tests::panel;
use crate::screens::Screen;

/// The panel: a game with a live view, shown with the `src` shorthand, so
/// its input is wired straight to the game.
fn document() -> Value {
    json!({
        "pipeui": 1, "id": "game-preview", "title": "Game preview",
        "ui": {"kind": "live_view", "id": "view", "src": "game", "height": 240},
        "commands": {"game": {"title": "Game", "argv": ["game"], "category": "run",
                              "surface": {}}}
    })
}

/// A panel reads no assets of its own.
struct NoAssets;

impl pipeui_core::host::AssetReader for NoAssets {
    fn read(
        &self,
        _panel: &str,
        _path: &str,
    ) -> Result<Option<Arc<[u8]>>, pipeui_core::host::PortError> {
        Ok(None)
    }
}

/// The frame's size.
const SIZE: (u32, u32) = (64, 32);

/// A window showing the panel, a live view of it in the registry the
/// worker sent, and a fake app connected to it that echoes its input.
struct Live {
    rig: Rig,
    view: Arc<View>,
    live: Arc<LiveView>,
    app: FakeApp,
    /// What the app echoed so far.
    echoed: Vec<Value>,
    _dir: TempProject,
}

fn live() -> Live {
    let dir = TempProject::new();
    let config = HubConfig {
        base_dir: dir.path().to_owned(),
        profiles: vec!["file".to_owned()],
    };
    let mut view = ViewConfig::new(Size::new(SIZE.0, SIZE.1, 1.0));
    view.ports = Ports::default().output("echo", "application/json");
    let view = Arc::new(
        Hub::new(config, Seams::default())
            .open(view, Vec::new())
            .unwrap(),
    );
    let live = Arc::new(LiveView::new(Arc::clone(&view), Box::new(|_| {})));
    let registry = Arc::new(SurfaceRegistry::new(Arc::new(|| {})));
    registry.insert(Arc::clone(&live));
    let rig = window(Some(registry), live.surface());
    let env = view.env().to_vec();
    let script = Script {
        echo: true,
        ..Script::default()
    };
    Live {
        rig,
        view,
        live,
        app: FakeApp::launch(&env, script),
        echoed: Vec::new(),
        _dir: dir,
    }
}

/// A window showing the panel, its view live on `surface`, with the
/// worker's live views `registry` when it sent them.
fn window(registry: Option<Arc<SurfaceRegistry>>, surface: &str) -> Rig {
    let catalog = polywright_core::pipe_catalog::catalog();
    let compiled = pipeui_core::compile(&document(), &catalog, &NoAssets).unwrap();
    let mut rig = Setup {
        size: eframe::egui::vec2(1000.0, 800.0),
        ..Setup::default()
    }
    .build()
    .loaded();
    if let Some(registry) = registry {
        rig.emit(Event::PipeSurfaces(PipeSurfaces(registry)));
    }
    rig.emit(Event::PipePanels(vec![panel(
        "game-preview",
        Some(Arc::new(compiled)),
    )]));
    rig.harness.run();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("Panel game-preview");
    let descriptor = json!({
        "surface": surface, "panel": "game-preview", "producer": "game",
        "profile": "file", "width": SIZE.0, "height": SIZE.1, "scale": 1.0,
        "format": "bgra8", "generation": 1, "status": "live", "title": "Fake game"
    });
    let signal = Signal::Value(Payload::json_as(
        pipeui_egui::decode::mime(SURFACE),
        &descriptor,
    ));
    rig.emit(Event::Pipe(DriverEvent::Updates {
        panel: "game-preview".to_owned(),
        updates: vec![Update::Port {
            node: "view".to_owned(),
            port: "src".to_owned(),
            signal,
        }],
    }));
    rig.harness.step();
    rig
}

impl Live {
    /// Hand the view's events on as the worker's forwarder does, and draw
    /// a frame.
    fn pump(&mut self) {
        for event in self.view.poll_events() {
            match event {
                ViewEvent::FrameReady(ready) => self.live.frame_ready(ready),
                ViewEvent::Emit {
                    data: PortData::Json(echo),
                    ..
                } => self.echoed.push(echo),
                _ => {}
            }
        }
        self.rig.harness.step();
    }

    /// Pump until `ready`, for up to 30 s.
    fn until(&mut self, what: &str, ready: &dyn Fn(&mut Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !ready(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            self.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The frame the window holds for the view, as a canvas.
    fn shown(&mut self) -> Option<Canvas> {
        let surface = self.live.surface().to_owned();
        let Screen::Project(project) = &mut self.rig.harness.state_mut().screen else {
            unreachable!("a project is open")
        };
        let image = project.pipes.frames.readback(&surface)?;
        let rgba = image.pixels.iter().flat_map(|pixel| pixel.to_array());
        Some(Canvas {
            width: image.size[0] as u32,
            height: image.size[1] as u32,
            rgba: rgba.collect(),
        })
    }

    /// The pointer events the app echoed of `kind`.
    fn echoed(&self, kind: &str) -> usize {
        let pointer = |echo: &&Value| echo["t"] == "pointer" && echo["kind"] == kind;
        self.echoed.iter().filter(pointer).count()
    }
}

#[test]
fn a_live_app_shows_in_its_panel_and_a_click_reaches_it_once() {
    let _trace = tracing_guard();
    let mut live = live();
    live.until("the app's frame to show", &|live| {
        live.shown()
            .is_some_and(|canvas| decode_seq(&canvas).is_some())
    });
    let canvas = live.shown().unwrap();
    let seq = decode_seq(&canvas).unwrap();
    assert_eq!((canvas.width, canvas.height), SIZE);
    assert_eq!(canvas.pixel(20, 10), Some(expected_pixel(20, 10, seq)));
    let textures = live.rig.harness.ctx.tex_manager();
    let uploaded = textures
        .read()
        .allocated()
        .any(|(_, meta)| meta.name == "pipeui-live-view" && meta.size == [64, 32]);
    assert!(uploaded, "the view uploaded the frame into its texture");
    // Frames keep coming: each shown asks the app for the next.
    live.until("a later frame", &|live| {
        live.shown()
            .and_then(|canvas| decode_seq(&canvas))
            .is_some_and(|later| later > seq)
    });
    live.rig.commands();
    live.rig.harness.get_by_label("Fake game: Live").click();
    // Echoes are coalesced (the latest wins), so wait for the last.
    live.until("the click to reach the app", &|live| live.echoed("up") > 0);
    let through_engine = live.rig.commands().into_iter().any(|command| {
        matches!(command, Command::Pipe(PipeCommand::Element { event, .. }) if event.port == "input")
    });
    assert!(!through_engine, "the engine was sent the input too");
    // Another page: the panel isn't drawn, so its view is hidden, and
    // shown again with it.
    assert!(live.live.visible());
    live.rig.show("History");
    assert!(!live.live.visible());
    live.rig.show("Panel game-preview");
    assert!(live.live.visible());
    // Everything the app was sent: the press and the release, once each.
    live.view.close();
    let report = live.app.wait(Duration::from_secs(30)).unwrap();
    let pressed = |kind: PointerKind| {
        let sent = report.received.iter();
        sent.filter(|message| matches!(message, HostMsg::Pointer(pointer) if pointer.kind == kind))
            .count()
    };
    assert_eq!(
        (pressed(PointerKind::Down), pressed(PointerKind::Up)),
        (1, 1)
    );
}

#[test]
fn without_the_live_view_at_hand_input_goes_through_the_engine() {
    let _trace = tracing_guard();
    let mut rig = window(None, "s_elsewhere");
    rig.commands();
    rig.harness.get_by_label("Fake game: Live").click();
    rig.harness.step();
    let input = |commands: Vec<Command>| -> Vec<Value> {
        let events = commands.into_iter().filter_map(|command| match command {
            Command::Pipe(PipeCommand::Element { event, .. }) if event.port == "input" => {
                Some(event.signal.as_json().unwrap())
            }
            _ => None,
        });
        events.collect()
    };
    let clicked = input(rig.commands());
    let kinds: Vec<&Value> = clicked.iter().map(|event| &event["kind"]).collect();
    assert!(
        kinds.contains(&&json!("down")) && kinds.contains(&&json!("up")),
        "{clicked:?}"
    );
    // The panel stops drawing: its app hears it is hidden, through the
    // engine too.
    rig.show("History");
    let hidden = input(rig.commands());
    assert!(
        hidden.contains(&json!({"t": "visible", "visible": false})),
        "{hidden:?}"
    );
}
