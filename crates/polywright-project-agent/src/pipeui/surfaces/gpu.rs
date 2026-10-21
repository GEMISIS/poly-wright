//! Live views' GPU profiles: the platform's backend for each view whose
//! command allows `gpu` ([`GpuBackends`]), and the sink ([`TextureSink`])
//! that registers its frames' texture with the window's renderer and
//! publishes it in the view's [`TextureSlot`].
//!
//! - **Threads.** A backend hands the sink each frame on the view's own
//!   thread, once the GPU has finished with it. Only the first frame of a
//!   generation brings a new texture, so registering ([`Textures`], under
//!   the renderer's write lock for as long as one bind group takes) happens
//!   once per generation, never on the UI thread and never per frame.
//! - **One id per view.** A new generation points the view's id at its new
//!   texture, which lets the old one go; the UI keeps drawing the same id.
//! - **Freed last.** The id is freed when the last [`GpuTexture::lease`] is
//!   dropped: the sink's when the view closes, the UI's once it has its own
//!   copy of the frame it keeps showing.
//! - **Fallback.** A frame whose layout says `file` is drawn from the board
//!   instead, so a view that fell back from its GPU profile needs nothing
//!   from here.

use std::fmt;
use std::sync::Arc;

use pipeui_core::doc::ProfileChoice;
use pipeui_surface::proto::Rect;
use pipeui_surface::{Backend, GpuTexture, TextureSlot};
use pipeui_sys::wgpu;
use pipeui_sys::{Gpu, GpuSink, Launched, Settings, read_rgba};

use super::{Backends, ViewLink};

/// The window's renderer, as the host registers textures with it. Each
/// call takes the renderer's write lock briefly; never call one on the UI
/// thread while it draws.
pub trait Textures: Send + Sync {
    /// Register `texture` (Rgba8Unorm), returning its id: egui's
    /// `TextureId::User`.
    fn register(&self, texture: &wgpu::Texture) -> u64;

    /// Point `id` at `texture` instead, letting the old texture go.
    fn update(&self, id: u64, texture: &wgpu::Texture);

    /// Free `id`.
    fn free(&self, id: u64);
}

/// What GPU frames need: the window's device and queue, its renderer's
/// textures, and which profiles are on.
#[derive(Clone)]
pub struct LiveGpu {
    /// The device and queue the window renders with.
    pub gpu: Gpu,
    /// The window's renderer.
    pub textures: Arc<dyn Textures>,
    /// Which profiles are on (`dxgi` is off by default).
    pub settings: Settings,
}

impl fmt::Debug for LiveGpu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveGpu")
            .field("gpu", &self.gpu)
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

/// Builds a view's backend: [`pipeui_sys::platform_backend`], or a fake.
pub(crate) type MakeBackend = Arc<
    dyn Fn(
            Settings,
            Gpu,
            Box<dyn GpuSink>,
            Arc<Launched>,
        ) -> Result<Option<Box<dyn Backend>>, String>
        + Send
        + Sync,
>;

/// The platform's GPU profile, then `file`.
pub(crate) struct GpuBackends {
    /// The window's GPU.
    pub(crate) live: LiveGpu,
    /// Builds each view's backend.
    pub(crate) make: MakeBackend,
}

impl GpuBackends {
    /// The platform's backends on `live`.
    pub(crate) fn new(live: LiveGpu) -> Self {
        Self {
            live,
            make: Arc::new(pipeui_sys::platform_backend),
        }
    }
}

/// Whether `order` puts `gpu` before `file`.
fn gpu_first(order: &[ProfileChoice]) -> bool {
    let at = |choice| {
        order
            .iter()
            .position(|&c| c == choice)
            .unwrap_or(usize::MAX)
    };
    at(ProfileChoice::Gpu) < at(ProfileChoice::File)
}

impl Backends for GpuBackends {
    fn profiles(&self) -> Vec<String> {
        pipeui_sys::profiles(self.live.settings)
    }

    fn backends(&self, order: &[ProfileChoice], link: &ViewLink) -> Vec<Box<dyn Backend>> {
        if !gpu_first(order) {
            return Vec::new();
        }
        let live = &self.live;
        let sink = TextureSink::new(live, Arc::clone(&link.texture));
        let made = (self.make)(
            live.settings,
            live.gpu.clone(),
            Box::new(sink),
            Arc::clone(&link.app),
        );
        made.unwrap_or_else(|error| {
            tracing::warn!(%error, "a live view's GPU profile couldn't start, so it uses the file profile");
            None
        })
        .into_iter()
        .collect()
    }
}

/// A view's registration with the renderer, freed when the last holder
/// lets go.
struct Registration {
    /// The id.
    id: u64,
    /// The renderer.
    textures: Arc<dyn Textures>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.textures.free(self.id);
    }
}

/// A GPU profile's sink: see the [module docs](self).
pub(crate) struct TextureSink {
    /// The window's device, for readbacks.
    gpu: Gpu,
    /// The window's renderer.
    textures: Arc<dyn Textures>,
    /// Where the UI finds the texture.
    slot: Arc<TextureSlot>,
    /// The texture registered now, and its registration.
    current: Option<(wgpu::Texture, Arc<Registration>)>,
}

impl TextureSink {
    /// A sink registering with `live`'s renderer and publishing in `slot`.
    pub(crate) fn new(live: &LiveGpu, slot: Arc<TextureSlot>) -> Self {
        Self {
            gpu: live.gpu.clone(),
            textures: Arc::clone(&live.textures),
            slot,
            current: None,
        }
    }
}

impl GpuSink for TextureSink {
    fn frame(&mut self, texture: &wgpu::Texture, _damage: Option<&[Rect]>) {
        if self.current.as_ref().is_some_and(|(now, _)| now == texture) {
            return;
        }
        let lease = match self.current.take() {
            Some((_, lease)) => {
                self.textures.update(lease.id, texture);
                lease
            }
            None => Arc::new(Registration {
                id: self.textures.register(texture),
                textures: Arc::clone(&self.textures),
            }),
        };
        let (gpu, kept) = (self.gpu.clone(), texture.clone());
        self.slot.set(Some(GpuTexture {
            id: lease.id,
            size: [texture.width(), texture.height()],
            readback: Arc::new(move || read_rgba(&gpu, &kept)),
            lease: Arc::clone(&lease) as Arc<dyn std::any::Any + Send + Sync>,
        }));
        self.current = Some((texture.clone(), lease));
    }
}

impl Drop for TextureSink {
    fn drop(&mut self) {
        self.slot.set(None);
    }
}

#[cfg(test)]
mod tests;
