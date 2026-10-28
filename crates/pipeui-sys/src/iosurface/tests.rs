#![forbid(unsafe_code)]

use std::process::Command;

use pipeui_surface::conformance::{AppProcess, GpuProfile, Options, run_gpu};
use pipeui_surface::model::{Layout, Size};
use pipeui_surface::proto::Format;
use pipeui_surface::{Hub, HubConfig, Seams, ViewConfig};

use super::*;
use crate::producer::macos::{draw, fetch, run, serve};
use crate::read_rgba;
use crate::tests::{CHILD, WAIT, assert_pattern, first_frame, gpu, launch, sink};

fn layout(width: u32, height: u32) -> Layout {
    Layout::new(PROFILE, Format::Bgra8, Size::new(width, height, 1.0), 3)
}

fn allow_all() -> Arc<dyn PidCheck> {
    Arc::new(|_: i32| true)
}

/// The launched app, when this binary runs as one.
#[test]
fn child_app() {
    if std::env::var_os(CHILD).is_some() {
        run();
    }
}

#[test]
fn a_launched_app_fetches_the_hosts_surfaces_and_its_frame_arrives_pixel_for_pixel() {
    let gpu = gpu();
    let (sink, shown) = sink();
    let pids = Arc::new(Descendants::new(std::process::id()));
    let backend = IosurfaceBackend::new(gpu.clone(), sink, pids).unwrap();
    assert!(backend.name().starts_with("dev.polywright.view."));
    let base = tempfile::tempdir().unwrap();
    let hub = Hub::new(
        HubConfig {
            base_dir: base.path().to_owned(),
            profiles: crate::profiles(crate::Settings::default()),
        },
        Seams::default(),
    );
    let view = hub
        .open(
            ViewConfig::new(Size::new(40, 24, 2.0)),
            vec![Box::new(backend)],
        )
        .unwrap();
    let mut child = launch("iosurface::tests::child_app", view.env());
    first_frame(&view);
    let (texture, damage) = shown.recv_timeout(WAIT).unwrap();
    assert_eq!(damage, None);
    assert_eq!((texture.width(), texture.height()), (40, 24));
    assert_pattern(&gpu, &texture, 1);
    assert!(child.wait().unwrap().success());
}

/// An app on its own thread, as surface-test launches one.
struct Served(Option<std::thread::JoinHandle<u64>>);

impl AppProcess for Served {
    fn kill(&mut self) {
        let sent = self.0.take().map(|thread| thread.join().unwrap());
        assert!(sent.is_some_and(|sent| sent > 3), "{sent:?}");
    }

    fn pid(&self) -> Option<u32> {
        Some(std::process::id())
    }
}

#[test]
fn a_conformant_app_passes_every_check_on_the_profile() {
    let gpu = gpu();
    let (sink, shown) = sink();
    let app = Arc::new(crate::Launched::default());
    let backend = crate::platform_backend(crate::Settings::default(), gpu.clone(), sink, {
        Arc::clone(&app)
    });
    let base = tempfile::tempdir().unwrap();
    let hub = Hub::new(
        HubConfig {
            base_dir: base.path().to_owned(),
            profiles: crate::profiles(crate::Settings::default()),
        },
        Seams::default(),
    );
    let spawn = |env: &[(String, String)]| {
        let env = env.to_vec();
        let served = Served(Some(std::thread::spawn(move || serve(&env))));
        app.started(served.pid().unwrap());
        Ok(Box::new(served) as Box<dyn AppProcess>)
    };
    let options = Options {
        size: Size::new(32, 24, 1.0),
        frames: 3,
        ..Options::default()
    };
    let last = Box::new(move || {
        let texture = shown.try_iter().last().map(|(texture, _)| texture);
        texture.and_then(|texture| read_rgba(&gpu, &texture).ok())
    });
    let gpu = GpuProfile {
        backend: backend.unwrap().unwrap(),
        last_frame: last,
    };
    let report = run_gpu(&hub, &spawn, &options, Some(gpu));
    assert!(report.passed(), "{}", report.text());
    let frame = report.last_frame.unwrap();
    assert_eq!((frame.width, frame.height), (24, 18));
    assert!(pipeui_surface::fake::decode_seq(&frame).is_some_and(|seq| seq > 3));
}

#[test]
fn requests_are_answered_for_the_current_generation_only() {
    let gpu = gpu();
    let (sink, shown) = sink();
    let mut backend = IosurfaceBackend::new(gpu.clone(), sink, allow_all()).unwrap();
    let extra = backend.create(1, &layout(8, 4)).unwrap();
    assert_eq!(extra["mach"], backend.name());
    let surfaces = fetch(backend.name(), 1).unwrap();
    assert_eq!(surfaces.len(), 3);
    assert_eq!(
        (surfaces[2].raw().width(), surfaces[2].raw().height()),
        (8, 4)
    );
    // The app's writes show through the host's own texture.
    draw(&surfaces[1], 7);
    backend.frame(1, None).unwrap();
    assert_pattern(&gpu, &shown.try_recv().unwrap().0, 7);

    backend.create(2, &layout(6, 6)).unwrap();
    let stale = fetch(backend.name(), 1).unwrap_err();
    assert!(stale.contains(&format!("status {STATUS_STALE}")), "{stale}");
    assert_eq!(fetch(backend.name(), 2).unwrap().len(), 3);
    assert!(
        fetch("dev.polywright.view.nobody", 1)
            .unwrap_err()
            .contains("bootstrap_look_up")
    );
}

#[test]
fn a_stranger_gets_no_surfaces() {
    let (sink, _shown) = sink();
    let pids: Arc<dyn PidCheck> = Arc::new(|_: i32| false);
    let mut backend = IosurfaceBackend::new(gpu(), sink, pids).unwrap();
    backend.create(1, &layout(4, 4)).unwrap();
    let refused = fetch(backend.name(), 1).unwrap_err();
    assert!(refused.contains("didn't hand over"), "{refused}");
}

#[test]
fn a_name_already_checked_in_is_refused() {
    let name = format!("dev.polywright.view.test.{}", std::process::id());
    let (first, _a) = sink();
    let (second, _b) = sink();
    let kept = IosurfaceBackend::with_name(gpu(), first, allow_all(), &name).unwrap();
    let error = IosurfaceBackend::with_name(gpu(), second, allow_all(), &name).unwrap_err();
    assert!(error.contains("bootstrap_check_in"), "{error}");
    assert_eq!(kept.profile(), PROFILE);
    assert!(format!("{kept:?}").contains(&name));
}

#[test]
fn only_a_single_plane_bgra_surface_imports() {
    let gpu = gpu();
    let rgba = Surface::with_format(4, 4, u32::from_be_bytes(*b"RGBA")).unwrap();
    let error = import_iosurface(&gpu.device, &rgba).unwrap_err();
    assert!(error.contains("'BGRA'"), "{error}");
    let bgra = Surface::new(4, 4).unwrap();
    assert_eq!(
        import_iosurface(&gpu.device, &bgra).unwrap().size().width,
        4
    );
    assert!(Surface::new(0, 0).is_err());
    assert!(Surface::from_port(0).is_none());
}

#[test]
fn descendants_of_the_launched_process_are_allowed() {
    let me = std::process::id();
    let mut sleeper = Command::new("sleep").arg("5").spawn().unwrap();
    let child = i32::try_from(sleeper.id()).unwrap();
    let mine = Descendants::new(me);
    assert!(mine.allowed(child));
    assert!(mine.allowed(i32::try_from(me).unwrap()));
    assert!(!mine.allowed(1));
    let theirs = Descendants::default();
    assert!(!theirs.allowed(child));
    theirs.set_root(sleeper.id());
    assert!(theirs.allowed(child));
    assert!(!theirs.allowed(i32::try_from(me).unwrap()));
    assert!(!theirs.allowed(i32::MAX));
    sleeper.kill().unwrap();
    sleeper.wait().unwrap();
}
