use std::sync::Mutex;

use eframe::egui::{Key, Modifiers};
use pipeui_core::wellknown::{PointerKind, SurfaceInput};
use pipeui_surface::proto::{Format, Rect};
use pipeui_surface::{Hub, HubConfig, Layout, Seams, Size, TextureSlot, ViewConfig};
use polywright_testkit::TempProject;

use super::*;

/// A registry with one live view (no app connected), what its host was
/// told about visibility, and the folder its files live in.
struct Rig {
    registry: Arc<SurfaceRegistry>,
    live: Arc<LiveView>,
    visible: Arc<Mutex<Vec<bool>>>,
    /// Where the host publishes the view's GPU texture.
    slot: Arc<TextureSlot>,
    _dir: TempProject,
}

fn rig() -> Rig {
    let dir = TempProject::new();
    let config = HubConfig {
        base_dir: dir.path().to_owned(),
        profiles: vec!["file".to_owned()],
    };
    let hub = Hub::new(config, Seams::default());
    let view = hub.open(ViewConfig::new(Size::new(4, 2, 1.0)), Vec::new());
    let visible = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&visible);
    let on_visible = Box::new(move |shown| told.lock().unwrap().push(shown));
    let slot = Arc::new(TextureSlot::default());
    let live = LiveView::new(Arc::new(view.unwrap()), on_visible).with_texture(Arc::clone(&slot));
    let live = Arc::new(live);
    let registry = Arc::new(SurfaceRegistry::new(Arc::new(|| {})));
    registry.insert(Arc::clone(&live));
    Rig {
        registry,
        live,
        visible,
        slot,
        _dir: dir,
    }
}

/// A texture the host registered as `id`, 4×2, reading back as `fill`, or
/// failing for `None`.
fn texture(id: u64, fill: Option<u8>, lease: &Arc<dyn std::any::Any + Send + Sync>) -> GpuTexture {
    GpuTexture {
        id,
        size: [4, 2],
        readback: Arc::new(move || {
            let canvas = Canvas {
                width: 4,
                height: 2,
                rgba: [fill.ok_or("the device was lost")?, 0, 0, 255].repeat(8),
            };
            Ok(canvas)
        }),
        lease: Arc::clone(lease),
    }
}

/// Frame `seq` came by the `iosurface` profile.
fn gpu_frame(live: &LiveView, seq: u64) {
    live.frame_ready(FrameReady {
        slot: 0,
        generation: 1,
        seq,
        damage: None,
        layout: Layout::new("iosurface", Format::Bgra8, Size::new(4, 2, 1.0), 3),
        dropped: 0,
    });
}

/// What `frames` hands over for `surface`: a texture id, or pixels.
fn handed(frames: &mut LiveFrames, surface: &str) -> Option<(u64, Result<TextureId, Vec<u8>>)> {
    let frame = frames.frame(surface)?;
    let image = match frame.image {
        FrameImage::Texture(id) => Ok(id),
        FrameImage::Cpu(image) => Err(image.rgba.to_vec()),
    };
    Some((frame.version, image))
}

/// Ask for `surface`'s readback until it comes, or give up.
fn read_back(frames: &mut LiveFrames, surface: &str) -> Option<ColorImage> {
    let mut image = None;
    for _ in 0..2000 {
        image = frames.readback(surface);
        if image.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    image
}

/// Frame `seq` is on `live`'s 4×2 board, every pixel `fill` but those in
/// `painted` (`[x, y]`), which are `paint`, with `damage`.
fn draw(live: &LiveView, seq: u64, fill: u8, painted: &[[u32; 2]], damage: Option<Vec<Rect>>) {
    {
        let mut canvas = live.board().lock();
        *canvas = Canvas::new(4, 2);
        canvas.rgba.fill(fill);
        for [x, y] in painted {
            let at = ((y * 4 + x) * 4) as usize;
            canvas.rgba[at..at + 4].copy_from_slice(&[9, 8, 7, 255]);
        }
    }
    live.frame_ready(FrameReady {
        slot: 0,
        generation: 1,
        seq,
        damage,
        layout: Layout::new("file", Format::Rgba8, Size::new(4, 2, 1.0), 3),
        dropped: seq - 1,
    });
}

/// The pixel at `[x, y]` of a 4-wide frame's `rgba`.
fn pixel(rgba: &[u8], [x, y]: [usize; 2]) -> &[u8] {
    let at = (y * 4 + x) * 4;
    &rgba[at..at + 4]
}

/// A frame's version, base, damage, dropped count and pixels.
type Seen = (u64, u64, Vec<Damage>, u64, Vec<u8>);

fn seen(frames: &mut LiveFrames, surface: &str) -> Option<Seen> {
    let frame = frames.frame(surface)?;
    let FrameImage::Cpu(image) = frame.image else {
        unreachable!("the file profile's frames are pixels")
    };
    assert_eq!((frame.size, image.stride), ([4, 2], 16));
    let damage = image.damage.to_vec();
    let rgba = image.rgba.to_vec();
    Some((frame.version, image.base, damage, frame.dropped, rgba))
}

#[test]
fn frames_are_mirrored_by_their_damage_and_reported_shown() {
    let rig = rig();
    let surface = rig.live.surface().to_owned();
    let egui = Context::default();
    let repaints = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&repaints);
    egui.set_request_repaint_callback(move |_| *counted.lock().unwrap() += 1);
    let mut frames = LiveFrames::default();
    assert!(seen(&mut frames, &surface).is_none(), "no registry yet");
    frames.set_registry(Some(Arc::clone(&rig.registry)));
    frames.begin(&egui, &BTreeSet::new());
    assert!(seen(&mut frames, &surface).is_none(), "no frame yet");
    assert!(seen(&mut frames, "s_gone").is_none());
    draw(&rig.live, 1, 50, &[], None);
    let (version, base, damage, dropped, rgba) = seen(&mut frames, &surface).unwrap();
    assert_eq!((version, base, damage, dropped), (1, 0, Vec::new(), 0));
    assert_eq!(rgba, vec![50; 32]);
    // Only the damage is copied, though the whole canvas changed.
    draw(
        &rig.live,
        2,
        60,
        &[[1, 0], [2, 0]],
        Some(vec![Rect::new(1, 0, 2, 1)]),
    );
    let (version, base, damage, dropped, rgba) = seen(&mut frames, &surface).unwrap();
    assert_eq!(
        (version, base, damage, dropped),
        (2, 1, vec![[1, 0, 2, 1]], 1)
    );
    assert_eq!(pixel(&rgba, [1, 0]), [9, 8, 7, 255]);
    assert_eq!(pixel(&rgba, [0, 0]), [50; 4]);
    // The same frame again: the same version.
    assert_eq!(seen(&mut frames, &surface).unwrap().0, 2);
    frames.finish();
    assert_eq!(frames.mirrors[&surface].unshown, None);
    frames.finish();
    // A busy board: the last frame shows, and the window looks again.
    draw(&rig.live, 3, 70, &[], None);
    let held = rig.live.board().lock();
    let before = *repaints.lock().unwrap();
    assert_eq!(seen(&mut frames, &surface).unwrap().0, 2);
    assert!(*repaints.lock().unwrap() > before);
    drop(held);
    let (version, _, damage, _, rgba) = seen(&mut frames, &surface).unwrap();
    assert_eq!((version, damage, rgba), (3, Vec::new(), vec![70; 32]));
    let readback = frames.readback(&surface).unwrap();
    assert_eq!(readback.size, [4, 2]);
    assert!(frames.readback("s_gone").is_none());
    // A view that closed is let go; with no registry, nothing is.
    frames.set_registry(None);
    assert!(frames.mirrors.contains_key(&surface));
    rig.registry.remove(&surface);
    frames.set_registry(Some(Arc::clone(&rig.registry)));
    assert!(frames.mirrors.is_empty());
}

#[test]
fn input_takes_the_fast_path_only_from_views_wired_to_their_app() {
    let rig = rig();
    let surface = rig.live.surface().to_owned();
    let pointer = SurfaceInput::Pointer {
        kind: PointerKind::Down,
        x: 1.0,
        y: 1.0,
        button: None,
        buttons: Vec::new(),
        mods: Vec::new(),
    };
    let hidden = SurfaceInput::Visible { visible: false };
    let mut frames = LiveFrames::default();
    assert!(!frames.input("big", &surface, &pointer), "no registry yet");
    frames.set_registry(Some(Arc::clone(&rig.registry)));
    frames.begin(&Context::default(), &BTreeSet::from(["big".to_owned()]));
    assert!(frames.input("big", &surface, &pointer));
    assert!(!frames.input("mini", &surface, &pointer));
    assert!(!frames.input("big", "s_gone", &pointer));
    // Visibility is the host's, from any view.
    assert!(frames.input("mini", &surface, &hidden));
    assert_eq!(*rig.visible.lock().unwrap(), [false]);
    // A panel that stopped drawing has the fast path alone.
    let mut fast = frames.fast_path(&BTreeSet::new());
    assert!(fast.frame(&surface).is_none());
    assert!(!fast.input("big", &surface, &pointer));
    assert!(fast.input("big", &surface, &SurfaceInput::Visible { visible: true }));
    assert_eq!(*rig.visible.lock().unwrap(), [false, true]);
    let quit = KeyboardShortcut::new(Modifiers::COMMAND, Key::Q);
    frames.set_reserved(vec![quit]);
    assert_eq!(frames.reserved(), [quit]);
}

#[test]
fn gpu_frames_are_handed_over_as_textures_and_a_fallback_mirrors_pixels_again() {
    let rig = rig();
    let surface = rig.live.surface().to_owned();
    let egui = Context::default();
    let repaints = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&repaints);
    egui.set_request_repaint_callback(move |_| *counted.lock().unwrap() += 1);
    let mut frames = LiveFrames::default();
    frames.set_registry(Some(Arc::clone(&rig.registry)));
    frames.begin(&egui, &BTreeSet::new());
    let lease: Arc<dyn std::any::Any + Send + Sync> = Arc::new(());
    rig.slot.set(Some(texture(5, Some(40), &lease)));
    gpu_frame(&rig.live, 1);
    assert_eq!(
        handed(&mut frames, &surface),
        Some((1, Ok(TextureId::User(5))))
    );
    assert_eq!(frames.frame(&surface).unwrap().size, [4, 2]);
    frames.finish();
    assert_eq!(frames.mirrors[&surface].unshown, None);
    // A snapshot reads the texture back off the UI thread.
    let snapshot = read_back(&mut frames, &surface).unwrap();
    assert_eq!(snapshot.size, [4, 2]);
    assert_eq!(snapshot.pixels[0].to_srgba_unmultiplied(), [40, 0, 0, 255]);
    assert!(frames.mirrors[&surface].snapshot.is_none());
    // A busy board holds a GPU frame back too, and the window looks again.
    gpu_frame(&rig.live, 2);
    let held = rig.live.board().lock();
    let before = *repaints.lock().unwrap();
    assert_eq!(handed(&mut frames, &surface).unwrap().0, 1);
    assert!(*repaints.lock().unwrap() > before);
    drop(held);
    assert_eq!(handed(&mut frames, &surface).unwrap().0, 2);
    // The profile fell back: the next frame is the board's, all of it.
    draw(&rig.live, 3, 70, &[], Some(vec![Rect::new(0, 0, 1, 1)]));
    assert_eq!(handed(&mut frames, &surface), Some((3, Err(vec![70; 32]))));
    assert!(frames.mirrors[&surface].gpu.is_none());
    let pixels = frames.readback(&surface).unwrap();
    assert_eq!(pixels.size, [4, 2]);
}

#[test]
fn a_failed_snapshot_readback_gives_nothing_and_can_be_asked_again() {
    let rig = rig();
    let surface = rig.live.surface().to_owned();
    let mut frames = LiveFrames::default();
    frames.set_registry(Some(Arc::clone(&rig.registry)));
    let lease: Arc<dyn std::any::Any + Send + Sync> = Arc::new(());
    rig.slot.set(Some(texture(6, None, &lease)));
    gpu_frame(&rig.live, 1);
    assert!(frames.frame(&surface).is_some());
    assert!(frames.readback(&surface).is_none(), "started");
    polywright_testkit::wait_until("the readback fails", &mut || {
        let reading = frames.mirrors[&surface].snapshot.as_ref();
        reading.is_some_and(|reading| reading.poll().is_some())
    });
    assert!(frames.readback(&surface).is_none(), "failed");
    assert!(frames.mirrors[&surface].snapshot.is_none());
    // Asked again, it reads again (and fails again, as quickly as it may).
    assert!(frames.readback(&surface).is_none(), "asked again");
}

#[test]
fn a_closed_gpu_views_last_frame_is_kept_as_pixels_before_its_texture_goes() {
    let rig = rig();
    let surface = rig.live.surface().to_owned();
    let egui = Context::default();
    let mut frames = LiveFrames::default();
    frames.set_registry(Some(Arc::clone(&rig.registry)));
    frames.begin(&egui, &BTreeSet::new());
    let lease: Arc<dyn std::any::Any + Send + Sync> = Arc::new(());
    let registration = Arc::downgrade(&lease);
    rig.slot.set(Some(texture(5, Some(90), &lease)));
    drop(lease);
    gpu_frame(&rig.live, 1);
    assert_eq!(
        handed(&mut frames, &surface).unwrap().1,
        Ok(TextureId::User(5))
    );
    // The view closes: the host lets go, the UI keeps the frame.
    rig.slot.set(None);
    rig.registry.remove(&surface);
    polywright_testkit::wait_until("the last frame is read back", &mut || {
        frames.set_registry(Some(Arc::clone(&rig.registry)));
        frames.mirrors[&surface].gpu.is_none()
    });
    assert!(registration.upgrade().is_none(), "the registration went");
    assert_eq!(
        handed(&mut frames, &surface),
        Some((2, Err([90, 0, 0, 255].repeat(8))))
    );
    frames.set_registry(Some(Arc::clone(&rig.registry)));
    assert!(frames.mirrors.is_empty(), "taken, so let go");
}

#[test]
fn a_closed_gpu_view_whose_readback_fails_is_let_go() {
    let rig = rig();
    let surface = rig.live.surface().to_owned();
    let mut frames = LiveFrames::default();
    frames.set_registry(Some(Arc::clone(&rig.registry)));
    let lease: Arc<dyn std::any::Any + Send + Sync> = Arc::new(());
    rig.slot.set(Some(texture(5, None, &lease)));
    gpu_frame(&rig.live, 1);
    assert!(frames.frame(&surface).is_some());
    rig.registry.remove(&surface);
    polywright_testkit::wait_until("the mirror goes", &mut || {
        frames.set_registry(Some(Arc::clone(&rig.registry)));
        frames.mirrors.is_empty()
    });
}
