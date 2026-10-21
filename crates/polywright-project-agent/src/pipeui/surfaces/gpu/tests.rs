use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use pipeui_core::engine::RunId;
use pipeui_core::host::{SurfaceEvent, SurfaceHost, SurfaceRequest, SurfaceSink};
use pipeui_core::wellknown::{Profile, SurfaceStatus};
use pipeui_surface::model::Layout;
use pipeui_surface::{Hub, HubConfig, Seams, SurfaceRegistry, SystemClock, ThreadSpawner};
use pipeui_sys::write_texture;
use serde_json::{Map, Value, json};

use super::*;
use crate::pipeui::surfaces::{PolySurfaceHost, SurfaceParts};

const WAIT: Duration = Duration::from_secs(20);

/// A renderer that hands out ids and records what it was asked.
#[derive(Default)]
struct FakeTextures {
    calls: Mutex<Vec<String>>,
    next: AtomicU64,
}

impl FakeTextures {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn note(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }
}

impl Textures for FakeTextures {
    fn register(&self, texture: &wgpu::Texture) -> u64 {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        self.note(format!("register {id} {}", texture.width()));
        id
    }

    fn update(&self, id: u64, texture: &wgpu::Texture) {
        self.note(format!("update {id} {}", texture.width()));
    }

    fn free(&self, id: u64) {
        self.note(format!("free {id}"));
    }
}

fn gpu() -> Gpu {
    Gpu::headless().expect("a wgpu adapter")
}

fn live(gpu: &Gpu) -> (LiveGpu, Arc<FakeTextures>) {
    let textures = Arc::new(FakeTextures::default());
    let live = LiveGpu {
        gpu: gpu.clone(),
        textures: textures.clone(),
        settings: Settings::default(),
    };
    (live, textures)
}

/// A target-format texture of `width × 2`, every pixel `rgba`.
fn filled(gpu: &Gpu, width: u32, rgba: [u8; 4]) -> wgpu::Texture {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("filled"),
        size: wgpu::Extent3d {
            width,
            height: 2,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: pipeui_sys::TARGET_FORMAT,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let bytes: Vec<u8> = rgba.repeat((width * 2) as usize);
    write_texture(gpu, &texture, &bytes, width * 4);
    texture
}

#[test]
fn a_view_keeps_one_id_a_new_generation_repoints_it_and_the_last_lease_frees_it() {
    let gpu = gpu();
    let (live, textures) = live(&gpu);
    assert!(format!("{live:?}").contains("LiveGpu"));
    let slot = Arc::new(TextureSlot::default());
    let mut sink = TextureSink::new(&live, Arc::clone(&slot));
    let first = filled(&gpu, 4, [1, 2, 3, 255]);
    sink.frame(&first, None);
    sink.frame(&first, None);
    assert_eq!(textures.calls(), ["register 1 4"]);
    let published = slot.try_get().flatten().unwrap();
    assert_eq!((published.id, published.size), (1, [4, 2]));
    let pixels = (published.readback)().unwrap();
    assert_eq!(pixels.pixel(3, 1), Some([1, 2, 3, 255]));

    let second = filled(&gpu, 6, [9, 8, 7, 255]);
    sink.frame(&second, Some(&[Rect::new(0, 0, 1, 1)]));
    assert_eq!(textures.calls(), ["register 1 4", "update 1 6"]);
    let now = slot.try_get().flatten().unwrap();
    assert_eq!((now.id, now.size), (1, [6, 2]));
    assert_eq!((now.readback)().unwrap().pixel(5, 0), Some([9, 8, 7, 255]));
    // The view closes while the UI still holds a frame: freed after.
    drop((published, sink));
    assert!(matches!(slot.try_get(), Some(None)));
    assert_eq!(textures.calls().len(), 2);
    drop(now);
    assert_eq!(textures.calls(), ["register 1 4", "update 1 6", "free 1"]);
}

#[test]
fn the_platform_profile_is_offered_only_where_the_command_puts_gpu_first() {
    let gpu = gpu();
    let (live, _) = live(&gpu);
    let backends = GpuBackends::new(live);
    assert_eq!(
        backends.profiles(),
        pipeui_sys::profiles(Settings::default())
    );
    let link = ViewLink::default();
    for order in [
        vec![ProfileChoice::File],
        vec![ProfileChoice::File, ProfileChoice::Gpu],
        vec![],
    ] {
        assert!(backends.backends(&order, &link).is_empty(), "{order:?}");
    }
    let platform = backends.backends(&[ProfileChoice::Gpu, ProfileChoice::File], &link);
    let profiles: Vec<&str> = platform.iter().map(|backend| backend.profile()).collect();
    assert_eq!(
        profiles,
        pipeui_sys::profiles(Settings::default())[..profiles.len()]
    );
    assert!(gpu_first(&[ProfileChoice::Gpu]));
}

#[test]
fn a_backend_that_cant_start_leaves_the_file_profile() {
    let gpu = gpu();
    let (live, _) = live(&gpu);
    let mut backends = GpuBackends::new(live);
    backends.make = Arc::new(|_, _, _, _| Err("no Mach service today".to_owned()));
    let made = backends.backends(&[ProfileChoice::Gpu], &ViewLink::default());
    assert!(made.is_empty());
}

/// A GPU profile whose first frame works and whose second fails, as a lost
/// device would.
struct Flaky {
    gpu: Gpu,
    sink: Box<dyn GpuSink>,
    target: Option<wgpu::Texture>,
    frames: u32,
}

impl Backend for Flaky {
    fn profile(&self) -> &str {
        "flaky"
    }

    fn create(&mut self, _generation: u64, layout: &Layout) -> Result<Map<String, Value>, String> {
        self.target = Some(filled(&self.gpu, layout.width, [0, 0, 255, 255]));
        Ok(Map::new())
    }

    fn frame(&mut self, _slot: u32, _damage: Option<&[Rect]>) -> Result<(), String> {
        self.frames += 1;
        let target = self.target.as_ref().filter(|_| self.frames == 1);
        target
            .map(|target| self.sink.frame(target, None))
            .ok_or_else(|| "the device was lost".to_owned())
    }
}

struct Rig {
    host: PolySurfaceHost,
    registry: Arc<SurfaceRegistry>,
    textures: Arc<FakeTextures>,
    _base: tempfile::TempDir,
}

fn rig(backends: GpuBackends, textures: Arc<FakeTextures>, profiles: Vec<String>) -> Rig {
    let base = tempfile::tempdir().unwrap();
    let registry = Arc::new(SurfaceRegistry::new(Arc::new(|| {})));
    let config = HubConfig {
        base_dir: base.path().to_owned(),
        profiles,
    };
    let host = PolySurfaceHost::new(SurfaceParts {
        hub: Hub::new(config, Seams::default()),
        registry: Arc::clone(&registry),
        backends: Arc::new(backends),
        stop: Arc::new(|_: &str, _| {}),
        clock: Arc::new(SystemClock),
        spawner: Arc::new(ThreadSpawner),
        poll: Duration::from_millis(10),
    });
    Rig {
        host,
        registry,
        textures,
        _base: base,
    }
}

fn open(rig: &Rig, run: u64) -> (Vec<(String, String)>, Receiver<SurfaceEvent>) {
    let (tx, rx) = mpsc::channel();
    let sink: SurfaceSink = Arc::new(move |event| {
        let _ = tx.send(event);
    });
    let request = SurfaceRequest {
        panel: "game-preview".to_owned(),
        node: "game".to_owned(),
        run: RunId(run),
        options: serde_json::from_value(json!({})).unwrap(),
        ports: serde_json::from_value(json!({})).unwrap(),
    };
    let env = rig.host.open(&request, sink).unwrap();
    (env.into_iter().collect(), rx)
}

/// The first descriptor `want` takes.
fn descriptor(
    rx: &Receiver<SurfaceEvent>,
    want: &dyn Fn(&pipeui_core::wellknown::SurfaceDescriptor) -> bool,
) -> pipeui_core::wellknown::SurfaceDescriptor {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left).expect("a descriptor in time") {
            SurfaceEvent::Descriptor(descriptor) if want(&descriptor) => return descriptor,
            _ => {}
        }
    }
}

/// The view's next frame, as the UI takes it.
fn next_frame(live: &pipeui_surface::LiveView) -> pipeui_surface::FrameReady {
    let mut taken = None;
    polywright_testkit::wait_until("a frame", &mut || {
        taken = live.take_frame();
        taken.is_some()
    });
    taken.unwrap()
}

#[test]
fn a_failed_gpu_frame_falls_back_to_file_and_frames_say_so() {
    let gpu = gpu();
    let (live, textures) = live(&gpu);
    let mut backends = GpuBackends::new(live);
    let device = gpu.clone();
    backends.make = Arc::new(move |_, _, sink, _| {
        let flaky = Flaky {
            gpu: device.clone(),
            sink,
            target: None,
            frames: 0,
        };
        Ok(Some(Box::new(flaky) as Box<dyn Backend>))
    });
    let profiles = vec!["flaky".to_owned(), "file".to_owned()];
    let rig = rig(backends, textures, profiles);
    let (env, rx) = open(&rig, 1);
    let script = pipeui_surface::fake::Script {
        profiles: vec!["flaky".to_owned()],
        ..Default::default()
    };
    let _app = pipeui_surface::fake::FakeApp::launch(&env, script);
    let live = rig
        .registry
        .surfaces()
        .first()
        .and_then(|s| rig.registry.get(s))
        .unwrap();
    let first = next_frame(&live);
    assert_eq!(first.layout.profile, "flaky");
    let texture = live.texture().flatten().unwrap();
    assert_eq!(texture.id, 1);
    live.post_presented(first.seq);
    let fell = descriptor(&rx, &|d| d.profile == Profile::File && d.generation > 1);
    assert_eq!(fell.status, SurfaceStatus::Live);
    let after = loop {
        let ready = next_frame(&live);
        live.post_presented(ready.seq);
        if ready.layout.profile == "file" {
            break ready;
        }
    };
    assert!(after.generation > first.generation);
    assert_eq!(rig.textures.calls(), ["register 1 1280"]);
    rig.host.close(RunId(1));
    drop(texture);
    polywright_testkit::wait_until("the registration is freed", &mut || {
        rig.textures.calls().len() == 2
    });
}

#[cfg(target_os = "macos")]
#[test]
fn a_real_app_on_iosurface_reaches_the_ui_as_a_texture_pixel_for_pixel() {
    let gpu = gpu();
    let (live, textures) = live(&gpu);
    let profiles = pipeui_sys::profiles(Settings::default());
    let rig = rig(GpuBackends::new(live), textures, profiles);
    let (env, rx) = open(&rig, 7);
    // The runner launched it; here it is this process, on a thread.
    rig.host.started(RunId(7), std::process::id());
    rig.host.started(RunId(8), 1);
    let app = std::thread::spawn(move || {
        let (mut app, welcome) = pipeui_sys::producer::App::launch(&env, &["iosurface"]);
        let generation = welcome["generation"].as_u64().unwrap();
        let name = welcome["mach"].as_str().unwrap().to_owned();
        let surfaces = pipeui_sys::producer::macos::fetch(&name, generation).unwrap();
        pipeui_sys::producer::macos::draw(&surfaces[0], 1);
        app.show_and_leave(0, 1, generation);
    });
    let live = descriptor(&rx, &|d| d.status == SurfaceStatus::Live);
    assert_eq!(live.profile, Profile::Iosurface);
    let view = rig.registry.get(&live.surface).unwrap();
    let frame = next_frame(&view);
    assert_eq!(frame.layout.profile, "iosurface");
    let texture = view.texture().flatten().unwrap();
    assert_eq!((texture.id, texture.size), (1, [1280, 720]));
    let canvas = (texture.readback)().unwrap();
    assert_eq!(pipeui_surface::fake::decode_seq(&canvas), Some(1));
    let want: Vec<u8> = (0..720)
        .flat_map(|y| (0..1280).flat_map(move |x| pipeui_surface::fake::expected_pixel(x, y, 1)))
        .collect();
    assert!(
        canvas.rgba == want,
        "the frame differs from the producer's pattern"
    );
    app.join().unwrap();
    assert_eq!(rig.textures.calls(), ["register 1 1280"]);
    rig.host.close(RunId(7));
}
