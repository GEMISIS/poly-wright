//! The `dxgi` profile (Windows, protocol §4). **Untested on real Windows**:
//! compile-checked, tested through a fake [`Shared`], and left out of
//! [`crate::profiles`] unless [`crate::Settings::dxgi`] is on.
//!
//! The host creates each generation's D3D11 textures (BGRA8, shared NT
//! handle and keyed mutex) and names each with a random name, which
//! `welcome` and `resize` carry as `names`. On `frame` it acquires the
//! slot's keyed mutex with key 1, copies the slot to a CPU staging texture,
//! releases with key 0, and uploads the pixels into the slot's wgpu
//! texture, which the blit draws into the sink's target. The CPU copy keeps
//! wgpu's own backend out of the way: it works on DX12, Vulkan or GL alike.
//!
//! The backend's logic builds on every platform; the D3D11 side
//! (`D3d11`) only on Windows.

#[cfg(windows)]
mod d3d11;

use pipeui_surface::Backend;
use pipeui_surface::model::Layout;
use pipeui_surface::proto::Rect;
use pipeui_surface::seams::{OsRng, mint_id};
use serde_json::{Map, Value};

#[cfg(windows)]
pub use d3d11::D3d11;

use crate::DXGI;
use crate::gpu::{Compositor, Gpu, GpuSink, slot_texture, write_texture};

/// The shared textures, behind a seam so the logic is tested anywhere.
pub trait Shared: Send {
    /// Create one shared BGRA8 texture of `width × height` per name, named
    /// so, replacing the last generation's.
    fn create(&mut self, width: u32, height: u32, names: &[String]) -> Result<(), String>;

    /// Copy `slot` out under its keyed mutex (acquire 1, release 0) into
    /// `out` as BGRA8 rows, returning the bytes per row.
    fn read(&mut self, slot: u32, out: &mut Vec<u8>) -> Result<u32, String>;
}

/// The `dxgi` backend. See the [module docs](self).
pub struct DxgiBackend {
    /// The blit and the sink.
    compositor: Compositor,
    /// The shared textures.
    shared: Box<dyn Shared>,
    /// The last slot read.
    scratch: Vec<u8>,
}

impl std::fmt::Debug for DxgiBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DxgiBackend")
            .field("compositor", &self.compositor)
            .finish_non_exhaustive()
    }
}

impl DxgiBackend {
    /// A backend on `gpu` handing frames to `sink`, over `shared`.
    pub fn with_shared(gpu: Gpu, sink: Box<dyn GpuSink>, shared: Box<dyn Shared>) -> Self {
        Self {
            compositor: Compositor::new(gpu, sink),
            shared,
            scratch: Vec::new(),
        }
    }

    /// A backend over a new D3D11 device on the default adapter.
    #[cfg(windows)]
    pub fn new(gpu: Gpu, sink: Box<dyn GpuSink>) -> Result<Self, String> {
        D3d11::new().map(|device| Self::with_shared(gpu, sink, Box::new(device)))
    }
}

impl Backend for DxgiBackend {
    fn profile(&self) -> &str {
        DXGI
    }

    fn create(&mut self, _generation: u64, layout: &Layout) -> Result<Map<String, Value>, String> {
        let (width, height) = (layout.width, layout.height);
        let id = mint_id(&OsRng).unwrap_or_default();
        let names: Vec<String> = (0..layout.slots)
            .map(|slot| format!("pipeui-{id}-{slot}"))
            .collect();
        self.shared.create(width, height, &names).map(|()| {
            let device = &self.compositor.gpu.device;
            let slots = names
                .iter()
                .map(|_| slot_texture(device, width, height))
                .collect();
            self.compositor.set(slots, width, height);
            Map::from_iter([("names".to_owned(), Value::from(names))])
        })
    }

    fn frame(&mut self, slot: u32, damage: Option<&[Rect]>) -> Result<(), String> {
        let read = self.shared.read(slot, &mut self.scratch);
        read.and_then(|pitch| {
            if let Some(texture) = self.compositor.slots.get(slot as usize) {
                write_texture(&self.compositor.gpu, texture, &self.scratch, pitch);
            }
            self.compositor.frame(slot, damage)
        })
    }
}

#[cfg(test)]
mod tests;
