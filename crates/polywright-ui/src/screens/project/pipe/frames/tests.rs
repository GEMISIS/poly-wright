use std::sync::Mutex;

use eframe::egui::{Key, Modifiers};
use pipeui_core::wellknown::{PointerKind, SurfaceInput};
use pipeui_surface::proto::{Format, Rect};
use pipeui_surface::{Hub, HubConfig, Layout, Seams, Size, ViewConfig};
use polywright_testkit::TempProject;

use super::*;

/// A registry with one live view (no app connected), what its host was
/// told about visibility, and the folder its files live in.
struct Rig {
    registry: Arc<SurfaceRegistry>,
    live: Arc<LiveView>,
    visible: Arc<Mutex<Vec<bool>>>,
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
    let live = Arc::new(LiveView::new(Arc::new(view.unwrap()), on_visible));
    let registry = Arc::new(SurfaceRegistry::new(Arc::new(|| {})));
    registry.insert(Arc::clone(&live));
    Rig {
        registry,
        live,
        visible,
        _dir: dir,
    }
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
