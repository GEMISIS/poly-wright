//! Live app views end to end: the live-preview recipe, its command a real
//! child process (this test binary, run as a fake app through the panel
//! runner and `polywright_core::process`), driven through the UI's channel
//! and the window's registry.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pipeui_core::recipes;
use pipeui_core::wellknown::SurfaceStatus;
use pipeui_surface::fake::run_cli;
use pipeui_surface::proto::{Key, KeyKind};
use pipeui_surface::{ENV_VIEW, Input, LiveView, SurfaceRegistry};

use super::*;

/// This test, run as the panel's command: a fake app that echoes input,
/// notes where its view lives in `views.txt`, and crashes after a moment
/// when `crash-once` is there (taking it away). Run normally, it does
/// nothing.
#[test]
fn fake_app_child() {
    let env: Vec<(String, String)> = std::env::vars().collect();
    let Some((_, view)) = env.iter().find(|(name, _)| name == ENV_VIEW) else {
        return;
    };
    let mut views = std::fs::read_to_string("views.txt").unwrap_or_default();
    views.push_str(view);
    views.push('\n');
    std::fs::write("views.txt", views).unwrap();
    let crash = std::fs::remove_file("crash-once").is_ok();
    let args: &[&str] = if crash {
        &["--echo", "--exit-after-ms", "1500", "--exit-code", "3"]
    } else {
        &["--echo"]
    };
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    std::process::exit(run_cli(&args, &env));
}

/// The views the child has noted, as their private folders.
fn view_dirs(root: &Path) -> Vec<std::path::PathBuf> {
    let views = std::fs::read_to_string(root.join("views.txt")).unwrap_or_default();
    views
        .lines()
        .filter_map(|line| line.strip_prefix("unix:").or(line.strip_prefix("pipe:")))
        .filter_map(|address| Path::new(address).parent().map(Path::to_path_buf))
        .collect()
}

/// Whether `event` shows the panel's app view `status` on its `src`.
fn shows(event: &Event, panel: &str, status: SurfaceStatus) -> bool {
    let Event::Pipe(DriverEvent::Updates { panel: at, updates }) = event else {
        return false;
    };
    let wanted = serde_json::to_value(status).unwrap();
    at == panel
        && updates.iter().any(|update| match update {
            Update::Port { node, port, signal } if node == "view" && port == "src" => signal
                .payload()
                .and_then(|payload| payload.as_json().ok())
                .is_some_and(|descriptor| descriptor["status"] == wanted),
            _ => false,
        })
}

/// Wait up to a while for `ready`.
fn wait(what: &str, ready: &mut dyn FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The one view open, once it is.
fn open_view(surfaces: &SurfaceRegistry, not: Option<&str>) -> Arc<LiveView> {
    let mut found = None;
    wait("a live view to open", &mut || {
        found = surfaces
            .surfaces()
            .into_iter()
            .find(|surface| Some(surface.as_str()) != not)
            .and_then(|surface| surfaces.get(&surface));
        found.is_some()
    });
    found.unwrap()
}

/// Wait for a frame on `live`'s board.
fn framed(live: &LiveView) {
    wait("a frame on the board", &mut || {
        live.take_frame().is_some() && live.board().lock().width > 0
    });
}

/// The live-preview recipe, its command this test binary as a fake app.
fn live_preview() -> serde_json::Value {
    let exe = std::env::current_exe().unwrap();
    let mut doc = recipes::get("live-preview").unwrap().document();
    doc["commands"]["preview"]["argv"] = json!([
        exe.to_string_lossy(),
        "--exact",
        "pipeui::tests::surfaces::fake_app_child",
        "--nocapture"
    ]);
    doc
}

/// A window renderer that registers nothing.
struct NoTextures;

impl crate::Textures for NoTextures {
    fn register(&self, _texture: &pipeui_sys::wgpu::Texture) -> u64 {
        1
    }

    fn update(&self, _id: u64, _texture: &pipeui_sys::wgpu::Texture) {}

    fn free(&self, _id: u64) {}
}

#[test]
fn a_window_sharing_its_gpu_still_runs_a_file_only_app() {
    let doc = live_preview();
    let id = doc["id"].as_str().unwrap().to_owned();
    let mut rig = rig(Vec::new(), AutonomyLevel::Autonomous, vec![view(doc, true)]);
    rig.live_gpu = Some(crate::LiveGpu {
        gpu: pipeui_sys::Gpu::headless().expect("a wgpu adapter"),
        textures: Arc::new(NoTextures),
        settings: pipeui_sys::Settings::default(),
    });
    let mut harness = rig.start();
    panels(&mut harness);
    let surfaces = harness
        .all()
        .into_iter()
        .find_map(|event| match event {
            Event::PipeSurfaces(surfaces) => Some(surfaces.0),
            _ => None,
        })
        .expect("the window is sent its live views");
    element(&harness, &id, click("run"));
    harness.next("the view goes live", &|e| {
        shows(e, &id, SurfaceStatus::Live)
    });
    let live = open_view(&surfaces, None);
    framed(&live);
    assert!(matches!(live.texture(), Some(None)));
    element(&harness, &id, click("stop"));
    harness.next("the view ends", &|e| shows(e, &id, SurfaceStatus::Ended));
    harness.stop();
}

#[test]
fn the_live_preview_recipe_runs_a_live_app_end_to_end() {
    let mut doc = live_preview();
    let game = &mut doc["commands"]["preview"];
    game["surface"]["restart"] = json!("on_crash");
    game["surface"]["hidden"] = json!("stop");
    game["ports"] = json!({"out": {"echo": "application/json"}});
    doc["ui"]["children"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind": "code", "id": "last", "language": "json"}));
    doc["pipes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from": "preview.echo", "to": "last.value"}));
    let id = doc["id"].as_str().unwrap().to_owned();
    let rig = rig(Vec::new(), AutonomyLevel::Autonomous, vec![view(doc, true)]);
    let root = rig.project.root.clone();
    let mut harness = rig.start();
    panels(&mut harness);
    let surfaces = harness
        .all()
        .into_iter()
        .find_map(|event| match event {
            Event::PipeSurfaces(surfaces) => Some(surfaces.0),
            _ => None,
        })
        .expect("the window is sent its live views");

    // Run: the descriptor goes live and frames land on the board.
    element(&harness, &id, click("run"));
    harness.next("the view goes live", &|e| {
        shows(e, &id, SurfaceStatus::Live)
    });
    let live = open_view(&surfaces, None);
    framed(&live);
    // Input on the fast path reaches the app, whose echo reaches a pipe.
    live.post_input(vec![Input::Focus(true)]);
    live.post_input(vec![Input::Key(Key {
        kind: KeyKind::Down,
        code: "KeyW".to_owned(),
        repeat: false,
        mods: Vec::new(),
    })]);
    harness.until("the echo reaches the code view", &|seen| {
        updated(seen, &id, "last", "value")
    });

    // Stop: the view ends and its private folder goes.
    element(&harness, &id, click("stop"));
    harness.next("the view ends", &|e| shows(e, &id, SurfaceStatus::Ended));
    wait("the view to close", &mut || surfaces.surfaces().is_empty());
    let first = view_dirs(&root);
    assert_eq!(first.len(), 1);
    wait("the view's folder to go", &mut || !first[0].exists());

    // A crash restarts the app under the same approval.
    std::fs::write(root.join("crash-once"), "").unwrap();
    element(&harness, &id, click("run"));
    harness.next("the second run goes live", &|e| {
        shows(e, &id, SurfaceStatus::Live)
    });
    let crashing = open_view(&surfaces, None);
    let crashed = crashing.surface().to_owned();
    harness.next("the crash ends it", &|e| {
        shows(e, &id, SurfaceStatus::Ended)
    });
    harness.next("the restart goes live", &|e| {
        shows(e, &id, SurfaceStatus::Live)
    });
    let restarted = open_view(&surfaces, Some(&crashed));
    framed(&restarted);
    assert_eq!(view_dirs(&root).len(), 3, "run, crash, restart");
    // Hidden under `hidden: stop`, the run stops.
    restarted.set_visible(false);
    harness.next("the hidden view ends", &|e| {
        shows(e, &id, SurfaceStatus::Ended)
    });
    wait("every view to close", &mut || {
        surfaces.surfaces().is_empty()
    });
    for dir in view_dirs(&root) {
        wait("each view's folder to go", &mut || !dir.exists());
    }
    harness.stop();
}
