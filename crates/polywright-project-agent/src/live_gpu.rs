//! The window's GPU, as the composition root hands it over: its device and
//! queue (built panels are drawn on it off screen, for their visual check)
//! and its renderer's textures, for frames drawn on the GPU.

use std::fmt;
use std::sync::Arc;

use pipeui_sys::wgpu;
use pipeui_sys::{Gpu, Settings};

/// The window's renderer, as a host registers textures with it. Each call
/// takes the renderer's write lock briefly; never call one on the UI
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

/// What GPU drawing needs: the window's device and queue, its renderer's
/// textures, and which GPU profiles are on.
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
