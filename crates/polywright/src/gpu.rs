//! The window's GPU, shared with live app views: eframe's wgpu device and
//! queue, and its egui renderer, through which a view's frames texture is
//! registered ([`EguiTextures`]). `main.rs` passes [`live_gpu`] the
//! window's `RenderState`; a window without one (glow, headless) leaves
//! views the `file` profile.
//!
//! Every call takes the renderer's write lock, which eframe also takes once
//! a frame to draw, on the UI thread after the app's update. A view's thread
//! registers once per generation, for as long as one bind group takes; the
//! last holder of a registration frees it, a view's thread or the UI's
//! between draws. So nobody waits long, and the UI never waits on itself.

use std::sync::Arc;

use eframe::egui::TextureId;
use eframe::egui::mutex::RwLock;
use eframe::egui_wgpu::{Renderer, wgpu};
use pipeui_sys::{Gpu, Settings};
use polywright_project_agent::{LiveGpu, Textures};

/// Whether the `dxgi` profile is on (Windows). Off: it is compile-checked
/// and tested through fakes, not yet on real Windows. A setting can take
/// its place once it has been (Settings > Advanced, next to the debug
/// window's switch, is where a hidden one would go).
pub const DXGI: bool = false;

/// The window's egui renderer, registering live views' textures.
pub struct EguiTextures {
    /// The device the renderer draws with.
    device: wgpu::Device,
    /// The renderer.
    renderer: Arc<RwLock<Renderer>>,
}

/// A texture id's number: a native texture's id is always
/// `TextureId::User`.
fn user_id(id: TextureId) -> u64 {
    let (TextureId::User(number) | TextureId::Managed(number)) = id;
    number
}

/// The view a frames texture is sampled through.
fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

impl Textures for EguiTextures {
    fn register(&self, texture: &wgpu::Texture) -> u64 {
        let id = self.renderer.write().register_native_texture(
            &self.device,
            &view(texture),
            wgpu::FilterMode::Linear,
        );
        user_id(id)
    }

    fn update(&self, id: u64, texture: &wgpu::Texture) {
        self.renderer.write().update_egui_texture_from_wgpu_texture(
            &self.device,
            &view(texture),
            wgpu::FilterMode::Linear,
            TextureId::User(id),
        );
    }

    fn free(&self, id: u64) {
        self.renderer.write().free_texture(&TextureId::User(id));
    }
}

/// The window's GPU for live views: its `device`, `queue` and `renderer`,
/// from eframe's `RenderState`.
pub fn live_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &Arc<RwLock<Renderer>>,
) -> LiveGpu {
    LiveGpu {
        gpu: Gpu::new(device.clone(), queue.clone()),
        textures: Arc::new(EguiTextures {
            device: device.clone(),
            renderer: Arc::clone(renderer),
        }),
        settings: Settings { dxgi: DXGI },
    }
}

#[cfg(test)]
#[path = "gpu_tests.rs"]
mod tests;
