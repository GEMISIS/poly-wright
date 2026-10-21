use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use super::*;
use crate::hub::{Hub, HubConfig, Seams, ViewConfig};
use crate::model::{Layout, Size};
use crate::proto::{Format, Rect};

fn view(base: &std::path::Path) -> Arc<View> {
    let hub = Hub::new(
        HubConfig {
            base_dir: base.to_owned(),
            profiles: vec!["file".to_owned()],
        },
        Seams::default(),
    );
    Arc::new(
        hub.open(ViewConfig::new(Size::new(4, 2, 1.0)), Vec::new())
            .unwrap(),
    )
}

fn ready(seq: u64, generation: u64, damage: Option<Vec<Rect>>) -> FrameReady {
    FrameReady {
        slot: 0,
        generation,
        seq,
        damage,
        layout: Layout::new("file", Format::Bgra8, Size::new(4, 2, 1.0), 3),
        dropped: 0,
    }
}

fn rect(x: u32) -> Rect {
    Rect::from([x, 0, 1, 1])
}

#[test]
fn views_come_and_go_and_each_change_wakes_the_ui() {
    let base = tempfile::tempdir().unwrap();
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&wakes);
    let registry = SurfaceRegistry::new(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    let live = Arc::new(LiveView::new(view(base.path()), Box::new(|_| {})));
    let surface = live.surface().to_owned();
    assert!(registry.get(&surface).is_none());
    registry.insert(Arc::clone(&live));
    assert_eq!(registry.surfaces(), vec![surface.clone()]);
    assert_eq!(registry.get(&surface).unwrap().surface(), surface);
    registry.wake();
    assert!(registry.remove(&surface).is_some());
    assert!(registry.remove(&surface).is_none());
    assert_eq!(wakes.load(Ordering::SeqCst), 4);
}

#[test]
fn a_busy_registry_answers_nothing_rather_than_wait() {
    let registry = SurfaceRegistry::new(Arc::new(|| {}));
    let held = registry.views.lock().unwrap();
    assert!(registry.get("s_x").is_none());
    assert!(registry.surfaces().is_empty());
    assert_eq!(registry.try_surfaces(), None);
    drop(held);
    assert_eq!(registry.try_surfaces(), Some(Vec::new()));
    // A poisoned lock still answers.
    let poisoned = Arc::new(SurfaceRegistry::new(Arc::new(|| {})));
    let inner = Arc::clone(&poisoned);
    let _ = std::thread::spawn(move || {
        let _held = inner.views.lock().unwrap();
        panic!("poison the registry");
    })
    .join();
    assert!(poisoned.surfaces().is_empty());
    poisoned.insert(Arc::new(LiveView::new(
        view(tempfile::tempdir().unwrap().path()),
        Box::new(|_| {}),
    )));
    assert_eq!(poisoned.surfaces().len(), 1);
}

#[test]
fn frames_wait_for_the_ui_with_their_damage_merged() {
    let base = tempfile::tempdir().unwrap();
    let live = LiveView::new(view(base.path()), Box::new(|_| {}));
    assert_eq!(live.take_frame(), None);
    live.frame_ready(ready(1, 1, Some(vec![rect(0)])));
    live.frame_ready(ready(2, 1, Some(vec![rect(1)])));
    let taken = live.take_frame().unwrap();
    assert_eq!((taken.seq, taken.damage), (2, Some(vec![rect(0), rect(1)])));
    assert_eq!(live.take_frame(), None);
    // Whole frames, a new generation and too many rects all mean all of it.
    live.frame_ready(ready(3, 1, None));
    live.frame_ready(ready(4, 1, Some(vec![rect(0)])));
    assert_eq!(live.take_frame().unwrap().damage, None);
    live.frame_ready(ready(5, 1, Some(vec![rect(0)])));
    live.frame_ready(ready(6, 2, Some(vec![rect(0)])));
    assert_eq!(live.take_frame().unwrap().damage, None);
    live.frame_ready(ready(7, 2, Some(vec![rect(0); MAX_DAMAGE])));
    live.frame_ready(ready(8, 2, Some(vec![rect(1)])));
    assert_eq!(live.take_frame().unwrap().damage, None);
    // The UI never waits on the host's copy.
    live.frame_ready(ready(9, 2, None));
    let held = live.frame.lock().unwrap();
    assert_eq!(live.take_frame(), None);
    drop(held);
    assert_eq!(live.take_frame().unwrap().seq, 9);
}

#[test]
fn the_fast_path_reaches_the_view_and_only_visibility_changes_reach_the_host() {
    let base = tempfile::tempdir().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let live = LiveView::new(
        view(base.path()),
        Box::new(move |visible| log.lock().unwrap().push(visible)),
    );
    assert!(live.visible());
    live.set_visible(true);
    live.set_visible(false);
    live.set_visible(false);
    live.set_visible(true);
    assert_eq!(*seen.lock().unwrap(), vec![false, true]);
    assert!(live.visible());
    live.post_input(vec![Input::Focus(true)]);
    live.post_presented(1);
    assert!(live.board().try_lock().is_some());
    // The view is still running: its waiting descriptor is there.
    let first = live.view.wait_event(Duration::from_secs(5));
    assert!(matches!(first, Some(crate::Event::Descriptor(_))));
}

#[test]
fn a_gpu_texture_is_published_once_and_read_without_waiting() {
    let base = tempfile::tempdir().unwrap();
    let plain = LiveView::new(view(base.path()), Box::new(|_| {}));
    assert!(matches!(plain.texture(), Some(None)));
    let slot = Arc::new(TextureSlot::default());
    let live = LiveView::new(view(base.path()), Box::new(|_| {})).with_texture(Arc::clone(&slot));
    assert!(matches!(live.texture(), Some(None)));
    slot.set(Some(GpuTexture {
        id: 7,
        size: [4, 2],
        readback: Arc::new(|| Ok(Canvas::new(4, 2))),
        lease: Arc::new(()),
    }));
    let texture = live.texture().flatten().unwrap();
    assert_eq!((texture.id, texture.size), (7, [4, 2]));
    assert_eq!((texture.readback)().unwrap().width, 4);
    assert_eq!(
        format!("{texture:?}"),
        "GpuTexture { id: 7, size: [4, 2], .. }"
    );
    // The UI never waits on the host's publishing.
    let held = slot.0.lock().unwrap();
    assert!(live.texture().is_none());
    drop(held);
    slot.set(None);
    assert!(matches!(live.texture(), Some(None)));
}
