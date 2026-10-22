//! Built panels drawn off screen, for their visual check and preview
//! ([`polywright_project_agent::PanelCamera`]): the panel's view, after
//! what its smoke test presented, laid out by egui in PolyWright's own
//! theme and fonts on a page that scrolls as the workspace's does, then
//! rendered by egui's wgpu renderer into a texture and read back as PNG.
//!
//! It runs on the service's blocking pool, never the UI thread, on the
//! window's own GPU device when it shares one, else on a device of its own
//! made the first time a panel is drawn. Each picture has an egui context
//! and renderer of its own, so pictures never share state with the window.

use std::io::Cursor;
use std::sync::{Mutex, PoisonError};

use eframe::egui;
use eframe::egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor, wgpu};
use pipeui_core::compile::Compiled;
use pipeui_core::engine::Update;
use pipeui_egui::{ImageCache, PanelView, Picture, StandaloneHost, Theme};
use pipeui_sys::{Gpu, TARGET_FORMAT, read_rgba, target_texture};
use polywright_project_agent::{PanelCamera, ProjectFiles};
use polywright_ui::theme::{self, Appearance};

/// How many frames a picture is laid out over: egui sizes some things
/// from the frame before (a split's panes, a row's height).
pub const SETTLE_FRAMES: usize = 4;

/// The page's background, under the panel, as the workspace's dark one.
const PAGE: wgpu::Color = wgpu::Color {
    r: 0.07,
    g: 0.07,
    b: 0.08,
    a: 1.0,
};

/// Draws panels off screen.
pub struct OffscreenCamera {
    /// The GPU, once there is one: the window's, or one made on first use;
    /// `None` inside when no adapter could be had.
    gpu: Mutex<Option<Option<Gpu>>>,
    /// Makes a GPU of its own when it has none.
    make: fn() -> Option<Gpu>,
}

impl OffscreenCamera {
    /// A camera on `gpu`, the window's device when it shares one; with
    /// none, it makes one the first time it draws.
    pub fn new(gpu: Option<Gpu>) -> Self {
        Self::with_maker(gpu, Gpu::headless)
    }

    /// [`OffscreenCamera::new`], making a device with `make`.
    pub fn with_maker(gpu: Option<Gpu>, make: fn() -> Option<Gpu>) -> Self {
        Self {
            gpu: Mutex::new(gpu.map(Some)),
            make,
        }
    }

    /// Its GPU, made now if it has none yet.
    fn gpu(&self) -> Result<Gpu, String> {
        let mut gpu = self.gpu.lock().unwrap_or_else(PoisonError::into_inner);
        let gpu = gpu.get_or_insert_with(self.make);
        gpu.clone()
            .ok_or_else(|| "no GPU adapter to draw the panel with".to_owned())
    }
}

impl PanelCamera for OffscreenCamera {
    fn shoot(
        &self,
        compiled: &Compiled,
        updates: &[Update],
        size: [u32; 2],
        files: &ProjectFiles,
    ) -> Result<Vec<u8>, String> {
        let gpu = self.gpu()?;
        let (shapes, textures) = lay_out(compiled, updates, size, files);
        render(&gpu, &shapes, textures, size).and_then(|rgba| png(size, rgba))
    }
}

/// What a laid-out picture paints: its shapes, and every texture change
/// its frames made, in order.
type Painted = (
    Vec<egui::epaint::ClippedPrimitive>,
    Vec<egui::TexturesDelta>,
);

/// Lay `compiled` out at `size` after `updates`, over [`SETTLE_FRAMES`]
/// frames, in PolyWright's dark theme, the pictures it asks for read
/// through `files` and decoded between frames, as the window's host does.
fn lay_out(
    compiled: &Compiled,
    updates: &[Update],
    size: [u32; 2],
    files: &ProjectFiles,
) -> Painted {
    let ctx = egui::Context::default();
    theme::install(&ctx, Appearance::Dark);
    let mut view = PanelView::new(compiled);
    view.apply(updates.to_vec());
    let rect =
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
    let input = egui::RawInput {
        screen_rect: Some(rect),
        ..egui::RawInput::default()
    };
    let mut textures = Vec::new();
    let mut shapes = Vec::new();
    let mut host: Option<StandaloneHost> = None;
    for _ in 0..SETTLE_FRAMES {
        let output = ctx.run_ui(input.clone(), |ui| {
            let host =
                host.get_or_insert_with(|| StandaloneHost::new(Theme::for_visuals(ui.visuals())));
            egui::Frame::central_panel(ui.style()).show(ui, |ui| {
                pipeui_egui::page::scroll(ui, "polywright-panel-shot", |ui| {
                    view.show(ui, host);
                });
            });
        });
        textures.push(output.textures_delta);
        shapes = ctx.tessellate(output.shapes, 1.0);
        if let Some(host) = host.as_mut() {
            supply(&ctx, &mut host.images, files);
        }
    }
    (shapes, textures)
}

/// Decode every picture `images` was asked for since the last frame: a
/// file read through `files`, or the bytes that arrived on a port; one
/// that isn't there is missing, one that doesn't decode failed.
fn supply(ctx: &egui::Context, images: &mut ImageCache, files: &ProjectFiles) {
    for wanted in images.take_wanted() {
        let bytes = wanted
            .bytes
            .map(|payload| payload.data)
            .or_else(|| wanted.key.path().and_then(files));
        let Some(bytes) = bytes else {
            images.fail(wanted.key, Picture::Missing);
            continue;
        };
        match image::load_from_memory(&bytes) {
            Ok(decoded) => {
                let rgba = decoded.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let picture = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                images.insert(ctx, wanted.key, picture);
            }
            Err(error) => images.fail(wanted.key, Picture::Failed(error.to_string())),
        }
    }
}

/// Render `shapes`, after `textures`, into a texture of `size` on `gpu`,
/// and read it back as RGBA.
fn render(
    gpu: &Gpu,
    shapes: &[egui::epaint::ClippedPrimitive],
    textures: Vec<egui::TexturesDelta>,
    size: [u32; 2],
) -> Result<Vec<u8>, String> {
    let (device, queue) = (&gpu.device, &gpu.queue);
    let mut renderer = Renderer::new(device, TARGET_FORMAT, RendererOptions::default());
    // Each delta is applied whole, in order: the font atlas comes first.
    for mut delta in textures {
        for (id, images) in delta.set.drain() {
            for image in &images {
                renderer.update_texture(device, queue, id, image);
            }
        }
        // A picture's renderer goes with it, and every texture in it.
        delta.clear();
    }
    let screen = ScreenDescriptor {
        size_in_pixels: size,
        pixels_per_point: 1.0,
    };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let buffers = renderer.update_buffers(device, queue, &mut encoder, shapes, &screen);
    let texture = target_texture(device, size[0], size[1]);
    let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("polywright-panel-shot"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(PAGE),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            })
            .forget_lifetime();
        renderer.render(&mut pass, shapes, &screen);
    }
    queue.submit(buffers.into_iter().chain([encoder.finish()]));
    read_rgba(gpu, &texture).map(|canvas| canvas.rgba)
}

/// `rgba`, `size` pixels, as PNG bytes.
fn png(size: [u32; 2], rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    let image = image::RgbaImage::from_raw(size[0], size[1], rgba);
    let encoded = image.and_then(|image| {
        let mut bytes = Cursor::new(Vec::new());
        let written = image.write_to(&mut bytes, image::ImageFormat::Png);
        written.ok().map(|()| bytes.into_inner())
    });
    encoded.ok_or_else(|| "the panel's pixels don't make a picture".to_owned())
}

#[cfg(test)]
#[path = "panel_shot_tests.rs"]
mod tests;
