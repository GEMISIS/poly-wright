//! What a host's UI reaches its live views by: a [`SurfaceRegistry`] of
//! [`LiveView`]s, keyed by the surface id their descriptors carry. Each
//! holds the view's frames (the [`FrameBoard`] and the latest
//! [`FrameReady`] not yet drawn) and its fast path: input, presentation and
//! visibility go straight to the view's session, never through the pipe
//! engine.
//!
//! The host adds a view when it opens one and removes it when it closes;
//! the UI only looks views up. Nothing the UI calls blocks: lookups and
//! [`LiveView::take_frame`] use `try_lock`, and every post is a channel
//! send. Each change and each frame wakes the UI through the registry's
//! [`Wake`], so a lookup that met a writer is simply tried again next
//! frame.
//!
//! The `file` profile's pixels are on the board. A GPU profile's frames
//! are in a texture the host registered with the UI's renderer: its sink
//! publishes the [`GpuTexture`] in the view's [`TextureSlot`] once per
//! generation, and a frame whose layout names a GPU profile is drawn from
//! it.

use std::any::Any;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};

use crate::event::FrameReady;
use crate::frames::{Canvas, FrameBoard};
use crate::hub::View;
use crate::session::{Input, MAX_DAMAGE};

/// Wakes the UI: asks its window to draw again.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What the host does when the UI says a view was shown or hidden: tell
/// the app, or stop its run. Called on the UI's thread, so it must not
/// block.
pub type OnVisible = Box<dyn Fn(bool) + Send + Sync>;

/// `mutex`'s value, unless someone else holds it right now.
fn try_take<T>(mutex: &Mutex<T>) -> Option<std::sync::MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// Reads a GPU frame's pixels back, waiting for the GPU: for a snapshot,
/// on a thread of its own, never per frame.
pub type Readback = Arc<dyn Fn() -> Result<Canvas, String> + Send + Sync>;

/// A GPU profile's frames, as the host registered them with the UI's
/// renderer.
#[derive(Clone)]
pub struct GpuTexture {
    /// The renderer's id for the texture: egui's `TextureId::User`.
    pub id: u64,
    /// Its size in pixels: width, height.
    pub size: [u32; 2],
    /// Its pixels, read back.
    pub readback: Readback,
    /// Keeps the registration: the host frees `id` once every copy of
    /// this is gone, so a UI that still draws the frame keeps it.
    pub lease: Arc<dyn Any + Send + Sync>,
}

impl fmt::Debug for GpuTexture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GpuTexture")
            .field("id", &self.id)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// Where a view's [`GpuTexture`] is published: by the host's sink, once
/// per generation, and read by the UI without waiting.
#[derive(Debug, Default)]
pub struct TextureSlot(Mutex<Option<GpuTexture>>);

impl TextureSlot {
    /// Publish `texture`, or say there is none. The host's side: it may
    /// wait for a UI read to finish, which never takes long.
    pub fn set(&self, texture: Option<GpuTexture>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = texture;
    }

    /// The texture: `Some(None)` when there is none, `None` while the host
    /// is publishing one (it wakes the UI after).
    pub fn try_get(&self) -> Option<Option<GpuTexture>> {
        try_take(&self.0).map(|texture| texture.clone())
    }
}

/// One live view, as the UI sees it.
pub struct LiveView {
    /// The view.
    view: Arc<View>,
    /// Its GPU profile's texture.
    texture: Arc<TextureSlot>,
    /// The latest frame the UI hasn't taken yet.
    frame: Mutex<Option<FrameReady>>,
    /// Whether the UI last said the view shows.
    visible: AtomicBool,
    /// What the host does about a change of visibility.
    on_visible: OnVisible,
}

impl LiveView {
    /// `view`, visible, with the host's `on_visible`.
    pub fn new(view: Arc<View>, on_visible: OnVisible) -> Self {
        Self {
            view,
            texture: Arc::default(),
            frame: Mutex::new(None),
            visible: AtomicBool::new(true),
            on_visible,
        }
    }

    /// This view, with its GPU texture published in `slot`, which the
    /// host's sink holds.
    pub fn with_texture(mut self, slot: Arc<TextureSlot>) -> Self {
        self.texture = slot;
        self
    }

    /// The GPU profile's texture, as [`TextureSlot::try_get`] gives it.
    pub fn texture(&self) -> Option<Option<GpuTexture>> {
        self.texture.try_get()
    }

    /// The view's surface id.
    pub fn surface(&self) -> &str {
        self.view.surface()
    }

    /// The `file` profile's canvas: lock it with [`FrameBoard::try_lock`].
    pub fn board(&self) -> &FrameBoard {
        self.view.board()
    }

    /// The latest frame not taken yet, with the damage of every frame since
    /// the last one taken merged in. `None` when there is none, or when the
    /// host is recording one right now (it wakes the UI after).
    pub fn take_frame(&self) -> Option<FrameReady> {
        try_take(&self.frame)?.take()
    }

    /// One UI frame's input, for the app: pointer moves in it are
    /// coalesced.
    pub fn post_input(&self, batch: Vec<Input>) {
        self.view.post_input(batch);
    }

    /// Frame `seq` is on screen.
    pub fn post_presented(&self, seq: u64) {
        self.view.post_presented(seq);
    }

    /// The view was shown or hidden this UI frame. Only a change reaches
    /// the host.
    pub fn set_visible(&self, visible: bool) {
        if self.visible.swap(visible, Ordering::SeqCst) != visible {
            (self.on_visible)(visible);
        }
    }

    /// Whether the UI last said the view shows.
    pub fn visible(&self) -> bool {
        self.visible.load(Ordering::SeqCst)
    }

    /// The host copied `ready`'s pixels: keep it for the UI. A frame the UI
    /// hasn't taken yet is replaced, its damage added to `ready`'s.
    pub fn frame_ready(&self, ready: FrameReady) {
        let mut frame = self.frame.lock().unwrap_or_else(PoisonError::into_inner);
        let merged = match frame.take() {
            Some(old) => merge(old, ready),
            None => ready,
        };
        *frame = Some(merged);
    }
}

/// `new`, with `old`'s damage added: all of the frame when either changed
/// all of it, when the generation changed, or when the rectangles pass
/// [`MAX_DAMAGE`].
fn merge(old: FrameReady, mut new: FrameReady) -> FrameReady {
    new.damage = match (old.damage, new.damage.take()) {
        (Some(mut rects), Some(more)) if old.generation == new.generation => {
            rects.extend(more);
            (rects.len() <= MAX_DAMAGE).then_some(rects)
        }
        _ => None,
    };
    new
}

/// A host's live views, for its UI. See the [module docs](self).
pub struct SurfaceRegistry {
    /// The views.
    views: Mutex<BTreeMap<String, Arc<LiveView>>>,
    /// Wakes the UI.
    wake: Wake,
}

impl SurfaceRegistry {
    /// An empty registry that wakes the UI with `wake`.
    pub fn new(wake: Wake) -> Self {
        Self {
            views: Mutex::default(),
            wake,
        }
    }

    /// The view `surface`, if it is open. `None` also while the host is
    /// adding or removing one, which wakes the UI after.
    pub fn get(&self, surface: &str) -> Option<Arc<LiveView>> {
        try_take(&self.views)?.get(surface).cloned()
    }

    /// Every open view's surface id; empty while the host is adding or
    /// removing one.
    pub fn surfaces(&self) -> Vec<String> {
        self.try_surfaces().unwrap_or_default()
    }

    /// Every open view's surface id, or `None` while the host is adding or
    /// removing one, so that a caller can tell "none open" from "busy".
    pub fn try_surfaces(&self) -> Option<Vec<String>> {
        try_take(&self.views).map(|views| views.keys().cloned().collect())
    }

    /// Add `view`, and wake the UI.
    pub fn insert(&self, view: Arc<LiveView>) {
        self.change(|views| {
            views.insert(view.surface().to_owned(), view);
        });
    }

    /// Remove the view `surface`, and wake the UI.
    pub fn remove(&self, surface: &str) -> Option<Arc<LiveView>> {
        let mut removed = None;
        self.change(|views| removed = views.remove(surface));
        removed
    }

    /// Wake the UI: a frame is ready.
    pub fn wake(&self) {
        (self.wake)();
    }

    /// Apply `edit` to the views, then wake the UI.
    fn change(&self, edit: impl FnOnce(&mut BTreeMap<String, Arc<LiveView>>)) {
        edit(&mut self.views.lock().unwrap_or_else(PoisonError::into_inner));
        self.wake();
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
