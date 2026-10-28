use pipeui_surface::proto::Format;
use pipeui_surface::{
    Canvas, FrameReady, Hub, HubConfig, Layout, LiveView, Seams, Size, ViewConfig,
};
use polywright_testkit::TempProject;

use super::*;

/// A registry with one live view (no app connected), and the folder its
/// files live in.
struct Rig {
    registry: Arc<SurfaceRegistry>,
    live: Arc<LiveView>,
    _dir: TempProject,
}

fn rig() -> Rig {
    let dir = TempProject::new();
    let config = HubConfig {
        base_dir: dir.path().to_owned(),
        profiles: vec!["file".to_owned()],
    };
    let hub = Hub::new(config, Seams::default());
    let view = hub
        .open(ViewConfig::new(Size::new(4, 2, 1.0)), Vec::new())
        .unwrap();
    let live = Arc::new(LiveView::new(Arc::new(view), Box::new(|_| {})));
    let registry = Arc::new(SurfaceRegistry::new(Arc::new(|| {})));
    registry.insert(Arc::clone(&live));
    Rig {
        registry,
        live,
        _dir: dir,
    }
}

/// Frame `seq` is on `live`'s 4×2 board, every byte `fill`.
fn draw(live: &LiveView, seq: u64, fill: u8) {
    {
        let mut canvas = live.board().lock();
        *canvas = Canvas::new(4, 2);
        canvas.rgba.fill(fill);
    }
    live.frame_ready(FrameReady {
        slot: 0,
        generation: 1,
        seq,
        damage: None,
        layout: Layout::new("file", Format::Rgba8, Size::new(4, 2, 1.0), 3),
        dropped: 0,
    });
}

/// Which surface each preview shows: `game` on the panel `p`, as `surface`.
fn shown(surface: &str) -> BTreeMap<(String, String), String> {
    BTreeMap::from([(("p".to_owned(), "game".to_owned()), surface.to_owned())])
}

#[test]
fn a_previews_frames_are_shown_and_reported_on_screen() {
    let egui = Context::default();
    let rig = rig();
    let surface = rig.live.surface().to_owned();
    let mut frames = LiveFrames::default();
    // Before the worker shares its views, there is nothing to show.
    frames.sync(&egui, None, &shown(&surface));
    assert_eq!(frames.frame("p", "game"), None);
    frames.presented();
    frames.sync(&egui, Some(Arc::clone(&rig.registry)), &shown(&surface));
    assert_eq!(frames.frame("p", "other"), None, "no such preview");
    assert_eq!(frames.frame("p", "game"), None, "no frame yet");
    draw(&rig.live, 1, 7);
    let (first, size) = frames.frame("p", "game").unwrap();
    assert_eq!(size, [4, 2]);
    // The same frame again, and a newer one into the same texture.
    assert_eq!(frames.frame("p", "game").unwrap().0, first);
    frames.presented();
    draw(&rig.live, 2, 9);
    assert_eq!(frames.frame("p", "game").unwrap().0, first);
    frames.presented();
    frames.presented();
    // While the hub writes the board, the last frame shows.
    draw(&rig.live, 3, 1);
    {
        let _writing = rig.live.board().lock();
        assert_eq!(frames.frame("p", "game").unwrap().0, first);
    }
    // A surface the registry no longer has shows its last frame.
    rig.registry.remove(&surface);
    assert!(frames.frame("p", "game").is_some());
    frames.presented();
    // A preview that closed lets its frame go.
    frames.sync(&egui, Some(Arc::clone(&rig.registry)), &BTreeMap::new());
    assert_eq!(frames.frame("p", "game"), None);
}
